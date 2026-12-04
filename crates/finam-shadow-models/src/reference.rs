//! Reference-only facade over unchanged IMOEXF kernels. No transport/persistence,
//! live timing claim or order interface. Canonical/session authority is external.
use crate::{imoexf, session};
use anyhow::{ensure, Context, Result};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const PROFILE_SHA256: &str = "df266b75c97f1784891f38f8bdcd5f5133daf335f79acf73db00179b61166026";
/// Not data corruption: the unchanged kernel requires an exact next-slot price.
/// Keep the checkpoint/pending action intact until a separate model policy exists.
#[derive(Debug)]
pub struct ModelPolicyWait(pub &'static str);
impl std::fmt::Display for ModelPolicyWait {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MODEL_POLICY_WAIT: {}", self.0)
    }
}
impl std::error::Error for ModelPolicyWait {}
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub day: NaiveDate,
    pub first: NaiveDateTime,
    pub last: NaiveDateTime,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub count: usize,
    pub source_sha256: String,
}
impl Anchor {
    fn observation(&self) -> Result<imoexf::Observation> {
        ensure!(
            self.high.is_finite()
                && self.low.is_finite()
                && self.close.is_finite()
                && self.low > 0.
                && self.high >= self.close
                && self.low <= self.close
                && self.count > 0,
            "invalid reference anchor"
        );
        ensure!(
            self.source_sha256.len() == 64
                && self.source_sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            "anchor source binding"
        );
        ensure!(
            self.first.date() == self.day
                && self.last.date() == self.day
                && self.first <= self.last,
            "anchor labels"
        );
        Ok(imoexf::Observation {
            first: self.first,
            last: self.last,
            high: self.high,
            low: self.low,
            close: self.close,
            count: self.count,
        })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ReferenceBar {
    pub ts_local: NaiveDateTime,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}
impl ReferenceBar {
    fn kernel(&self) -> imoexf::Bar {
        imoexf::Bar {
            ts_local: self.ts_local,
            open: self.open,
            high: self.high,
            low: self.low,
            close: self.close,
            volume: self.volume,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Input {
    Bar { bar: ReferenceBar },
    ConfirmedEmpty { label: NaiveDateTime },
}
impl Input {
    pub fn label(&self) -> NaiveDateTime {
        match self {
            Self::Bar { bar } => bar.ts_local,
            Self::ConfirmedEmpty { label } => *label,
        }
    }
}
#[derive(Clone)]
pub struct ReferenceSession {
    day: NaiveDate,
    previous: Anchor,
    previous2: Anchor,
    engine: imoexf::Engine,
    inputs: Vec<Input>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    schema: String,
    profile_sha256: String,
    day: NaiveDate,
    previous: Anchor,
    previous2: Anchor,
    inputs: Vec<Input>,
    state: Value,
}
impl ReferenceSession {
    pub fn new(day: NaiveDate, previous: Anchor, previous2: Anchor) -> Result<Self> {
        ensure!(
            day.weekday().num_days_from_monday() < 5
                && day != NaiveDate::from_ymd_opt(2026, 11, 4).unwrap(),
            "profile has no weekend/excluded-date model decisions"
        );
        ensure!(
            previous2.day < previous.day && previous.day < day,
            "reference context order"
        );
        let raw = include_bytes!("../profiles/imoexf.json");
        ensure!(
            digest(raw) == PROFILE_SHA256,
            "frozen model profile changed"
        );
        let profile: Value = serde_json::from_slice(raw)?;
        let config: session::Config = serde_json::from_value(profile["config"].clone())?;
        config.fingerprint()?;
        let session::Config::Imoexf {
            sleeve: session::Sleeve::Combo,
            costs,
        } = config
        else {
            anyhow::bail!("selected IMOEXF Combo required")
        };
        let mut engine = imoexf::Engine::new("combo", costs)?;
        engine.start_frozen(
            day.and_hms_opt(7, 0, 0).context("date")?,
            previous.observation()?,
            previous2.observation()?,
        )?;
        Ok(Self {
            day,
            previous,
            previous2,
            engine,
            inputs: vec![],
        })
    }
    pub fn observe(&mut self, input: Input) -> Result<Value> {
        ensure!(self.inputs.len() < 101, "reference session bound");
        let expected = self.day.and_hms_opt(7, 0, 0).unwrap()
            + Duration::minutes(self.inputs.len() as i64 * 10);
        ensure!(
            input.label() == expected,
            "missing/duplicate/reference model slot"
        );
        let mut staged = self.engine.clone();
        match &input {
            Input::Bar { bar } => {
                let bar = bar.kernel();
                imoexf::validate_bars(std::slice::from_ref(&bar))?;
                staged.step_frozen(&bar)?;
            }
            Input::ConfirmedEmpty { .. } => {
                if staged.pending.is_some() {
                    return Err(ModelPolicyWait(
                        "confirmed-empty scheduled execution slot; no price, no retiming or fill",
                    )
                    .into());
                }
                // An open position is not corruption. No trade/bar exists, so
                // no kernel step, bars-held increment, stop or virtual fill.
            }
        }
        self.engine = staged;
        self.inputs.push(input);
        self.state()
    }
    pub fn state(&self) -> Result<Value> {
        Ok(
            json!({"schema":"finam.imoexf.reference-session.v1","day":self.day,"profile_sha256":PROFILE_SHA256,
            "regular_slots_accounted":self.inputs.len(),"model":self.engine,"mode":"reference_counterfactual",
            "live_credit":false,"order_emission_allowed":false}),
        )
    }
    pub fn complete(&self) -> bool {
        self.inputs.len() == 101 && self.engine.position.is_none() && self.engine.pending.is_none()
    }
    pub fn checkpoint(&self) -> Result<Vec<u8>> {
        let raw = serde_json::to_vec(&Saved {
            schema: "finam.imoexf.reference-checkpoint.v1".into(),
            profile_sha256: PROFILE_SHA256.into(),
            day: self.day,
            previous: self.previous.clone(),
            previous2: self.previous2.clone(),
            inputs: self.inputs.clone(),
            state: self.state()?,
        })?;
        ensure!(raw.len() < 4 * 1024 * 1024, "reference checkpoint bound");
        Ok(raw)
    }
    pub fn restore(raw: &[u8]) -> Result<Self> {
        ensure!(raw.len() < 4 * 1024 * 1024, "reference checkpoint bound");
        let saved: Saved = serde_json::from_slice(raw)?;
        ensure!(
            saved.schema == "finam.imoexf.reference-checkpoint.v1"
                && saved.profile_sha256 == PROFILE_SHA256
                && saved.inputs.len() <= 101,
            "reference checkpoint identity"
        );
        let mut session = Self::new(saved.day, saved.previous, saved.previous2)?;
        for input in saved.inputs {
            session.observe(input)?;
        }
        ensure!(
            session.state()? == saved.state,
            "reference checkpoint causal replay"
        );
        Ok(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session() -> ReferenceSession {
        let day = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        let anchor = |age| {
            let date = day - Duration::days(age);
            Anchor {
                day: date,
                first: date.and_hms_opt(7, 0, 0).unwrap(),
                last: date.and_hms_opt(23, 40, 0).unwrap(),
                high: 102.,
                low: 98.,
                close: 100.,
                count: 101,
                source_sha256: "a".repeat(64),
            }
        };
        ReferenceSession::new(day, anchor(1), anchor(2)).unwrap()
    }
    #[test]
    fn new_facade_matches_existing_kernel_and_causal_checkpoint() {
        let mut s = session();
        let before = s.state().unwrap();
        let b = ReferenceBar {
            ts_local: s.day.and_hms_opt(7, 0, 0).unwrap(),
            open: 100.1,
            high: 100.1,
            low: 100.1,
            close: 100.1,
            volume: 1.,
        };
        let mut expected = s.engine.clone();
        expected.step_frozen(&b.kernel()).unwrap();
        s.observe(Input::Bar { bar: b }).unwrap();
        assert_eq!(
            s.state().unwrap()["model"],
            serde_json::to_value(expected).unwrap()
        );
        assert_ne!(before, s.state().unwrap());
        let raw = s.checkpoint().unwrap();
        assert_eq!(
            ReferenceSession::restore(&raw).unwrap().state().unwrap(),
            s.state().unwrap()
        );
    }
    #[test]
    fn flat_empty_accounts_without_bar_and_gap_or_failed_step_never_mutates() {
        let mut s = session();
        let label = s.day.and_hms_opt(7, 0, 0).unwrap();
        s.observe(Input::ConfirmedEmpty { label }).unwrap();
        assert_eq!(s.state().unwrap()["regular_slots_accounted"], 1);
        assert!(s.state().unwrap()["model"]["events"]
            .as_array()
            .unwrap()
            .is_empty());
        let before = s.checkpoint().unwrap();
        assert!(s.observe(Input::ConfirmedEmpty { label }).is_err());
        assert_eq!(before, s.checkpoint().unwrap());
    }
    #[test]
    fn complete_reference_trace_uses_identical_kernel_transitions_and_trade_prices() {
        let mut s = session();
        let mut expected = s.engine.clone();
        let start = s.day.and_hms_opt(7, 0, 0).unwrap();
        for index in 0..101 {
            let price = if index < 10 {
                100.1
            } else if index < 24 {
                99.5
            } else {
                100.
            };
            let bar = ReferenceBar {
                ts_local: start + Duration::minutes(index * 10),
                open: price,
                high: price,
                low: price,
                close: price,
                volume: 1.,
            };
            expected.step_frozen(&bar.kernel()).unwrap();
            s.observe(Input::Bar { bar }).unwrap();
            assert_eq!(
                s.state().unwrap()["model"],
                serde_json::to_value(&expected).unwrap(),
                "index={index}"
            );
            if index == 23 {
                s = ReferenceSession::restore(&s.checkpoint().unwrap()).unwrap();
            }
        }
        assert!(s.complete());
        assert!(
            !expected.trades.is_empty(),
            "cover virtual fills, not only flat bars"
        );
        assert_eq!(
            ReferenceSession::restore(&s.checkpoint().unwrap())
                .unwrap()
                .state()
                .unwrap(),
            s.state().unwrap()
        );
    }
    #[test]
    fn empty_when_pending_never_fabricates_virtual_execution() {
        let mut s = session();
        let start = s.day.and_hms_opt(7, 0, 0).unwrap();
        s.observe(Input::Bar {
            bar: ReferenceBar {
                ts_local: start,
                open: 100.1,
                high: 100.1,
                low: 100.1,
                close: 100.1,
                volume: 1.,
            },
        })
        .unwrap();
        assert!(s.engine.pending.is_some());
        let checkpoint = s.checkpoint().unwrap();
        assert!(s
            .observe(Input::ConfirmedEmpty {
                label: start + Duration::minutes(10)
            })
            .is_err());
        assert_eq!(s.checkpoint().unwrap(), checkpoint);
    }
    #[test]
    fn empty_with_position_and_no_pending_is_no_trade_not_corruption() {
        let mut s = session();
        let start = s.day.and_hms_opt(7, 0, 0).unwrap();
        for index in 0..2 {
            s.observe(Input::Bar {
                bar: ReferenceBar {
                    ts_local: start + Duration::minutes(index * 10),
                    open: 100.1,
                    high: 100.1,
                    low: 100.1,
                    close: 100.1,
                    volume: 1.,
                },
            })
            .unwrap();
        }
        assert!(s.engine.position.is_some() && s.engine.pending.is_none());
        let before = serde_json::to_value(&s.engine).unwrap();
        s.observe(Input::ConfirmedEmpty {
            label: start + Duration::minutes(20),
        })
        .unwrap();
        assert_eq!(before, serde_json::to_value(&s.engine).unwrap());
        assert_eq!(s.inputs.len(), 3);
        s = ReferenceSession::restore(&s.checkpoint().unwrap()).unwrap();
        assert_eq!(before, serde_json::to_value(&s.engine).unwrap());
    }
}
