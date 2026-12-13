//! Development adapters only. No Redis commands, runtime, receipts or orders.
use crate::adapter::{Binding, DayAuthority, DayExport, Profile, Role, VerifiedDay};
use anyhow::{ensure, Context, Result};
use broker_finam::ShadowInstrument;
use chrono::{NaiveDate, NaiveTime, TimeZone, Utc};
use finam_shadow_models::{reference::Input, usdrubf, BarEvent, DataOrigin};
pub mod usd_runtime;
pub mod rih7;

pub struct UsdrubfDay {
    binding: Binding,
    authority: DayAuthority,
    bars: Vec<usdrubf::Bar>,
}

#[derive(Debug, thiserror::Error)]
#[error("WAIT_MODEL_POLICY: regular context slot without price")]
pub(crate) struct SparseUsdContext;

pub fn usd_profile() -> usdrubf::Config {
    finam_shadow_models::usdrubf_reference::profile()
}

impl UsdrubfDay {
    /// Only a sealed, contiguous weekday is admitted. Sparse regular data is
    /// not bridged or retimed; this slice does not choose a live pending policy.
    pub fn from_sealed(binding: &Binding, raw: DayExport) -> Result<Self> {
        let day = VerifiedDay::validate_instrument(binding, raw, ShadowInstrument::Usdrubf)?;
        let authority = day.sealed_authority()?;
        ensure!(
            Profile::WeekdayOnly.decisions(authority.day),
            "WAIT_CONTEXT: non-model day"
        );
        let mut bars = Vec::new();
        for i in 0..day.len() {
            if day.role(i, Profile::WeekdayOnly)? != Role::Regular {
                continue;
            }
            match day.model_input(i)? {
                Input::Bar { bar } => bars.push(usdrubf::Bar {
                    ts_local: bar.ts_local,
                    open: bar.open,
                    high: bar.high,
                    low: bar.low,
                    close: bar.close,
                    volume: bar.volume,
                }),
                Input::ConfirmedEmpty { .. } => return Err(SparseUsdContext.into()),
            }
        }
        usdrubf::validate_raw(&bars)?;
        usdrubf::validate_sessions(&bars, &usd_profile())?;
        Ok(Self {
            binding: binding.clone(),
            authority,
            bars,
        })
    }

    pub fn authority(&self) -> &DayAuthority {
        &self.authority
    }

    pub fn bars(&self) -> &[usdrubf::Bar] {
        &self.bars
    }

    /// Returned slices are historical anchors, not executions. The caller
    /// must supply the actual approved eligible dates, never infer from rows.
    pub fn anchors(
        expected: [NaiveDate; 2],
        target: NaiveDate,
        older: &Self,
        newer: &Self,
    ) -> Result<[DayAuthority; 2]> {
        ensure!(
            expected[0] < expected[1]
                && expected[1] < target
                && expected
                    .into_iter()
                    .all(|d| Profile::WeekdayOnly.decisions(d))
                && Profile::WeekdayOnly.decisions(target)
                && older.binding == newer.binding
                && older.authority.day == expected[0]
                && newer.authority.day == expected[1],
            "WAIT_CONTEXT: two exact eligible sealed days required"
        );
        Ok([older.authority.clone(), newer.authority.clone()])
    }
}

pub struct Riz6HistoricalDay {
    authority: DayAuthority,
    bars: Vec<BarEvent>,
}

impl Riz6HistoricalDay {
    /// Frozen prospective kernel is not called here. Canonical published rows
    /// supply historical regression input; never mint a context receipt,
    /// actual processing time, recovery-origin permission or LIVE delivery.
    pub fn from_sealed(binding: &Binding, raw: DayExport) -> Result<Self> {
        let day = VerifiedDay::validate_instrument(binding, raw, ShadowInstrument::Riz6)?;
        let authority = day.sealed_authority()?;
        let expiry = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
        ensure!(
            authority.day < expiry && Profile::WeekdayOnly.decisions(authority.day),
            "WAIT_CONTEXT: RIZ6 ordinary weekday before expiry only"
        );
        let mut bars = Vec::new();
        for i in 0..day.len() {
            if day.role(i, Profile::WeekdayOnly)? != Role::Regular {
                continue;
            }
            if let Input::Bar { bar } = day.model_input(i)? {
                let begin = Utc
                    .timestamp_millis_opt(day.open_ms(i)?)
                    .single()
                    .context("RI label")?;
                bars.push(BarEvent {
                    symbol: "RIZ6".into(),
                    close_time_utc: begin.timestamp(),
                    close: bar.close,
                    o: bar.open,
                    h: bar.high,
                    l: bar.low,
                    v: bar.volume,
                    origin: DataOrigin::History,
                });
            }
        }
        let start = NaiveTime::from_hms_opt(7, 10, 0).unwrap();
        let end = NaiveTime::from_hms_opt(23, 30, 0).unwrap();
        ensure!(
            authority.day >= NaiveDate::from_ymd_opt(2026, 7, 14).unwrap()
                && bars.len() >= 92
                && crate::adapter::local(bars.first().unwrap().close_time_utc * 1000)?.time()
                    <= start
                && crate::adapter::local(bars.last().unwrap().close_time_utc * 1000)?.time() >= end,
            "WAIT_CONTEXT: RIZ6 reference fixture not complete enough"
        );
        Ok(Self { authority, bars })
    }

    pub fn authority(&self) -> &DayAuthority {
        &self.authority
    }

    pub fn bars(&self) -> &[BarEvent] {
        &self.bars
    }
}
