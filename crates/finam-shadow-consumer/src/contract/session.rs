use super::{Plan, Slot};
use finam_md_gateway::{digest, Error, Result};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Eod {
    pub schema: String,
    pub scope: String,
    pub plan: Plan,
    pub slots_sha256: String,
    pub slot_count: usize,
    pub empty_labels: Vec<i64>,
    pub complete_bars: bool,
    pub completed_at_ms: i64,
}
impl Eod {
    pub fn build(plan: Plan, slots: Vec<Slot>, now: i64) -> Result<Self> {
        if slots.len() != plan.labels.len()
            || slots.iter().map(|s| s.open_ms).collect::<Vec<_>>() != plan.labels
        {
            return Err(Error::CanonicalIntegrity);
        }
        for s in &slots {
            s.validate(&plan)?;
            if s.checked_at_ms > now {
                return Err(Error::Clock);
            }
        }
        let empty_labels = slots
            .iter()
            .filter(|s| s.bar.is_none())
            .map(|s| s.open_ms)
            .collect::<Vec<_>>();
        let v = Self {
            schema: "finam.md.eod-accounted.v2".into(),
            scope: "retained_plan_inventory_only".into(),
            plan,
            slots_sha256: digest(
                &serde_json::to_vec(&slots).map_err(|_| Error::CanonicalIntegrity)?,
            ),
            slot_count: slots.len(),
            complete_bars: empty_labels.is_empty(),
            empty_labels,
            completed_at_ms: now,
        };
        v.validate()?;
        Ok(v)
    }
    pub fn validate(&self) -> Result<()> {
        self.plan.validate()?;
        if self.schema != "finam.md.eod-accounted.v2"
            || self.scope != "retained_plan_inventory_only"
            || self.completed_at_ms < self.plan.close_ms() + 1000
            || self.slot_count != self.plan.labels.len()
            || self.complete_bars != self.empty_labels.is_empty()
            || self.empty_labels.windows(2).any(|w| w[0] >= w[1])
            || self
                .empty_labels
                .iter()
                .any(|v| !self.plan.labels.contains(v))
            || self.slots_sha256.len() != 64
        {
            return Err(Error::CanonicalIntegrity);
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(crate) enum Session {
    Plan(Plan),
    Eod(Eod),
}
impl Session {
    pub(crate) fn id(&self) -> String {
        match self {
            Self::Plan(p) => format!("{}-0", p.day_start_ms),
            Self::Eod(e) => format!("{}-1", e.plan.day_start_ms),
        }
    }
    pub(crate) fn fingerprint(&self) -> Result<String> {
        match self {
            Self::Plan(p) => p.fingerprint(),
            Self::Eod(e) => Ok(digest(
                &serde_json::to_vec(&(
                    &e.schema,
                    &e.scope,
                    e.plan.fingerprint()?,
                    &e.slots_sha256,
                    e.slot_count,
                    &e.empty_labels,
                    e.complete_bars,
                ))
                .map_err(|_| Error::CanonicalIntegrity)?,
            )),
        }
    }
}
