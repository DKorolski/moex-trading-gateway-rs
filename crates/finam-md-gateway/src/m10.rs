//! Independent source projection. No model callback or trading-day assumptions.
pub(crate) mod calendar;
mod slot;
pub(crate) mod store;
#[cfg(test)]
mod tests;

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
use tokio::{sync::watch, time::Instant};

pub(crate) async fn run(
    c: Arc<Config>,
    upstream: Arc<Upstream>,
    i: ShadowInstrument,
    j: Arc<Journal>,
    coverage: watch::Receiver<Option<Coverage>>,
    mut stop: watch::Receiver<bool>,
) -> Result<()> {
    let recovery = crate::recovery::Recovery::default();
    let mut calendar = None;
    let mut store_cache = None;
    let mut refresh = Instant::now();
    loop {
        let step = async {
            if store_cache.is_none() {
                let source = Publisher::connect(&c.redis_url, &c.prefix(), i).await?;
                store_cache = Some(Store::new(source, &c.prefix(), i));
            }
            let store = store_cache.as_ref().ok_or(Error::RedisUnavailable)?;
            if calendar.is_none() || Instant::now() >= refresh {
                let grant = upstream.grant().await?;
                let snapshot = upstream.schedule(i, &grant.token).await?;
                let admitted =
                    calendar::Calendar::admit(snapshot, i, chrono::Utc::now().timestamp_millis())?;
                j.emit(
                    Event::CalendarReady,
                    0,
                    Details {
                        timeframe_seconds: Some(600),
                        rows: Some(admitted.days.len()),
                        ..Default::default()
                    },
                )?;
                calendar = Some(admitted);
                refresh = Instant::now() + Duration::from_secs(900);
            }
            let cal = calendar.as_ref().ok_or(Error::Calendar)?;
            let now = chrono::Utc::now().timestamp_millis();
            cal.fresh(now)?;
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
            if next == plan.labels.len() {
                if now < plan.close_ms() + 1000 {
                    return Ok(());
                }
                let slots = store.day_slots(&plan).await?;
                let eod = Eod::build(plan, slots, now)?;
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
            let terminal = next + 1 == plan.labels.len();
            let proof = coverage.borrow().clone();
            let rows = store.source.range(label, label + 600000).await?;
            let candidate = if !terminal
                && proof.as_ref().is_some_and(|p| p.covers(label))
                && !rows.is_empty()
                && rows
                    .iter()
                    .all(|r| r.source == crate::publication::Origin::WsObserved)
            {
                Slot::build(
                    &plan,
                    label,
                    rows.clone(),
                    Proof::Ws(proof.ok_or(Error::Range)?),
                    chrono::Utc::now().timestamp_millis(),
                )?
            } else {
                let start = chrono::DateTime::from_timestamp_millis(label).ok_or(Error::Range)?;
                let end =
                    chrono::DateTime::from_timestamp_millis(label + 600000).ok_or(Error::Range)?;
                let request =
                    broker_finam::sparse_m10::ClosedM1RequestPlan::new(start, end, vec![end])
                        .map_err(|_| Error::Range)?;
                let grant = upstream.grant().await?;
                let raw = upstream.history(i, &grant.token, &request).await?;
                Slot::rest(&plan, label, raw, chrono::Utc::now().timestamp_millis())?
            };
            let current = store.source.inventory(label, label + 600000).await?;
            let revised = candidate.compare_known(&current.rows)?;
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
            if !upstream.authorization_alive(chrono::Utc::now().timestamp_millis()) {
                return Err(Error::AuthUnavailable);
            }
            let outcome = store.commit_slot(&candidate, &plan, current).await?;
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
                Duration::from_secs(1)
            }
            Err(e) if e.retryable() => {
                if e == Error::RedisUnavailable {
                    store_cache = None;
                }
                recovery.failed()?;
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
