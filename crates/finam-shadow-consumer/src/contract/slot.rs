// Read-only adapter mirror. Source: crates/finam-md-gateway/src/m10/slot.rs @1297708a; no source mutation.
use super::calendar::Plan;
use super::{record_bar, validate_record};
use broker_core::{canonical_m1::aggregate_m1_window, event::Bar, MarketDataSourceKind};
use broker_finam::{
    sparse_m10::{AdmittedClosedM1Snapshot, ClosedM1RequestPlan, ClosedM1SnapshotEvidenceV1},
    ShadowInstrument,
};
use finam_md_gateway::{
    digest,
    publication::{Origin, Record},
    Error, Result,
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Coverage {
    pub generation: u64,
    pub from_ms: i64,
    pub through_ms: i64,
    pub observed_at_ms: i64,
}
impl Coverage {
    pub fn covers(&self, label: i64) -> bool {
        self.generation > 0
            && self.from_ms % 60000 == 0
            && self.through_ms % 60000 == 0
            && self.from_ms <= label
            && self.through_ms >= label + 600000
            && self.observed_at_ms >= self.through_ms + 1000
    }
    /// Eligibility of fresh preparation only. Retained Slot::validate stays strict.
    pub fn supports(&self, label: i64, rows: &[Record], now: i64) -> bool {
        self.covers(label)
            && self.observed_at_ms <= now
            && !rows.is_empty()
            && rows.iter().all(|r| {
                r.source == Origin::WsObserved
                    && r.connection_generation == self.generation
                    && r.received_at_ms >= self.from_ms
                    && r.finalized_at_ms <= self.observed_at_ms
            })
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    content = "evidence",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(crate) enum Proof {
    Ws(Coverage),
    Rest(ClosedM1SnapshotEvidenceV1),
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Slot {
    pub schema: String,
    pub instrument: ShadowInstrument,
    pub day_start_ms: i64,
    pub plan_sha256: String,
    pub open_ms: i64,
    pub close_ms: i64,
    pub bar: Option<Bar>,
    pub minute_bitmap: u16,
    pub m1: Vec<Record>,
    pub proof: Proof,
    pub checked_at_ms: i64,
    pub checked_at: chrono::DateTime<chrono::Utc>,
}
impl Slot {
    /// Synthetic historical fixture only: production never mints old timestamps.
    #[cfg(test)]
    pub(crate) fn historical_fixture(
        plan: &Plan,
        label: i64,
        mut raw: ClosedM1SnapshotEvidenceV1,
    ) -> Self {
        let checked_at = dt(label + 601001).unwrap();
        for part in &mut raw.parts {
            part.requested_at = checked_at;
            part.received_at = checked_at;
        }
        let admitted = AdmittedClosedM1Snapshot::admit_for(
            plan.instrument,
            raw.clone(),
            &request(label).unwrap(),
            checked_at,
        )
        .unwrap();
        let m1 = admitted
            .bars()
            .map(|b| {
                let mut r = Record::from_bar(
                    b,
                    plan.instrument,
                    Origin::RestRecovery,
                    checked_at.timestamp_millis(),
                    checked_at.timestamp_millis(),
                    0,
                )
                .unwrap();
                r.candidate_at_ms = checked_at.timestamp_millis();
                r
            })
            .collect();
        let mut s = Self {
            schema: "finam.md.m10-slot.v2".into(),
            instrument: plan.instrument,
            day_start_ms: plan.day_start_ms,
            plan_sha256: plan.fingerprint().unwrap(),
            open_ms: label,
            close_ms: label + 600000,
            bar: None,
            minute_bitmap: 0,
            m1,
            proof: Proof::Rest(raw),
            checked_at_ms: checked_at.timestamp_millis(),
            checked_at,
        };
        let (bar, bitmap) = s.aggregate().unwrap();
        s.bar = bar;
        s.minute_bitmap = bitmap;
        s.validate(plan).unwrap();
        s
    }
    /// Only an admitted, not-yet-published candidate can be retried for missing
    /// labels. Invalid known records are still fatal, never reclassified.
    pub fn compare_candidate_known(&self, known: &[Record]) -> Result<usize> {
        for old in known {
            validate_record(old, self.instrument)?;
        }
        if known
            .iter()
            .any(|old| !self.m1.iter().any(|r| r.open_ms == old.open_ms))
        {
            return Err(Error::CandidateInputsChanged);
        }
        self.compare_known(known)
    }
    /// A mandatory snapshot cannot erase an already known minute. Changed
    /// prices remain explicit revisions, not a silent mutation of M1 history.
    pub fn compare_known(&self, known: &[Record]) -> Result<usize> {
        let mut revised = 0;
        for old in known {
            validate_record(old, self.instrument)?;
            let Some(new) = self.m1.iter().find(|r| r.open_ms == old.open_ms) else {
                return Err(Error::CanonicalIntegrity);
            };
            if new.values_hash()? != old.values_hash()? {
                revised += 1;
            }
        }
        Ok(revised)
    }
    pub fn build(plan: &Plan, label: i64, m1: Vec<Record>, proof: Proof, now: i64) -> Result<Self> {
        let checked_at = chrono::Utc::now();
        if checked_at.timestamp_millis() < now {
            return Err(Error::Clock);
        }
        let mut value = Self {
            schema: "finam.md.m10-slot.v2".into(),
            instrument: plan.instrument,
            day_start_ms: plan.day_start_ms,
            plan_sha256: plan.fingerprint()?,
            open_ms: label,
            close_ms: label.checked_add(600000).ok_or(Error::Range)?,
            bar: None,
            minute_bitmap: 0,
            m1,
            proof,
            checked_at_ms: checked_at.timestamp_millis(),
            checked_at,
        };
        let (bar, bitmap) = value.aggregate()?;
        value.bar = bar;
        value.minute_bitmap = bitmap;
        value.validate(plan)?;
        Ok(value)
    }
    pub fn rest(
        plan: &Plan,
        label: i64,
        raw: ClosedM1SnapshotEvidenceV1,
        now: i64,
    ) -> Result<Self> {
        let request = request(label)?;
        let admitted = AdmittedClosedM1Snapshot::admit_for(
            plan.instrument,
            raw.clone(),
            &request,
            chrono::Utc::now(),
        )
        .map_err(|_| Error::Protocol)?;
        let received = raw
            .parts
            .first()
            .ok_or(Error::Protocol)?
            .received_at
            .timestamp_millis();
        let m1 = admitted
            .bars()
            .map(|b| {
                Record::from_bar(
                    b,
                    plan.instrument,
                    Origin::RestRecovery,
                    received,
                    received,
                    0,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        let checked = chrono::Utc::now().timestamp_millis();
        if checked < now {
            return Err(Error::Clock);
        }
        Self::build(plan, label, m1, Proof::Rest(raw), checked)
    }
    fn aggregate(&self) -> Result<(Option<Bar>, u16)> {
        if self.m1.is_empty() {
            return Ok((None, 0));
        }
        let rows = self.m1.iter().map(record_bar).collect::<Result<Vec<_>>>()?;
        let v = aggregate_m1_window(&self.instrument.instrument(), dt(self.open_ms)?, &rows)
            .map_err(|_| Error::CanonicalIntegrity)?;
        let mut b = v.provisional_bar;
        b.is_final = true;
        b.source_kind = if matches!(self.proof, Proof::Ws(_)) {
            MarketDataSourceKind::LiveStream
        } else {
            MarketDataSourceKind::HistoricalPoll
        };
        Ok((Some(b), v.minute_bitmap))
    }
    pub fn fingerprint(&self) -> Result<String> {
        let rows = self
            .m1
            .iter()
            .map(Record::values_hash)
            .collect::<Result<Vec<_>>>()?;
        Ok(digest(
            &serde_json::to_vec(&(
                self.instrument,
                self.day_start_ms,
                &self.plan_sha256,
                self.open_ms,
                self.close_ms,
                self.minute_bitmap,
                rows,
            ))
            .map_err(|_| Error::CanonicalIntegrity)?,
        ))
    }
    pub fn validate(&self, plan: &Plan) -> Result<()> {
        let calendar = plan.admitted_calendar()?;
        if self.schema != "finam.md.m10-slot.v2"
            || self.instrument != plan.instrument
            || self.day_start_ms != plan.day_start_ms
            || self.plan_sha256 != plan.fingerprint()?
            || !plan.labels.contains(&self.open_ms)
            || self.close_ms != self.open_ms + 600000
            || self.checked_at_ms < self.close_ms + 1000
            || self.checked_at.timestamp_millis() != self.checked_at_ms
            || self.m1.len() > 10
        {
            return Err(Error::CanonicalIntegrity);
        }
        for r in &self.m1 {
            validate_record(r, self.instrument)?;
            if !calendar.permits_m1(r.open_ms, r.close_ms) {
                return Err(Error::Calendar);
            }
            if r.candidate_at_ms > self.checked_at_ms
                || r.open_ms < self.open_ms
                || r.open_ms >= self.close_ms
            {
                return Err(Error::CanonicalIntegrity);
            }
        }
        let (bar, bitmap) = self.aggregate()?;
        if bar != self.bar || bitmap != self.minute_bitmap {
            return Err(Error::CanonicalIntegrity);
        }
        match &self.proof {
            Proof::Ws(c) => {
                if self.bar.is_none()
                    || !c.covers(self.open_ms)
                    || c.observed_at_ms > self.checked_at_ms
                    || self.open_ms == *plan.labels.last().ok_or(Error::Calendar)?
                    || self.m1.iter().any(|r| {
                        r.source != Origin::WsObserved
                            || r.connection_generation != c.generation
                            || r.received_at_ms < c.from_ms
                            || r.finalized_at_ms > c.observed_at_ms
                    })
                {
                    return Err(Error::CanonicalIntegrity);
                }
            }
            Proof::Rest(raw) => {
                let admitted = AdmittedClosedM1Snapshot::admit_for(
                    self.instrument,
                    raw.clone(),
                    &request(self.open_ms)?,
                    self.checked_at,
                )
                .map_err(|_| Error::CanonicalIntegrity)?;
                let rows = admitted.bars().collect::<Vec<_>>();
                if rows.len() != self.m1.len() {
                    return Err(Error::CanonicalIntegrity);
                }
                let received = raw
                    .parts
                    .first()
                    .ok_or(Error::CanonicalIntegrity)?
                    .received_at
                    .timestamp_millis();
                for (raw, r) in rows.into_iter().zip(&self.m1) {
                    let b = record_bar(r)?;
                    if r.source != Origin::RestRecovery
                        || r.received_at_ms != received
                        || r.finalized_at_ms != received
                        || &b != raw
                    {
                        return Err(Error::CanonicalIntegrity);
                    }
                }
            }
        }
        Ok(())
    }
}
fn dt(ms: i64) -> Result<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::from_timestamp_millis(ms).ok_or(Error::Range)
}
fn request(label: i64) -> Result<ClosedM1RequestPlan> {
    ClosedM1RequestPlan::new(dt(label)?, dt(label + 600000)?, vec![dt(label + 600000)?])
        .map_err(|_| Error::Range)
}
