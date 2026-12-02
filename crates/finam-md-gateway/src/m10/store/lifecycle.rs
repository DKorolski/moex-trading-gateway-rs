//! Exclusive, bounded full retained validation for restart/manual maintenance.
use super::*;
use std::collections::BTreeMap;
type Token = (String, String, String);
pub(crate) struct Audit {
    pub m10_rows: usize,
    pub session_rows: usize,
    pub m10_tail: Option<Token>,
    pub session_tail: Option<Token>,
    pub plans: Vec<(Plan, bool)>,
}
impl Store {
    pub(crate) async fn audit_retained(
        &self,
        max_slots: usize,
        max_sessions: usize,
    ) -> Result<Audit> {
        let mut plans = BTreeMap::<String, (Plan, bool)>::new();
        let mut cursor = "-".to_owned();
        let mut session_tail = None;
        let mut last_day = None;
        let mut open = false;
        let mut session_rows = 0;
        loop {
            let page = self.rows(&self.sessions, &cursor, "+", false, 16).await?;
            if page.is_empty() {
                break;
            }
            for row in &page {
                session_rows += 1;
                if session_rows > max_sessions {
                    return Err(Error::Capacity);
                }
                match self.decode_session(row).await? {
                    Session::Plan(p) => {
                        if open || last_day.is_some_and(|day| day >= p.day_start_ms) {
                            return Err(Error::CanonicalIntegrity);
                        }
                        last_day = Some(p.day_start_ms);
                        open = true;
                        plans.insert(p.fingerprint()?, (p, false));
                    }
                    Session::Eod(e) => {
                        if !open || last_day != Some(e.plan.day_start_ms) {
                            return Err(Error::CanonicalIntegrity);
                        }
                        let entry = plans
                            .get_mut(&e.plan.fingerprint()?)
                            .ok_or(Error::CanonicalIntegrity)?;
                        if entry.0 != e.plan {
                            return Err(Error::CanonicalIntegrity);
                        }
                        entry.1 = true;
                        open = false;
                    }
                }
                let (h, p) = Self::fields(row)?;
                session_tail = Some((row.id.clone(), h, p));
            }
            cursor = format!("({}", page.last().ok_or(Error::CanonicalIntegrity)?.id);
        }
        let mut cursor = "-".to_owned();
        let mut counts = BTreeMap::<String, usize>::new();
        let mut m10_tail = None;
        let mut m10_rows = 0;
        loop {
            let page = self.rows(&self.slots, &cursor, "+", false, 16).await?;
            if page.is_empty() {
                break;
            }
            for row in &page {
                m10_rows += 1;
                if m10_rows > max_slots {
                    return Err(Error::Capacity);
                }
                let slot = self.decode_slot(row)?;
                let (plan, _) = plans
                    .get(&slot.plan_sha256)
                    .ok_or(Error::CanonicalIntegrity)?;
                slot.validate(plan)?;
                let next = counts.entry(slot.plan_sha256.clone()).or_default();
                if plan.labels.get(*next) != Some(&slot.open_ms) {
                    return Err(Error::CanonicalIntegrity);
                }
                *next += 1;
                let (h, p) = Self::fields(row)?;
                m10_tail = Some((row.id.clone(), h, p));
            }
            cursor = format!("({}", page.last().ok_or(Error::CanonicalIntegrity)?.id);
        }
        if let Some((p, _)) = plans.values().max_by_key(|(p, _)| p.day_start_ms) {
            self.next_index(p).await?;
        } else if m10_tail.is_some() {
            return Err(Error::CanonicalIntegrity);
        } else {
            let mut c = self.source.connection();
            let marker: Option<String> = tokio::time::timeout(
                Duration::from_secs(3),
                redis::cmd("GET").arg(&self.frontier).query_async(&mut c),
            )
            .await
            .map_err(|_| Error::RedisUnavailable)?
            .map_err(|_| Error::CanonicalIntegrity)?;
            if marker.is_some() {
                return Err(Error::CanonicalIntegrity);
            }
        }
        Ok(Audit {
            m10_rows,
            session_rows,
            m10_tail,
            session_tail,
            plans: plans.into_values().collect(),
        })
    }
}
