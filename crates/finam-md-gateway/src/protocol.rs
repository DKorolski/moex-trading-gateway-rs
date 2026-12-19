//! Bounded FINAM BARS binding; shared Decimal mapper, no inferred model finality.
use crate::{Error, Result};
use broker_core::{
    event::{Bar, MarketDataEvent},
    MarketDataSourceKind,
};
use broker_finam::{FinamWsEnvelope, ShadowInstrument};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
pub(crate) mod strict;
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Stage {
    Envelope,
    Control,
    Identity,
    Payload,
    Mapper,
    Pump,
}
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Reason {
    TooLarge,
    StrictJson,
    EnvelopeShape,
    BrokerError,
    RepeatedHandshake,
    UnexpectedEnvelope,
    MissingBinding,
    ForeignBinding,
    MissingPayload,
    ForeignSymbol,
    Timeframe,
    BarsShape,
    SnapshotFlag,
    MapperDto,
    Numeric,
    Range,
    MappedEvent,
    MessageKind,
    SessionClosed,
}
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FrameKind {
    Text,
    Binary,
    Other,
}
/// Only closed enums, lengths and match flags; no provider strings/raw frames,
/// auth data, subscription keys or their potentially sensitive contents.
#[derive(Debug, Clone, Serialize)]
pub struct Diagnostic {
    pub broker_error_surface: Option<BrokerSurface>,
    pub frame_sha256: Option<String>,
    pub broker_code: Option<i32>,
    pub connection_age_ms: Option<u64>,
    pub stage: Stage,
    pub reason: Reason,
    pub frame_kind: FrameKind,
    pub frame_bytes: usize,
    pub binding_matches: Option<bool>,
    pub symbol_matches: Option<bool>,
    pub retryable: bool,
}
impl Diagnostic {
    pub fn new(
        stage: Stage,
        reason: Reason,
        frame_kind: FrameKind,
        frame_bytes: usize,
        error: Error,
    ) -> Self {
        Self {
            broker_error_surface: None,
            frame_sha256: None,
            broker_code: None,
            connection_age_ms: None,
            stage,
            reason,
            frame_kind,
            frame_bytes,
            binding_matches: match reason {
                Reason::ForeignBinding => Some(false),
                _ if matches!(stage, Stage::Payload | Stage::Mapper) => Some(true),
                _ => None,
            },
            symbol_matches: match reason {
                Reason::ForeignSymbol => Some(false),
                _ if stage == Stage::Mapper => Some(true),
                _ => None,
            },
            retryable: error.retryable(),
        }
    }
}
#[derive(Debug)]
pub struct Rejection {
    pub error: Error,
    pub diagnostic: Diagnostic,
}
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BrokerSurface {
    ErrorEnvelope,
    ErrorInfo,
}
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
        self.receive_diagnosed(text, now).map_err(|r| r.error)
    }
    pub fn receive_diagnosed(
        &mut self,
        text: &str,
        now: DateTime<Utc>,
    ) -> std::result::Result<Observed, Rejection> {
        let reject = |stage, reason, error| Rejection {
            error,
            diagnostic: Diagnostic {
                frame_sha256: Some(crate::digest(text.as_bytes())),
                ..Diagnostic::new(stage, reason, FrameKind::Text, text.len(), error)
            },
        };
        if text.len() > 256 * 1024 {
            return Err(reject(Stage::Envelope, Reason::TooLarge, Error::Protocol));
        }
        let e: FinamWsEnvelope = serde_json::from_value(
            strict::parse(text).map_err(|e| reject(Stage::Envelope, Reason::StrictJson, e))?,
        )
        .map_err(|_| reject(Stage::Envelope, Reason::EnvelopeShape, Error::Protocol))?;
        if e.envelope_type == "ERROR" || e.error_info.as_ref().is_some_and(|v| !v.is_null()) {
            let mut r = reject(Stage::Control, Reason::BrokerError, Error::Protocol);
            r.diagnostic.broker_error_surface = Some(if e.envelope_type == "ERROR" {
                BrokerSurface::ErrorEnvelope
            } else {
                BrokerSurface::ErrorInfo
            });
            r.diagnostic.broker_code = e
                .error_info
                .as_ref()
                .and_then(|v| v.get("code"))
                .and_then(serde_json::Value::as_i64)
                .and_then(|n| i32::try_from(n).ok());
            // No published mapping establishes that arbitrary WS error codes
            // mean maintenance. Unknown control errors remain fail-closed.
            return Err(r);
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
                Some("HANDSHAKE_SUCCESS") => Err(reject(
                    Stage::Control,
                    Reason::RepeatedHandshake,
                    Error::Protocol,
                )),
                _ => Ok(Observed::Ignored),
            };
        }
        if !self.sent || e.envelope_type != "DATA" || e.subscription_type.as_deref() != Some("BARS")
        {
            return Err(reject(
                Stage::Envelope,
                Reason::UnexpectedEnvelope,
                Error::Protocol,
            ));
        }
        let key = e
            .subscription_key
            .as_deref()
            .filter(|k| !k.is_empty() && k.len() <= 256)
            .ok_or_else(|| reject(Stage::Identity, Reason::MissingBinding, Error::Protocol))?;
        if self.key.as_deref().is_some_and(|old| old != key) {
            return Err(reject(
                Stage::Identity,
                Reason::ForeignBinding,
                Error::Protocol,
            ));
        }
        let body = match &e.payload {
            Some(Value::String(s)) => {
                strict::parse(s).map_err(|e| reject(Stage::Payload, Reason::StrictJson, e))?
            }
            Some(v) => v.clone(),
            _ => {
                return Err(reject(
                    Stage::Payload,
                    Reason::MissingPayload,
                    Error::Protocol,
                ))
            }
        };
        if body.get("symbol").and_then(Value::as_str) != Some(self.instrument.venue_symbol()) {
            return Err(reject(
                Stage::Identity,
                Reason::ForeignSymbol,
                Error::Protocol,
            ));
        }
        if body.get("timeframe").is_some_and(|x| x != "TIME_FRAME_M1") {
            return Err(reject(Stage::Payload, Reason::Timeframe, Error::Protocol));
        }
        let values = match (body.get("bars"), body.get("bar")) {
            (Some(x), None) | (None, Some(x)) => x
                .as_array()
                .filter(|x| !x.is_empty() && x.len() <= 512)
                .ok_or_else(|| reject(Stage::Payload, Reason::BarsShape, Error::Protocol))?,
            _ => return Err(reject(Stage::Payload, Reason::BarsShape, Error::Protocol)),
        };
        let flags = values
            .iter()
            .map(|v| {
                serde_json::from_value::<Flag>(v.clone())
                    .map(|f| f.is_data_snapshot)
                    .map_err(|_| reject(Stage::Payload, Reason::SnapshotFlag, Error::Protocol))
            })
            .collect::<std::result::Result<Vec<_>, Rejection>>()?;
        let events = broker_finam::map_ws_market_data_events(
            &e,
            Some(self.instrument.venue_symbol()),
            60,
            now,
        )
        .map_err(|_| reject(Stage::Mapper, Reason::MapperDto, Error::Protocol))?;
        if events.len() != flags.len() {
            return Err(reject(Stage::Mapper, Reason::MappedEvent, Error::Protocol));
        }
        let mut rows = Vec::new();
        for event in events {
            let MarketDataEvent::Bar(mut b) = event else {
                return Err(reject(Stage::Mapper, Reason::MappedEvent, Error::Protocol));
            };
            b.instrument = self.instrument.instrument();
            b.is_final = false;
            check(&b, self.instrument, now).map_err(|e| {
                reject(
                    Stage::Mapper,
                    if e == Error::Numeric {
                        Reason::Numeric
                    } else {
                        Reason::Range
                    },
                    e,
                )
            })?;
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
    fn rih7_ws_exact_identity_and_price_grid_with_no_riz6_alias() {
        let t = Utc.with_ymd_and_hms(2026, 12, 16, 8, 1, 5).unwrap();
        let opened = |i| {
            let mut p = Protocol::new(i);
            p.receive(
                r#"{"type":"EVENT","eventInfo":{"event":"HANDSHAKE_SUCCESS"}}"#,
                t,
            )
            .unwrap();
            p.sent().unwrap();
            p
        };
        let mut p = opened(ShadowInstrument::Riz6);
        let mut f = frame();
        f["payload"]["symbol"] = "RIH7@RTSX".into();
        f["payload"]["bars"][0] = serde_json::json!({
            "timestamp":"2026-12-16T08:00:00Z","open":"2000","high":"2020",
            "low":"1990","close":"2010","volume":"1"
        });
        let Err(r) = p.receive_diagnosed(&f.to_string(), t) else {
            panic!("successor frame was accepted on RIZ6");
        };
        assert_eq!(r.diagnostic.reason, Reason::ForeignSymbol);
        assert!(!p.bound());
        f["payload"]["symbol"] = "RIZ6@RTSX".into();
        assert!(p.receive(&f.to_string(), t).is_ok());
        assert!(p.bound());
        assert!(opened(ShadowInstrument::Rih7)
            .receive(&f.to_string(), t)
            .is_err());
        f["payload"]["symbol"] = "RIH7@RTSX".into();
        f["payload"]["bars"][0]["close"] = "2011".into();
        assert!(opened(ShadowInstrument::Rih7)
            .receive(&f.to_string(), t)
            .is_err());
        f["payload"]["bars"][0]["close"] = "2010".into();
        let Observed::Bars {
            rows, bound_now, ..
        } = opened(ShadowInstrument::Rih7)
            .receive(&f.to_string(), t)
            .unwrap()
        else {
            panic!("expected BARS")
        };
        assert!(bound_now);
        assert_eq!(rows[0].instrument, ShadowInstrument::Rih7.instrument());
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
    #[test]
    fn rejecting_branches_are_typed_sanitized_and_fail_closed() {
        let at = Utc.with_ymd_and_hms(2026, 11, 26, 8, 1, 5).unwrap();
        for (mode, reason, error) in [
            (0, Reason::ForeignBinding, Error::Protocol),
            (1, Reason::ForeignSymbol, Error::Protocol),
            (2, Reason::Numeric, Error::Numeric),
            (3, Reason::Range, Error::Range),
            (4, Reason::MapperDto, Error::Protocol),
            (5, Reason::SnapshotFlag, Error::Protocol),
            (6, Reason::BarsShape, Error::Protocol),
        ] {
            let mut parser = ready();
            parser.receive(&frame().to_string(), at).unwrap();
            let mut value = frame();
            match mode {
                0 => value["subscriptionKey"] = "do-not-log-secret-binding".into(),
                1 => value["payload"]["symbol"] = "foreign-private-symbol".into(),
                2 => value["payload"]["bars"][0]["close"] = "2000.1".into(),
                3 => value["payload"]["bars"][0]["timestamp"] = "2026-11-26T09:00:00Z".into(),
                4 => value["payload"]["bars"][0]["open"] = "private-non-decimal".into(),
                5 => value["payload"]["bars"][0]["is_data_snapshot"] = "private-not-bool".into(),
                _ => value["payload"]["bars"] = serde_json::json!([]),
            }
            let rejected = parser
                .receive_diagnosed(&value.to_string(), at)
                .err()
                .unwrap();
            assert_eq!(rejected.diagnostic.reason, reason, "{mode}");
            assert_eq!(rejected.error, error, "{mode}");
            assert!(!rejected.error.retryable());
            let diagnostic = serde_json::to_string(&rejected.diagnostic).unwrap();
            assert!(!diagnostic.contains("private"));
            assert!(!diagnostic.contains("do-not-log"));
            assert!(diagnostic.len() < 400);
        }
        for raw in [
            r#"{"type":"ERROR","errorInfo":{"message":"private-secret-do-not-log","code":14}}"#,
            r#"{"type":"DATA","type":"ERROR"}"#,
        ] {
            let rejected = ready().receive_diagnosed(raw, at).err().unwrap();
            assert_eq!(rejected.error, Error::Protocol);
            assert!(!rejected.diagnostic.retryable);
            assert!(!serde_json::to_string(&rejected.diagnostic)
                .unwrap()
                .contains("private-secret"));
        }
        let mut parser = ready();
        assert!(matches!(
            parser.receive_diagnosed(
                r#"{"type":"EVENT","eventInfo":{"event":"CONNECTION_CLOSED"}}"#,
                at
            ),
            Ok(Observed::Closed)
        ));
        assert!(Error::Closed.retryable());
        assert!(!Error::Protocol.retryable());
    }
}
