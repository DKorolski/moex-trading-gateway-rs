//! Bounded FINAM BARS binding; shared Decimal mapper, no inferred model finality.
use crate::{Error, Result};
use broker_core::{
    event::{Bar, MarketDataEvent},
    MarketDataSourceKind,
};
use broker_finam::{FinamWsEnvelope, ShadowInstrument};
use chrono::{DateTime, Utc};
use serde_json::Value;
pub(crate) mod strict;
#[derive(serde::Deserialize)]
struct Flag {
    #[serde(default, alias = "isDataSnapshot")]
    is_data_snapshot: bool,
}
pub enum Observed {
    Handshake,
    Closed,
    Ignored,
    Bars {
        bound_now: bool,
        rows: Vec<Bar>,
        snapshot_rows: usize,
    },
}
pub struct Protocol {
    instrument: ShadowInstrument,
    sent: bool,
    key: Option<String>,
    handshake: bool,
}
impl Protocol {
    pub fn new(i: ShadowInstrument) -> Self {
        Self {
            instrument: i,
            sent: false,
            key: None,
            handshake: false,
        }
    }
    pub fn sent(&mut self) -> Result<()> {
        if !self.handshake || self.sent {
            return Err(Error::Protocol);
        }
        self.sent = true;
        Ok(())
    }
    pub fn bound(&self) -> bool {
        self.key.is_some()
    }
    pub fn subscription_sent(&self) -> bool {
        self.sent
    }
    pub fn receive(&mut self, text: &str, now: DateTime<Utc>) -> Result<Observed> {
        if text.len() > 256 * 1024 {
            return Err(Error::Protocol);
        }
        let e: FinamWsEnvelope =
            serde_json::from_value(strict::parse(text)?).map_err(|_| Error::Protocol)?;
        if e.envelope_type == "ERROR" || e.error_info.as_ref().is_some_and(|v| !v.is_null()) {
            return Err(Error::Protocol);
        }
        if e.envelope_type == "EVENT" {
            return match e
                .event_info
                .as_ref()
                .and_then(|v| v.get("event"))
                .and_then(Value::as_str)
            {
                Some("HANDSHAKE_SUCCESS") if !self.handshake => {
                    self.handshake = true;
                    Ok(Observed::Handshake)
                }
                Some("CONNECTION_CLOSED") => Ok(Observed::Closed),
                Some("HANDSHAKE_SUCCESS") => Err(Error::Protocol),
                _ => Ok(Observed::Ignored),
            };
        }
        if !self.sent || e.envelope_type != "DATA" || e.subscription_type.as_deref() != Some("BARS")
        {
            return Err(Error::Protocol);
        }
        let key = e
            .subscription_key
            .as_deref()
            .filter(|k| !k.is_empty() && k.len() <= 256)
            .ok_or(Error::Protocol)?;
        if self.key.as_deref().is_some_and(|old| old != key) {
            return Err(Error::Protocol);
        }
        let body = match &e.payload {
            Some(Value::String(s)) => strict::parse(s)?,
            Some(v) => v.clone(),
            _ => return Err(Error::Protocol),
        };
        if body.get("symbol").and_then(Value::as_str) != Some(self.instrument.venue_symbol())
            || body.get("timeframe").is_some_and(|x| x != "TIME_FRAME_M1")
        {
            return Err(Error::Protocol);
        }
        let values = match (body.get("bars"), body.get("bar")) {
            (Some(x), None) | (None, Some(x)) => x
                .as_array()
                .filter(|x| !x.is_empty() && x.len() <= 512)
                .ok_or(Error::Protocol)?,
            _ => return Err(Error::Protocol),
        };
        let flags = values
            .iter()
            .map(|v| {
                serde_json::from_value::<Flag>(v.clone())
                    .map(|f| f.is_data_snapshot)
                    .map_err(|_| Error::Protocol)
            })
            .collect::<Result<Vec<_>>>()?;
        let events = broker_finam::map_ws_market_data_events(
            &e,
            Some(self.instrument.venue_symbol()),
            60,
            now,
        )
        .map_err(|_| Error::Protocol)?;
        if events.len() != flags.len() {
            return Err(Error::Protocol);
        }
        let mut rows = Vec::new();
        for event in events {
            let MarketDataEvent::Bar(mut b) = event else {
                return Err(Error::Protocol);
            };
            b.instrument = self.instrument.instrument();
            b.is_final = false;
            check(&b, self.instrument, now)?;
            rows.push(b)
        }
        let bound_now = self.key.is_none();
        self.key = Some(key.into());
        // Explicit snapshots are context/recovery observations, never fresh Live.
        for (b, snapshot) in rows.iter_mut().zip(&flags) {
            b.source_kind = if *snapshot {
                MarketDataSourceKind::HistoricalPoll
            } else {
                MarketDataSourceKind::LiveStream
            };
        }
        Ok(Observed::Bars {
            bound_now,
            rows,
            snapshot_rows: flags.into_iter().filter(|x| *x).count(),
        })
    }
}
pub fn check(b: &Bar, i: ShadowInstrument, now: DateTime<Utc>) -> Result<()> {
    use rust_decimal::Decimal;
    if b.instrument != i.instrument()
        || b.timeframe_sec != 60
        || b.open_ts.timestamp() < 0
        || b.open_ts.timestamp() % 60 != 0
        || b.open_ts.timestamp_subsec_nanos() != 0
        || b.open_ts > now
        || b.open_ts.checked_add_signed(chrono::Duration::minutes(1)) != Some(b.close_ts)
    {
        return Err(Error::Range);
    }
    if b.low <= Decimal::ZERO
        || b.low > b.high
        || b.low > b.open.min(b.close)
        || b.high < b.open.max(b.close)
        || b.volume < Decimal::ZERO
        || !b.volume.fract().is_zero()
        || [b.open, b.high, b.low, b.close]
            .iter()
            .any(|p| !(*p % i.tick()).is_zero())
    {
        return Err(Error::Numeric);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    fn frame() -> Value {
        serde_json::json!({"type":"DATA","subscriptionType":"BARS","subscriptionKey":"fixture-private-key","payload":{"symbol":"IMOEXF@RTSX","timeframe":"TIME_FRAME_M1","bars":[{"timestamp":"2026-11-26T08:00:00Z","open":"2000","high":"2001","low":"1999","close":"2000.5","volume":"1"}]}})
    }
    fn ready() -> Protocol {
        let mut p = Protocol::new(ShadowInstrument::Imoexf);
        p.receive(
            r#"{"type":"EVENT","eventInfo":{"event":"HANDSHAKE_SUCCESS"}}"#,
            Utc.with_ymd_and_hms(2026, 11, 26, 8, 0, 5).unwrap(),
        )
        .unwrap();
        p.sent().unwrap();
        p
    }
    #[test]
    fn data_binds_subscription_not_send_or_handshake() {
        let mut p = ready();
        assert!(!p.bound());
        let Observed::Bars {
            bound_now, rows, ..
        } = p
            .receive(
                &frame().to_string(),
                Utc.with_ymd_and_hms(2026, 11, 26, 8, 1, 5).unwrap(),
            )
            .unwrap()
        else {
            panic!()
        };
        assert!(bound_now);
        assert!(!rows[0].is_final);
        assert!(p.bound());
    }
    #[test]
    fn missing_proto_boolean_false_explicit_snapshot_not_live() {
        for flag in [None, Some(false), Some(true)] {
            let mut v = frame();
            if let Some(b) = flag {
                v["payload"]["bars"][0]["is_data_snapshot"] = b.into()
            }
            let Observed::Bars { snapshot_rows, .. } = ready()
                .receive(
                    &v.to_string(),
                    Utc.with_ymd_and_hms(2026, 11, 26, 8, 1, 5).unwrap(),
                )
                .unwrap()
            else {
                panic!()
            };
            assert_eq!(snapshot_rows, usize::from(flag == Some(true)));
        }
    }
    #[test]
    fn wrong_binding_numeric_timestamp_and_snapshot_types_rejected() {
        for c in 0..7 {
            let mut v = frame();
            match c {
                0 => v["payload"]["symbol"] = "OTHER".into(),
                1 => v["payload"]["bars"][0]["close"] = "2000.1".into(),
                2 => v["payload"]["bars"][0]["volume"] = "1.1".into(),
                3 => v["payload"]["bars"][0]["is_data_snapshot"] = "false".into(),
                4 => v["payload"]["bars"][0]["timestamp"] = "2026-11-26T09:00:00Z".into(),
                5 => v["subscriptionKey"] = "".into(),
                _ => {
                    v["payload"]["bars"][0]["is_data_snapshot"] = true.into();
                    v["payload"]["bars"][0]["isDataSnapshot"] = true.into();
                }
            }
            assert!(
                ready()
                    .receive(
                        &v.to_string(),
                        Utc.with_ymd_and_hms(2026, 11, 26, 8, 1, 5).unwrap()
                    )
                    .is_err(),
                "{c}"
            );
        }
    }
    #[test]
    fn foreign_key_cannot_rebind() {
        let mut p = ready();
        let t = Utc.with_ymd_and_hms(2026, 11, 26, 8, 1, 5).unwrap();
        p.receive(&frame().to_string(), t).unwrap();
        let mut v = frame();
        v["subscriptionKey"] = "other".into();
        assert!(p.receive(&v.to_string(), t).is_err());
    }
}
