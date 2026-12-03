use super::{Plan, Slot};
use crate::{
    digest,
    publication::{Published, Publisher, APPEND},
    Error, Result,
};
use broker_finam::ShadowInstrument;
use serde::{Deserialize, Serialize};
use std::time::Duration;
mod commit;
mod lifecycle;
pub(crate) mod receipts;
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
    fn id(&self) -> String {
        match self {
            Self::Plan(p) => format!("{}-0", p.day_start_ms),
            Self::Eod(e) => format!("{}-1", e.plan.day_start_ms),
        }
    }
    fn fingerprint(&self) -> Result<String> {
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
pub(crate) struct Store {
    pub source: Publisher,
    slots: String,
    sessions: String,
    instrument: ShadowInstrument,
    frontier: String,
    cache: tokio::sync::Mutex<Option<commit::VerifiedPrefix>>,
}
impl Store {
    pub(crate) async fn verified_closed_day(&self, p: &Plan) -> Result<(Eod, Vec<Slot>)> {
        let id = format!("{}-1", p.day_start_ms);
        let rows = self.rows(&self.sessions, &id, &id, false, 1).await?;
        let Session::Eod(e) = self
            .decode_session(rows.first().ok_or(Error::CanonicalIntegrity)?)
            .await?
        else {
            return Err(Error::CanonicalIntegrity);
        };
        let slots = self.day_slots(p).await?;
        if e.plan != *p || Eod::build(p.clone(), slots.clone(), e.completed_at_ms)? != e {
            return Err(Error::CanonicalIntegrity);
        }
        Ok((e, slots))
    }
    pub fn new(source: Publisher, prefix: &str, i: ShadowInstrument) -> Self {
        let base = format!("{prefix}:{}", i.symbol().to_ascii_lowercase());
        Self {
            source,
            slots: format!("{base}:m10"),
            sessions: format!("{base}:sessions"),
            instrument: i,
            frontier: format!("{base}:m10-frontier"),
            cache: tokio::sync::Mutex::new(None),
        }
    }
    async fn rows(
        &self,
        key: &str,
        start: &str,
        end: &str,
        reverse: bool,
        count: usize,
    ) -> Result<Vec<redis::streams::StreamId>> {
        let mut c = self.source.connection();
        let mut cmd = redis::cmd(if reverse { "XREVRANGE" } else { "XRANGE" });
        cmd.arg(key).arg(start).arg(end).arg("COUNT").arg(count);
        let r: redis::streams::StreamRangeReply =
            tokio::time::timeout(Duration::from_secs(3), cmd.query_async(&mut c))
                .await
                .map_err(|_| Error::RedisUnavailable)?
                .map_err(|e: redis::RedisError| {
                    if e.code() == Some("WRONGTYPE") {
                        Error::CanonicalIntegrity
                    } else {
                        Error::RedisUnavailable
                    }
                })?;
        Ok(r.ids)
    }
    fn fields(row: &redis::streams::StreamId) -> Result<(String, String)> {
        if row.map.len() != 2 {
            return Err(Error::CanonicalIntegrity);
        }
        let get = |k: &str| {
            redis::from_redis_value::<String>(row.map.get(k).ok_or(Error::CanonicalIntegrity)?)
                .map_err(|_| Error::CanonicalIntegrity)
        };
        let payload = get("payload")?;
        if payload.len() > 262144 {
            return Err(Error::CanonicalIntegrity);
        }
        Ok((get("values_sha256")?, payload))
    }
    fn decode_slot(&self, row: &redis::streams::StreamId) -> Result<Slot> {
        let (sha, payload) = Self::fields(row)?;
        let s: Slot = serde_json::from_str(&payload).map_err(|_| Error::CanonicalIntegrity)?;
        if s.instrument != self.instrument
            || row.id != format!("{}-0", s.open_ms)
            || s.fingerprint()? != sha
        {
            return Err(Error::CanonicalIntegrity);
        }
        Ok(s)
    }
    #[cfg(test)]
    pub async fn slot_tail(&self) -> Result<Option<Slot>> {
        self.rows(&self.slots, "+", "-", true, 1)
            .await?
            .first()
            .map(|v| self.decode_slot(v))
            .transpose()
    }
    pub async fn day_slots(&self, plan: &Plan) -> Result<Vec<Slot>> {
        plan.validate()?;
        let start = format!("{}-0", plan.labels.first().ok_or(Error::Calendar)?);
        let end = format!("{}-0", plan.labels.last().ok_or(Error::Calendar)?);
        let raw = self.rows(&self.slots, &start, &end, false, 145).await?;
        let rows = raw
            .iter()
            .map(|r| self.decode_slot(r))
            .collect::<Result<Vec<_>>>()?;
        if rows.len() != plan.labels.len()
            || rows.iter().map(|s| s.open_ms).collect::<Vec<_>>() != plan.labels
        {
            return Err(Error::CanonicalIntegrity);
        }
        for s in &rows {
            s.validate(plan)?;
        }
        Ok(rows)
    }
    pub async fn session(&self) -> Result<Option<Session>> {
        self.source.validate_live().await?;
        let rows = self.rows(&self.sessions, "+", "-", true, 1).await?;
        let Some(row) = rows.first() else {
            return Ok(None);
        };
        self.decode_session(row).await.map(Some)
    }
    async fn decode_session(&self, row: &redis::streams::StreamId) -> Result<Session> {
        let (sha, payload) = Self::fields(row)?;
        let s: Session = serde_json::from_str(&payload).map_err(|_| Error::CanonicalIntegrity)?;
        if row.id != s.id() || sha != s.fingerprint()? {
            return Err(Error::CanonicalIntegrity);
        }
        match &s {
            Session::Plan(p) => {
                p.validate()?;
                if p.instrument != self.instrument {
                    return Err(Error::CanonicalIntegrity);
                }
            }
            Session::Eod(e) => {
                e.validate()?;
                if e.plan.instrument != self.instrument {
                    return Err(Error::CanonicalIntegrity);
                }
                let expected = Eod::build(
                    e.plan.clone(),
                    self.day_slots(&e.plan).await?,
                    e.completed_at_ms,
                )?;
                if &expected != e {
                    return Err(Error::CanonicalIntegrity);
                }
            }
        }
        Ok(s)
    }
    async fn append(
        &self,
        key: &str,
        id: &str,
        sha: &str,
        payload: &str,
        ranges: Vec<(i64, i64)>,
    ) -> Result<Published> {
        let r = self
            .source
            .invoke(
                APPEND,
                &[key.to_owned()],
                &[id.to_owned(), sha.to_owned(), payload.to_owned()],
                crate::continuous::fence::Change {
                    tail: (
                        key.to_owned(),
                        (id.to_owned(), sha.to_owned(), payload.to_owned()),
                    ),
                    frontier: None,
                    ranges,
                },
            )
            .await?;
        match r.first().map(String::as_str) {
            Some("APPENDED") => Ok(Published::Appended),
            Some("DUPLICATE") => Ok(Published::ExactDuplicate),
            _ => Err(Error::CanonicalIntegrity),
        }
    }
    #[cfg(test)]
    pub async fn append_slot(&self, s: &Slot, plan: &Plan) -> Result<Published> {
        s.validate(plan)?;
        let inventory = self.source.inventory(s.open_ms, s.close_ms).await?;
        self.commit_slot(s, plan, inventory).await
    }
    pub async fn append_session(&self, s: &Session) -> Result<Published> {
        match s {
            Session::Plan(p) => p.validate()?,
            Session::Eod(e) => {
                e.validate()?;
                let expected = Eod::build(
                    e.plan.clone(),
                    self.day_slots(&e.plan).await?,
                    e.completed_at_ms,
                )?;
                if expected != *e {
                    return Err(Error::CanonicalIntegrity);
                }
            }
        }
        let id = s.id();
        let sha = s.fingerprint()?;
        let status = self
            .append(
                &self.sessions,
                &id,
                &sha,
                &serde_json::to_string(s).map_err(|_| Error::CanonicalIntegrity)?,
                match s {
                    Session::Plan(p) => p,
                    Session::Eod(e) => &e.plan,
                }
                .labels
                .iter()
                .map(|label| (*label, *label + 600000))
                .collect(),
            )
            .await?;
        let rows = self.rows(&self.sessions, &id, &id, false, 1).await?;
        let retained = self
            .decode_session(rows.first().ok_or(Error::CanonicalIntegrity)?)
            .await?;
        if retained.fingerprint() != Ok(sha) {
            return Err(Error::CanonicalIntegrity);
        }
        Ok(status)
    }
}
