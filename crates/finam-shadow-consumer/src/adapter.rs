//! Strict, file/DTO-level canonical projection for reference-only processing.
//! This is NOT a live Redis/persistence witness. Network binding is a later gate.
use crate::{
    contract::{
        session::{Eod, Session},
        Plan, Slot,
    },
    digest,
};
use anyhow::{ensure, Context, Result};
use broker_finam::ShadowInstrument;
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, Timelike};
use finam_shadow_models::reference::{Anchor, Input, ReferenceBar};
use serde::{Deserialize, Serialize};

fn checked<T>(r: finam_md_gateway::Result<T>) -> Result<T> {
    r.map_err(|e| anyhow::anyhow!("canonical contract: {e:?}"))
}
fn parse<T: serde::de::DeserializeOwned>(raw: &str) -> Result<T> {
    Ok(serde_json::from_value(checked(crate::strict::parse(raw))?)?)
}
fn sha(s: &str) -> Result<()> {
    ensure!(
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "digest syntax"
    );
    Ok(())
}
pub(crate) fn local(ms: i64) -> Result<NaiveDateTime> {
    Ok(DateTime::from_timestamp_millis(ms)
        .context("timestamp")?
        .naive_utc()
        + Duration::hours(3))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub dataset: String,
    pub binding_sha256: String,
    pub nonce: String,
    pub descriptor_sha256: String,
}
impl Binding {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.dataset.is_empty()
                && self.dataset.len() <= 64
                && self
                    .dataset
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "dataset"
        );
        for s in [&self.binding_sha256, &self.nonce, &self.descriptor_sha256] {
            sha(s)?;
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub values_sha256: String,
    pub payload: String,
}
impl Entry {
    fn bounded(&self) -> Result<()> {
        sha(&self.values_sha256)?;
        ensure!(
            !self.payload.is_empty() && self.payload.len() <= 262144 && self.id.len() < 64,
            "entry bound"
        );
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DayExport {
    pub descriptor_payload: String,
    pub started: String,
    pub sessions: Vec<Entry>,
    pub slots: Vec<Entry>,
    pub frontier: Option<String>,
    pub latest_m10_tail: Option<Entry>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Descriptor {
    schema: String,
    dataset: String,
    binding: String,
    nonce: String,
}
#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Frontier {
    plan: String,
    count: usize,
    tail: String,
    chain: String,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    WeekdayOnly,
    DsvdAware,
}
impl Profile {
    pub fn decisions(self, day: NaiveDate) -> bool {
        day.weekday().num_days_from_monday() < 5
            && day != NaiveDate::from_ymd_opt(2026, 11, 4).unwrap()
    }
    pub fn context(self, day: NaiveDate) -> bool {
        day != NaiveDate::from_ymd_opt(2026, 11, 4).unwrap()
            && (self == Self::DsvdAware || day.weekday().num_days_from_monday() < 5)
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    PreopenContext,
    Regular,
    ProfileContextOnly,
}
#[derive(Clone)]
pub struct VerifiedDay {
    binding: Binding,
    plan: Plan,
    slots: Vec<Slot>,
    entries: Vec<Entry>,
    eod: Option<Eod>,
    fingerprint: String,
}
/// Immutable identity of a *sealed* retained day, including exact wire bytes
/// of Plan, every slot and EOD. Excludes changing global/latest-day witnesses.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DayAuthority {
    pub day: NaiveDate,
    pub plan_sha256: String,
    pub canonical_sha256: String,
}
impl VerifiedDay {
    pub fn validate(binding: &Binding, raw: DayExport) -> Result<Self> {
        Self::validate_instrument(binding, raw, ShadowInstrument::Imoexf)
    }

    // The deployed IMOEXF entry above remains fixed. Additional offline
    // consumers select their own compile-time instrument explicitly.
    pub(crate) fn validate_instrument(
        binding: &Binding,
        raw: DayExport,
        instrument: ShadowInstrument,
    ) -> Result<Self> {
        binding.validate()?;
        ensure!(
            raw.descriptor_payload.len() < 4096
                && digest(raw.descriptor_payload.as_bytes()) == binding.descriptor_sha256,
            "descriptor bytes"
        );
        let d: Descriptor = parse(&raw.descriptor_payload)?;
        ensure!(
            d.schema == "finam.md.dataset.v1"
                && d.dataset == binding.dataset
                && d.binding == binding.binding_sha256
                && d.nonce == binding.nonce
                && raw.started == binding.nonce,
            "foreign/missing dataset identity"
        );
        ensure!(
            (1..=2).contains(&raw.sessions.len()) && raw.slots.len() <= 144,
            "bounded day"
        );
        let mut sessions = vec![];
        for entry in &raw.sessions {
            entry.bounded()?;
            let s: Session = parse(&entry.payload)?;
            ensure!(
                s.id() == entry.id && checked(s.fingerprint())? == entry.values_sha256,
                "session id/hash"
            );
            sessions.push(s);
        }
        let Session::Plan(plan) = sessions.remove(0) else {
            anyhow::bail!("Plan must precede EOD")
        };
        checked(plan.validate())?;
        ensure!(
            plan.instrument == instrument,
            "foreign Plan instrument"
        );
        let mut slots = vec![];
        let mut chain = digest(b"finam.md.m10-prefix.v1");
        for (index, entry) in raw.slots.iter().enumerate() {
            entry.bounded()?;
            let slot: Slot = parse(&entry.payload)?;
            checked(slot.validate(&plan))?;
            ensure!(
                plan.labels.get(index) == Some(&slot.open_ms)
                    && entry.id == format!("{}-0", slot.open_ms)
                    && checked(slot.fingerprint())? == entry.values_sha256,
                "slot order/id/hash"
            );
            chain = digest(&serde_json::to_vec(&(
                &chain,
                &entry.id,
                &entry.values_sha256,
                digest(entry.payload.as_bytes()),
            ))?);
            slots.push(slot);
        }
        let eod = match sessions.pop() {
            Some(Session::Eod(e)) => {
                checked(e.validate())?;
                ensure!(
                    e.plan == plan
                        && checked(Eod::build(plan.clone(), slots.clone(), e.completed_at_ms))?
                            == e,
                    "EOD inventory"
                );
                Some(e)
            }
            None => None,
            _ => anyhow::bail!("duplicate Plan"),
        };
        if let Some(tail) = &raw.latest_m10_tail {
            tail.bounded()?;
            let s: Slot = parse(&tail.payload)?;
            ensure!(
                tail.id == format!("{}-0", s.open_ms)
                    && checked(s.fingerprint())? == tail.values_sha256
                    && s.instrument == plan.instrument,
                "tail binding"
            );
            if s.day_start_ms == plan.day_start_ms {
                ensure!(
                    raw.slots.last() == Some(tail),
                    "tail not actual retained prefix"
                );
                let frontier: Frontier =
                    parse(raw.frontier.as_deref().context("missing frontier")?)?;
                ensure!(
                    frontier
                        == Frontier {
                            plan: checked(plan.fingerprint())?,
                            count: slots.len(),
                            tail: tail.id.clone(),
                            chain
                        },
                    "frontier prefix witness"
                );
            } else if s.day_start_ms > plan.day_start_ms {
                ensure!(eod.is_some(), "newer day while target Plan open");
            } else {
                ensure!(
                    slots.is_empty() && eod.is_none(),
                    "old frontier cannot cover current published rows"
                );
                let frontier: Frontier =
                    parse(raw.frontier.as_deref().context("previous frontier")?)?;
                ensure!(
                    frontier.tail == tail.id && frontier.plan == s.plan_sha256,
                    "previous frontier binding"
                );
            }
        } else {
            ensure!(
                slots.is_empty() && raw.frontier.is_none(),
                "lost known tail/frontier"
            );
        }
        let fingerprint = digest(&serde_json::to_vec(&(binding, &raw.sessions, &raw.slots))?);
        Ok(Self {
            binding: binding.clone(),
            plan,
            slots,
            entries: raw.slots,
            eod,
            fingerprint,
        })
    }
    pub fn day(&self) -> Result<NaiveDate> {
        Ok(local(self.plan.day_start_ms)?.date())
    }
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
    pub fn sealed_authority(&self) -> Result<DayAuthority> {
        ensure!(self.is_sealed(), "accepted EOD missing");
        Ok(DayAuthority {
            day: self.day()?,
            plan_sha256: self.plan_sha256()?,
            canonical_sha256: self.fingerprint.clone(),
        })
    }
    pub fn binding(&self) -> &Binding {
        &self.binding
    }
    pub fn len(&self) -> usize {
        self.slots.len()
    }
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
    pub fn is_sealed(&self) -> bool {
        self.eod.is_some()
    }
    pub fn plan_sha256(&self) -> Result<String> {
        checked(self.plan.fingerprint())
    }
    pub(crate) fn labels(&self) -> &[i64] {
        &self.plan.labels
    }
    pub(crate) fn retained_calendar(&self) -> Result<crate::contract::calendar::Calendar> {
        checked(self.plan.admitted_calendar())
    }
    pub fn role(&self, index: usize, profile: Profile) -> Result<Role> {
        let slot = self.slots.get(index).context("missing canonical slot")?;
        let label = local(slot.open_ms)?;
        let minute = label.hour() * 60 + label.minute();
        if minute == 410 && checked(self.plan.admitted_calendar())?.phase(slot.open_ms) == "auction"
        {
            Ok(Role::PreopenContext)
        } else if !profile.decisions(label.date()) {
            Ok(Role::ProfileContextOnly)
        } else {
            ensure!(
                (420..=1420).contains(&minute) && minute % 10 == 0,
                "unsupported model/Plan role"
            );
            Ok(Role::Regular)
        }
    }
    pub fn model_input(&self, index: usize) -> Result<Input> {
        let slot = self.slots.get(index).context("slot")?;
        let label = local(slot.open_ms)?;
        if let Some(bar) = &slot.bar {
            let price = |p: &rust_decimal::Decimal| -> Result<f64> {
                let v = p.to_string().parse::<f64>()?;
                ensure!(v.is_finite(), "numeric overflow");
                Ok(v)
            };
            Ok(Input::Bar {
                bar: ReferenceBar {
                    ts_local: label,
                    open: price(&bar.open)?,
                    high: price(&bar.high)?,
                    low: price(&bar.low)?,
                    close: price(&bar.close)?,
                    volume: price(&bar.volume)?,
                },
            })
        } else {
            Ok(Input::ConfirmedEmpty { label })
        }
    }
    pub(crate) fn entry(&self, index: usize) -> Result<&Entry> {
        self.entries.get(index).context("missing canonical record")
    }
    pub(crate) fn open_ms(&self, index: usize) -> Result<i64> {
        Ok(self.slots.get(index).context("slot")?.open_ms)
    }
    pub fn anchor(&self) -> Result<Anchor> {
        ensure!(self.is_sealed(), "CONTEXT_HOLD: unsealed previous session");
        let mut bars = vec![];
        for index in 0..self.len() {
            if self.role(index, Profile::DsvdAware)? != Role::PreopenContext {
                if let Input::Bar { bar } = self.model_input(index)? {
                    bars.push(bar);
                }
            }
        }
        let first = bars.first().context("CONTEXT_HOLD: no priced context")?;
        let last = bars.last().unwrap();
        Ok(Anchor {
            day: self.day()?,
            first: first.ts_local,
            last: last.ts_local,
            high: bars
                .iter()
                .map(|b| b.high)
                .fold(f64::NEG_INFINITY, f64::max),
            low: bars.iter().map(|b| b.low).fold(f64::INFINITY, f64::min),
            close: last.close,
            count: bars.len(),
            source_sha256: self.fingerprint.clone(),
        })
    }
}
/// Expected sessions are an independent, approved calendar input, never inferred
/// from returned rows. A missing latest required day cannot cause Friday fallback.
pub fn context_anchors(
    target: NaiveDate,
    profile: Profile,
    expected_sessions: &[NaiveDate],
    days: &[VerifiedDay],
) -> Result<(Anchor, Anchor)> {
    ensure!(
        expected_sessions.windows(2).all(|w| w[0] < w[1]),
        "calendar duplicate/order"
    );
    ensure!(
        expected_sessions.contains(&target),
        "CONTEXT_HOLD: target absent from approved calendar"
    );
    let required: Vec<_> = expected_sessions
        .iter()
        .copied()
        .filter(|d| *d < target && profile.context(*d))
        .rev()
        .take(2)
        .collect();
    ensure!(
        required.len() == 2,
        "CONTEXT_HOLD: two eligible prior sessions required"
    );
    let find = |d| -> Result<Anchor> {
        let matching: Vec<_> = days.iter().filter(|v| v.day().ok() == Some(d)).collect();
        ensure!(
            matching.len() == 1,
            "CONTEXT_HOLD: latest required context missing/duplicate"
        );
        matching[0].anchor()
    };
    Ok((find(required[0])?, find(required[1])?))
}
