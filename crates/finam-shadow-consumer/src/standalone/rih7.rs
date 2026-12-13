//! Sealed RIH7 historical projection only. Does not mint an ingress receipt,
//! run a numerical session, create a checkpoint or substitute RIZ6.
use crate::adapter::{local, Binding, DayAuthority, DayExport, Profile, VerifiedDay};
use anyhow::{ensure, Context, Result};
use broker_finam::ShadowInstrument;
use chrono::{NaiveDate, NaiveTime};
use finam_shadow_models::{reference::Input, BarEvent, DataOrigin};

const DATASET: &str = "continuous-rih7-v1";
const SYMBOL: &str = "RIH7";
const VENUE: &str = "RIH7@RTSX";

pub struct Rih7HistoricalDay {
    binding: Binding,
    authority: DayAuthority,
    bars: Vec<BarEvent>,
    empty_regular_slots: usize,
}

fn project(open_ms: i64, input: Input) -> Result<Option<BarEvent>> {
    ensure!(open_ms % 600000 == 0, "RI M10 label");
    let local_open = local(open_ms)?;
    match input {
        Input::ConfirmedEmpty { label } => {
            ensure!(label == local_open, "RI empty-slot label");
            Ok(None)
        }
        Input::Bar { bar } => {
            ensure!(
                bar.ts_local == local_open
                    && [bar.open, bar.high, bar.low, bar.close, bar.volume]
                        .iter()
                        .all(|v| v.is_finite())
                    && 0. < bar.low
                    && bar.low <= bar.open.min(bar.close)
                    && bar.open.max(bar.close) <= bar.high
                    && bar.volume >= 0.,
                "RI priced-slot identity/OHLCV"
            );
            Ok(Some(BarEvent {
                symbol: SYMBOL.into(),
                // RI's historical ABI uses the begin label, despite the old name.
                close_time_utc: open_ms / 1000,
                o: bar.open,
                h: bar.high,
                l: bar.low,
                close: bar.close,
                v: bar.volume,
                origin: DataOrigin::History,
            }))
        }
    }
}

fn require_anchor(bars: &[BarEvent], day: NaiveDate) -> Result<()> {
    let first = bars.first().context("WAIT_CONTEXT: empty RIH7 anchor")?;
    let last = bars.last().unwrap();
    let first = local(first.close_time_utc.checked_mul(1000).context("RI time")?)?;
    let last = local(last.close_time_utc.checked_mul(1000).context("RI time")?)?;
    ensure!(
        bars.len() >= 92
            && first.date() == day
            && last.date() == day
            && first.time() <= NaiveTime::from_hms_opt(7, 10, 0).unwrap()
            && last.time() >= NaiveTime::from_hms_opt(23, 30, 0).unwrap(),
        "WAIT_CONTEXT: incomplete RIH7 regular anchor"
    );
    Ok(())
}

impl Rih7HistoricalDay {
    /// eligible_day comes from the independently accepted model calendar.
    /// The caller still owes independent authority for two distinct EODs,
    /// ingestion receipts and the pre-model cutoff. None is minted here.
    pub fn from_sealed(binding: &Binding, raw: DayExport, eligible_day: NaiveDate) -> Result<Self> {
        ensure!(binding.dataset == DATASET, "RIH7 foreign dataset");
        let instrument = ShadowInstrument::from_venue(VENUE)
            .filter(|i| i.symbol() == SYMBOL)
            .context("RIH7 exact MD mapping not present")?;
        let day = VerifiedDay::validate_instrument(binding, raw, instrument)?;
        let authority = day.sealed_authority()?;
        ensure!(
            authority.day == eligible_day
                && Profile::WeekdayOnly.decisions(eligible_day)
                && eligible_day < NaiveDate::from_ymd_opt(2027, 3, 18).unwrap(),
            "WAIT_CONTEXT: different/non-eligible RIH7 day"
        );
        let schedule = day.retained_calendar()?;
        let mut bars = Vec::new();
        let mut empty_regular_slots = 0;
        for index in 0..day.len() {
            let open_ms = day.open_ms(index)?;
            if !schedule.covers_regular_m10(open_ms) {
                continue; // An auction or a partial slot cannot become a regular anchor price.
            }
            match project(open_ms, day.model_input(index)?)? {
                Some(bar) => bars.push(bar),
                None => empty_regular_slots += 1,
            }
        }
        require_anchor(&bars, eligible_day)?;
        Ok(Self {
            binding: binding.clone(),
            authority,
            bars,
            empty_regular_slots,
        })
    }

    pub fn binding(&self) -> &Binding {
        &self.binding
    }
    pub fn authority(&self) -> &DayAuthority {
        &self.authority
    }
    pub fn historical_bars(&self) -> &[BarEvent] {
        &self.bars
    }
    pub fn empty_regular_slots(&self) -> usize {
        self.empty_regular_slots
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, NaiveDateTime};
    use finam_shadow_models::reference::ReferenceBar;

    fn at() -> i64 {
        chrono::DateTime::parse_from_rfc3339("2026-12-16T07:00:00+03:00")
            .unwrap()
            .timestamp_millis()
    }
    fn priced(label: NaiveDateTime) -> Input {
        Input::Bar {
            bar: ReferenceBar {
                ts_local: label,
                open: 100.,
                high: 115.,
                low: 99.,
                close: 110.,
                volume: 8.,
            },
        }
    }

    #[test]
    fn rih7_projection_keeps_begin_label_and_is_history_only() {
        let at = at();
        let b = project(at, priced(local(at).unwrap())).unwrap().unwrap();
        assert_eq!(
            (b.symbol.as_str(), b.close_time_utc, b.origin),
            ("RIH7", at / 1000, DataOrigin::History)
        );
        assert_eq!((b.o, b.h, b.l, b.close, b.v), (100., 115., 99., 110., 8.));
    }

    #[test]
    fn rih7_empty_is_not_a_price_and_wrong_label_is_rejected() {
        let at = at();
        let label = local(at).unwrap();
        assert!(project(at, Input::ConfirmedEmpty { label })
            .unwrap()
            .is_none());
        assert!(project(at, priced(label + Duration::minutes(10))).is_err());
        assert!(project(at + 1, priced(label)).is_err());
    }

    #[test]
    fn rih7_anchor_requires_both_edges_and_no_fake_price_count() {
        let at = at();
        let day = local(at).unwrap().date();
        let bars = (0..100)
            .map(|i| at + i * 600000)
            .map(|t| project(t, priced(local(t).unwrap())).unwrap().unwrap())
            .collect::<Vec<_>>();
        require_anchor(&bars, day).unwrap();
        assert!(require_anchor(&bars[..92], day).is_err());
        assert!(require_anchor(&bars[2..], day).is_err());
    }

    #[test]
    fn rih7_foreign_dataset_never_decodes_a_day() {
        let binding = Binding {
            dataset: "continuous-v1".into(),
            binding_sha256: "0".repeat(64),
            nonce: "a".repeat(64),
            descriptor_sha256: "b".repeat(64),
        };
        let raw = DayExport {
            descriptor_payload: String::new(),
            started: String::new(),
            sessions: vec![],
            slots: vec![],
            frontier: None,
            latest_m10_tail: None,
        };
        let day = local(at()).unwrap().date();
        assert!(matches!(Rih7HistoricalDay::from_sealed(&binding, raw, day),
                         Err(e) if e.to_string() == "RIH7 foreign dataset"));
    }
}
