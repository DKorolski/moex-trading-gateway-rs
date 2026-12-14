//! Independent source projection. No model callback or trading-day assumptions.
pub(crate) mod calendar;
mod slot;
pub(crate) mod store;
#[cfg(test)]
pub(crate) mod tests;

use crate::{
    config::Config,
    journal::{Details, Event, Journal},
    publication::{Published, Publisher},
    service::Upstream,
    Error, Result,
};
use broker_finam::ShadowInstrument;
pub(crate) use calendar::Plan;
pub(crate) use slot::{Coverage, Proof, Slot};
use std::{sync::Arc, time::Duration};
use store::{Eod, Session, Store};
use tokio::sync::watch;

/// Exact lower bound for ONE unresolved slot, independent of retry/store caches.
/// This is task-local evidence (at most ten tokens), not a new persisted format.
#[derive(Default)]
pub(crate) struct PendingInventory {
    slot: Option<(String, i64)>,
    tokens: Vec<(String, String, String)>,
}
impl PendingInventory {
    fn observe(
        &mut self,
        plan: &Plan,
        label: i64,
        inventory: &crate::publication::Inventory,
    ) -> Result<()> {
        let key = (plan.fingerprint()?, label);
        if inventory.start != label
            || inventory.end != label + 600000
            || inventory.tokens.len() > 10
            || self.slot.as_ref().is_some_and(|old| old != &key)
            || !inventory.tokens.starts_with(&self.tokens)
        {
            return Err(Error::CanonicalIntegrity);
        }
        self.slot = Some(key);
        self.tokens.clone_from(&inventory.tokens);
        Ok(())
    }

    /// Called only AFTER Store::next_index validates the retained frontier.
    /// Covers a committed append whose reply/readback was lost on a prior try.
    fn advance(&mut self, plan: &Plan, next: usize) -> Result<()> {
        if let Some((fingerprint, label)) = &self.slot {
            if fingerprint != &plan.fingerprint()? {
                return Err(Error::CanonicalIntegrity);
            }
            let prior = plan
                .labels
                .iter()
                .position(|v| v == label)
                .ok_or(Error::CanonicalIntegrity)?;
            if next < prior {
                return Err(Error::CanonicalIntegrity);
            }
            if next > prior {
                *self = Self::default();
            }
        }
        Ok(())
    }
}

pub(crate) async fn run(
    c: Arc<Config>,
    upstream: Arc<Upstream>,
    i: ShadowInstrument,
    j: Arc<Journal>,
    coverage: watch::Receiver<Option<Coverage>>,
    stop: watch::Receiver<bool>,
) -> Result<()> {
    run_recovering(
        c,
        upstream,
        i,
        j,
        coverage,
        stop,
        crate::recovery::Recovery::default(),
    )
    .await
}
pub(crate) async fn run_recovering(
    c: Arc<Config>,
    upstream: Arc<Upstream>,
    i: ShadowInstrument,
    j: Arc<Journal>,
    coverage: watch::Receiver<Option<Coverage>>,
    mut stop: watch::Receiver<bool>,
    recovery: crate::recovery::Recovery,
) -> Result<()> {
    if c.continuous.is_some() != j.runtime().is_some() {
        return Err(Error::Config);
    }
    let mut calendar = None;
    let mut store_cache = None;
    let mut waiting = crate::availability::Wait::default();
    let mut pending = PendingInventory::default();
    loop {
        let step = async {
            if store_cache.is_none() {
                let source = Publisher::connect(&c.redis_url, &c.prefix(), i)
                    .await?
                    .with_runtime(j.runtime().cloned());
                store_cache = Some(Store::new(source, &c.prefix(), i));
            }
            let store = store_cache.as_mut().ok_or(Error::RedisUnavailable)?;
            if upstream.auth_recovery_enabled() {
                let grant = upstream.grant().await?;
                store
                    .source
                    .set_auth_permit(upstream.publication_permit(grant.generation)?);
            }
            calendar = Some(upstream.calendar(i, &j, 600).await?);
            let cal = calendar.as_ref().ok_or(Error::Calendar)?;
            let now = upstream.now();
            store.source.check_auth_permit()?;
            cal.fresh(now)?;
            if let Some(r) = j.runtime() {
                r.schedule(i, cal.phase(now))?;
            }
            let last = store.session().await?;
            let plan = match last {
                Some(Session::Plan(p)) => {
                    p.check_current(cal, now)?;
                    p
                }
                previous => {
                    let after = match previous {
                        Some(Session::Eod(e)) => {
                            if let Err(error) = e.plan.check_current(cal, now) {
                                j.emit(
                                    Event::EodInventoryConflict,
                                    0,
                                    Details {
                                        timeframe_seconds: Some(600),
                                        session_start_ms: Some(e.plan.day_start_ms),
                                        reason: Some(error),
                                        ..Default::default()
                                    },
                                )?;
                                return Err(error);
                            }
                            Some(e.plan.day_start_ms)
                        }
                        _ => None,
                    };
                    let today = calendar::day_start(now)?;
                    let candidate = if let Some(day) = after {
                        cal.days.keys().copied().find(|d| *d > day && *d <= today)
                    } else {
                        cal.days.contains_key(&today).then_some(today)
                    };
                    let Some(day) = candidate else { return Ok(()) };
                    let p = cal.plan(day)?.ok_or(Error::Calendar)?;
                    for label in &p.labels {
                        if !j.permits(600, *label, *label + 600000)? {
                            return Err(Error::CalendarVeto);
                        }
                    }
                    recovery.usable()?;
                    store.append_session(&Session::Plan(p.clone())).await?;
                    j.emit(
                        Event::SessionStarted,
                        0,
                        Details {
                            timeframe_seconds: Some(600),
                            session_start_ms: Some(day),
                            rows: Some(p.labels.len()),
                            ..Default::default()
                        },
                    )?;
                    p
                }
            };
            let next = store.next_index(&plan).await?;
            if let Some(r) = j.runtime() {
                r.frontier(i, &plan, next)?;
            }
            pending.advance(&plan, next)?;
            if next == plan.labels.len() {
                if now < plan.close_ms() + 1000 {
                    return Ok(());
                }
                let slots = store.day_slots(&plan).await?;
                recovery.usable()?;
                let eod = Eod::build(plan, slots, chrono::Utc::now().timestamp_millis())?;
                store.append_session(&Session::Eod(eod.clone())).await?;
                // Reread/cross-validate before reporting accounted, never on timer alone.
                let Some(Session::Eod(retained)) = store.session().await? else {
                    return Err(Error::CanonicalIntegrity);
                };
                retained.validate()?;
                if retained.slots_sha256 != eod.slots_sha256 {
                    return Err(Error::CanonicalIntegrity);
                }
                j.emit(
                    Event::EodAccounted,
                    0,
                    Details {
                        timeframe_seconds: Some(600),
                        session_start_ms: Some(retained.plan.day_start_ms),
                        rows: Some(retained.slot_count),
                        empty_slots: Some(retained.empty_labels.len()),
                        last_open_ms: retained.plan.labels.last().copied(),
                        confirmed_at_ms: Some(chrono::Utc::now().timestamp_millis()),
                        full_day_attested: Some(false),
                        ..Default::default()
                    },
                )?;
                return Ok(());
            }
            let label = plan.labels[next];
            if now < label + 601000 {
                return Ok(());
            }
            if !j.permits(600, label, label + 600000)? {
                return Err(Error::CalendarVeto);
            }
            let (candidate, current, revised) = prepare_candidate_recovering(
                &upstream,
                store,
                &plan,
                label,
                &coverage,
                &j,
                &mut pending,
                &recovery,
            )
            .await?;
            if revised > 0 {
                j.emit(
                    Event::RevisionObserved,
                    0,
                    Details {
                        timeframe_seconds: Some(600),
                        last_open_ms: Some(label),
                        rows: Some(revised),
                        ..Default::default()
                    },
                )?;
            }
            if !upstream.authorization_alive(upstream.now()) {
                return Err(Error::AuthUnavailable);
            }
            recovery.check()?;
            let outcome = store.commit_slot(&candidate, &plan, current).await?;
            recovery.check()?;
            // commit_slot returned only after exact retained prefix/readback checks.
            pending = PendingInventory::default();
            if outcome != Published::ExactDuplicate {
                j.emit(
                    if candidate.bar.is_some() {
                        Event::M10Published
                    } else {
                        Event::M10EmptyConfirmed
                    },
                    0,
                    Details {
                        timeframe_seconds: Some(600),
                        last_open_ms: Some(label),
                        rows: Some(candidate.m1.len()),
                        finalized_at_ms: Some(candidate.checked_at_ms),
                        confirmed_at_ms: Some(chrono::Utc::now().timestamp_millis()),
                        ..Default::default()
                    },
                )?;
            }
            Ok::<(), Error>(())
        };
        let result = tokio::select! {biased;_=crate::service::wait_stop(&mut stop)=>return Ok(()),r=recovery.limit(step)=>r};
        let delay = match result {
            Ok(()) => {
                recovery.progressed();
                waiting.emit(
                    &j,
                    600,
                    0,
                    None,
                    upstream.authority(i),
                    &recovery,
                    upstream.auth_generation(),
                )?;
                Duration::from_secs(1)
            }
            Err(e) if crate::availability::waiting(e) => {
                recovery.wait_availability()?;
                waiting.emit(
                    &j,
                    600,
                    0,
                    Some(e),
                    upstream.authority(i),
                    &recovery,
                    upstream.auth_generation(),
                )?;
                Duration::from_secs(5)
            }
            Err(e) if e.retryable() => {
                if e == Error::RedisUnavailable {
                    store_cache = None;
                }
                recovery.failed()?;
                waiting.emit(
                    &j,
                    600,
                    0,
                    Some(e),
                    upstream.authority(i),
                    &recovery,
                    upstream.auth_generation(),
                )?;
                // Physical M1 pump is a separate task and is not blocked here.
                j.emit(
                    Event::M10Recovering,
                    0,
                    Details {
                        timeframe_seconds: Some(600),
                        reason: Some(e),
                        delay_ms: Some(recovery.cap(Duration::from_secs(5)).as_millis() as u64),
                        ..Default::default()
                    },
                )?;
                recovery.cap(Duration::from_secs(5))
            }
            Err(e) => return Err(e),
        };
        tokio::select! {biased;_=crate::service::wait_stop(&mut stop)=>return Ok(()),_=tokio::time::sleep(delay)=>{}}
    }
}

/// One finite preparation attempt. A divergent attempt is discarded completely;
/// the caller's existing 600s Recovery rebuilds it, with STOP racing the attempt.
/// No retained decode/Plan/hash/Slot validation errors are made retryable here.
#[cfg(test)]
pub(crate) async fn prepare_candidate(
    upstream: &Upstream,
    store: &Store,
    plan: &Plan,
    label: i64,
    coverage: &watch::Receiver<Option<Coverage>>,
    journal: &Journal,
    pending: &mut PendingInventory,
) -> Result<(Slot, crate::publication::Inventory, usize)> {
    prepare_candidate_recovering(
        upstream,
        store,
        plan,
        label,
        coverage,
        journal,
        pending,
        &crate::recovery::Recovery::default(),
    )
    .await
}
async fn prepare_candidate_recovering(
    upstream: &Upstream,
    store: &Store,
    plan: &Plan,
    label: i64,
    coverage: &watch::Receiver<Option<Coverage>>,
    journal: &Journal,
    pending: &mut PendingInventory,
    recovery: &crate::recovery::Recovery,
) -> Result<(Slot, crate::publication::Inventory, usize)> {
    let initial = store.source.inventory(label, label + 600000).await?;
    pending.observe(plan, label, &initial)?;
    let proof = coverage
        .borrow()
        .clone()
        .filter(|p| upstream.check_auth_generation(p.auth_generation).is_ok());
    let terminal = Some(&label) == plan.labels.last();
    let candidate = if !terminal
        && proof
            .as_ref()
            .is_some_and(|p| p.supports(label, &initial.rows, upstream.now()))
    {
        recovery.usable()?;
        Slot::build(
            plan,
            label,
            initial.rows.clone(),
            Proof::Ws(Coverage {
                auth_generation: 0,
                ..proof.ok_or(Error::Range)?
            }),
            upstream.now(),
        )?
    } else {
        let start = chrono::DateTime::from_timestamp_millis(label).ok_or(Error::Range)?;
        let end = chrono::DateTime::from_timestamp_millis(label + 600000).ok_or(Error::Range)?;
        let request = broker_finam::sparse_m10::ClosedM1RequestPlan::new(start, end, vec![end])
            .map_err(|_| Error::Range)?;
        let grant = upstream.grant().await?;
        let raw = upstream
            .history_observed(plan.instrument, &grant.token, &request, journal)
            .await?;
        upstream.check_auth_generation(grant.generation)?;
        recovery.usable()?;
        let metadata = crate::service::upstream_diagnostics::history_metadata(&raw);
        Slot::rest(plan, label, raw, upstream.now()).map_err(|e| {
            crate::service::upstream_diagnostics::admission(
                journal,
                crate::service::upstream_diagnostics::Operation::M10History,
                600,
                grant.generation,
                Some((label, label + 600000)),
                metadata,
                e,
            )
            .err()
            .unwrap_or(e)
        })?
    };
    let current = store.source.inventory(label, label + 600000).await?;
    recovery.check()?;
    pending.observe(plan, label, &current)?;
    let divergence = if initial.tokens != current.tokens {
        Some(crate::journal::CandidateStage::InventoryReread)
    } else if matches!(&candidate.proof, Proof::Ws(old) if !coverage.borrow().as_ref().is_some_and(|now|
        now.generation == old.generation && upstream.check_auth_generation(now.auth_generation).is_ok()
            && now.supports(label, &current.rows, upstream.now())))
    {
        Some(crate::journal::CandidateStage::CoverageReread)
    } else {
        None
    };
    let revised = if divergence.is_none() {
        match candidate.compare_candidate_known(&current.rows) {
            Ok(n) => Some(n),
            Err(Error::CandidateInputsChanged) => None,
            Err(e) => return Err(e),
        }
    } else {
        None
    };
    if let Some(revised) = revised {
        return Ok((candidate, current, revised));
    }
    journal.emit_bounded(
        crate::journal::Event::CandidateDiverged,
        0,
        crate::journal::Details {
            timeframe_seconds: Some(600),
            last_open_ms: Some(label),
            rows: Some(current.rows.len()),
            candidate_stage: Some(
                divergence.unwrap_or(crate::journal::CandidateStage::RestMissingKnown),
            ),
            ..Default::default()
        },
    )?;
    Err(Error::CandidateInputsChanged)
}
