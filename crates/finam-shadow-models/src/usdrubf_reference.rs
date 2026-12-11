//! Reference-only one-session facade over the unchanged frozen USDRUBF kernel.
use crate::{reference::ReferenceBar, usdrubf};
use anyhow::{ensure, Context, Result};
use chrono::{Datelike, Duration, NaiveDate};
use serde_json::{json, Value};

pub const PROFILE_SHA256: &str = "8b8517e2c2b75d21d6a94686fe9a7abc7d52aa26b4456b17d1d9fccdfb3db496";

pub fn checked_profile() -> Result<usdrubf::Config> {
    let raw = include_bytes!("../profiles/usdrubf.json");
    ensure!(
        crate::reference::digest(raw) == PROFILE_SHA256,
        "USDRUBF profile pin"
    );
    let profile_doc: Value = serde_json::from_slice(raw)?;
    let cfg: usdrubf::Config = serde_json::from_value(profile_doc["config"]["settings"].clone())?;
    ensure!(
        serde_json::to_value(&cfg)? == serde_json::to_value(profile())?,
        "USDRUBF profile mismatch"
    );
    cfg.validate()?;
    Ok(cfg)
}

pub fn profile() -> usdrubf::Config {
    usdrubf::Config {
        model_id: "previous_day07_h4_w4".into(),
        family: usdrubf::Family::PreviousDay,
        context_hour: 7,
        clock_hour: 7,
        mr_horizon: 4,
        bo_wait: 4,
        mr_start_delay: 0,
    }
}

#[derive(Clone)]
pub struct Session {
    day: NaiveDate,
    engine: usdrubf::Engine,
    count: usize,
}

impl Session {
    pub fn new(day: NaiveDate, older: &[usdrubf::Bar], newer: &[usdrubf::Bar]) -> Result<Self> {
        let context = |bars: &[usdrubf::Bar]| -> Result<usdrubf::Metrics> {
            let first = bars
                .first()
                .context("missing frozen context")?
                .ts_local
                .date();
            ensure!(
                bars.last().unwrap().ts_local.date() == first,
                "one context day required"
            );
            let mut kernel = usdrubf::Engine::new(profile());
            kernel.replay(bars, |_, _, _| Ok(()))?;
            ensure!(
                kernel.trades.is_empty() && kernel.pending.is_none() && kernel.position.is_none(),
                "frozen context must not execute trades"
            );
            kernel.metrics.context("frozen context")
        };
        let (older, newer) = (context(older)?, context(newer)?);
        ensure!(
            older.first.date() < newer.first.date()
                && newer.first.date() < day
                && day.weekday().num_days_from_monday() < 5,
            "frozen context order/profile"
        );
        let mut engine = usdrubf::Engine::new(checked_profile()?);
        engine.start_frozen(newer, older)?;
        Ok(Self {
            day,
            engine,
            count: 0,
        })
    }

    pub fn observe(&mut self, bar: ReferenceBar) -> Result<Value> {
        let expected = self
            .day
            .and_hms_opt(usdrubf::opening(self.day, profile().clock_hour), 0, 0)
            .context("model session start")?
            + Duration::minutes(self.count as i64 * 10);
        let bar = usdrubf::Bar {
            ts_local: bar.ts_local,
            open: bar.open,
            high: bar.high,
            low: bar.low,
            close: bar.close,
            volume: bar.volume,
        };
        ensure!(
            self.count < 101 && bar.ts_local == expected && self.engine.cfg.eligible(&bar),
            "model slot order/profile"
        );
        usdrubf::validate_raw(std::slice::from_ref(&bar))?;
        let mut staged = self.engine.clone();
        staged.step_frozen(&bar)?;
        self.engine = staged;
        self.count += 1;
        Ok(self.state())
    }

    pub fn complete(&self) -> bool {
        self.engine
            .metrics
            .as_ref()
            .is_some_and(|m| m.last.time() == usdrubf::time(23, 40))
            && self.engine.position.is_none()
            && self.engine.pending.is_none()
    }

    pub fn state(&self) -> Value {
        json!({"schema":"finam.usdrubf.reference-session.v1", "day":self.day,
            "regular_slots_accounted":self.count, "mode":"reference_counterfactual", "model":self.engine,
            "live_credit":false, "order_emission_allowed":false})
    }
}
