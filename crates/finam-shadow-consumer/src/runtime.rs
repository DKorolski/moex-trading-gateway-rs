//! Independent reference lifecycle. Availability is WAIT, never a source HOLD.
use crate::{
    adapter::VerifiedDay,
    config::Config,
    journal::Journal,
    reader::{ReadError, Reader},
};
use anyhow::{ensure, Result};
use chrono::{Duration, NaiveDate};
use finam_shadow_models::reference::ModelPolicyWait;
use serde_json::{json, Value};
use std::{io::Write, time::Instant};

#[derive(Debug, thiserror::Error)]
#[error("WAIT_CONTEXT")]
pub struct ContextWait;
pub async fn tick(
    c: &Config,
    reader: &mut Reader,
    journal: &mut Journal,
    today: NaiveDate,
) -> Result<Value> {
    journal.check_calendar(&c.expected_sessions)?;
    let connection = reader.connection_generation().await?;
    if journal.authority_check_due(connection) {
        verify_authorities(c, reader, journal, connection).await?;
    }
    let latest = journal.latest_day()?;
    let day = match latest {
        Some((day, false)) => Some(day),
        Some((last, true)) => c
            .expected_sessions
            .iter()
            .copied()
            .find(|d| *d > last && *d <= today),
        None => (c.first_model_day <= today).then_some(c.first_model_day),
    };
    let Some(day) = day else {
        return Ok(json!({"readiness":"WAIT_SESSION","reference_only":true}));
    };
    let existing = journal.contains_day(day)?;
    let raw = match reader.day(day).await {
        Err(ReadError::WaitingPlan) if existing => {
            return Err(ReadError::Corrupt("known_plan_missing").into())
        }
        other => other?,
    };
    // WAIT_SESSION may have validated this connection before the next Plan
    // existed. That is not authority for an actual new-session transition.
    // Ordinary same-day polls keep their bounded connection cache.
    if !existing {
        verify_authorities(c, reader, journal, connection).await?;
    }
    let mut contexts = vec![];
    if !existing && c.identity.profile.decisions(day) {
        let required: Vec<_> = c
            .expected_sessions
            .iter()
            .copied()
            .filter(|d| *d < day && c.identity.profile.context(*d))
            .rev()
            .take(2)
            .collect();
        if required.len() != 2 {
            return Err(ContextWait.into());
        }
        for d in required {
            let raw = match reader.day(d).await {
                Err(ReadError::WaitingPlan) => return Err(ContextWait.into()),
                r => r?,
            };
            let verified = VerifiedDay::validate(&c.identity.binding, raw)?;
            journal.check_context_authorities(std::slice::from_ref(&verified))?;
            if !verified.is_sealed() {
                return Err(ContextWait.into());
            }
            contexts.push(verified);
        }
    }
    let verified = VerifiedDay::validate(&c.identity.binding, raw.clone())?;
    let last_close_ms = if verified.is_empty() {
        None
    } else {
        Some(verified.open_ms(verified.len() - 1)? + 600000)
    };
    let commit = journal.consume_export(raw, &c.expected_sessions, &contexts)?;
    let state = journal.session_state(day)?;
    Ok(
        json!({"readiness":"REFERENCE_CAUGHT_UP_TO_RETAINED","day":day,"source_last_close_ms":last_close_ms,"polled_at_ms":chrono::Utc::now().timestamp_millis(),"committed":commit.committed,"cursor_already_committed":commit.already_committed,"sealed":commit.sealed,
        "model_slots":state["regular_slots_accounted"],"virtual_trades":state["model"]["trades"].as_array().map(|a|a.len()),"generation":commit.generation,"live_credit":false,"orders":false}),
    )
}
async fn verify_authorities(
    c: &Config,
    reader: &mut Reader,
    journal: &mut Journal,
    connection: u64,
) -> Result<()> {
    let checked = async {
        let mut observed = vec![];
        for known in journal.required_authorities()? {
            let raw = match reader.day(known.day).await {
                Err(ReadError::WaitingPlan) => {
                    return Err(ReadError::Corrupt("accepted_context_plan_missing").into())
                }
                r => r?,
            };
            observed.push(VerifiedDay::validate(&c.identity.binding, raw)?);
        }
        journal.accept_authorities(&observed, connection)
    }
    .await;
    if let Err(error) = &checked {
        if !matches!(
            error.downcast_ref::<ReadError>(),
            Some(ReadError::Unavailable | ReadError::Changed)
        ) {
            journal.block()?;
        }
    }
    checked
}
pub async fn run(c: Config, mut stop: tokio::sync::watch::Receiver<bool>) -> Result<()> {
    c.validate()?;
    let mut reader = Reader::new(c.redis_url()?, c.identity.binding.clone())?;
    let mut journal = Journal::open(&c.state_file, c.identity.clone())?;
    let generation = journal.start()?;
    emit(
        json!({"event":"CONSUMER_START","generation":generation,"mode":"reference_only","receipt_required":false,"orders":false}),
    )?;
    let mut last = Value::Null;
    let mut logged = Instant::now();
    loop {
        if *stop.borrow() {
            break;
        }
        ensure!(
            std::fs::metadata(&c.state_file)?.len() < c.max_db_bytes,
            "consumer storage capacity; no auto trim"
        );
        let today = (chrono::Utc::now().naive_utc() + Duration::hours(3)).date();
        let result = tokio::select! {biased;_ = stop.changed()=>break,result=tick(&c,&mut reader,&mut journal,today)=>result};
        let status = match result {
            Ok(v) => v,
            Err(e) if matches!(e.downcast_ref::<ReadError>(), Some(ReadError::Unavailable)) => {
                json!({"readiness":"WAIT_REDIS","process_health":"RUNNING"})
            }
            Err(e) if matches!(e.downcast_ref::<ReadError>(), Some(ReadError::Changed)) => {
                json!({"readiness":"WAIT_SNAPSHOT","process_health":"RUNNING"})
            }
            Err(e) if matches!(e.downcast_ref::<ReadError>(), Some(ReadError::WaitingPlan)) => {
                json!({"readiness":"WAIT_PLAN","process_health":"RUNNING"})
            }
            Err(e) if e.downcast_ref::<ContextWait>().is_some() => {
                json!({"readiness":"WAIT_CONTEXT","process_health":"RUNNING"})
            }
            Err(e) if e.downcast_ref::<ModelPolicyWait>().is_some() => {
                json!({"readiness":"WAIT_MODEL_POLICY","process_health":"RUNNING","virtual_fill":false})
            }
            Err(error) => {
                let reason = error
                    .downcast_ref::<ReadError>()
                    .map(ToString::to_string)
                    .unwrap_or_else(|| "MODEL_OR_CHECKPOINT_BINDING".into());
                journal.block()?;
                emit(
                    json!({"event":"CONSUMER_BLOCKED","reason":reason,"source_mutated":false,"retry":false}),
                )?;
                anyhow::bail!("reference binding blocked; inspect durable state");
            }
        };
        let key = status_key(&status);
        if key != last || logged.elapsed().as_secs() >= 60 {
            emit(
                json!({"event":"CONSUMER_STATE","status":status,"successful_redis_connections":reader.successful_connections,"reference_only":true,"live_credit":false}),
            )?;
            last = key;
            logged = Instant::now();
        }
        tokio::select! {biased;_=stop.changed()=>break,_=tokio::time::sleep(std::time::Duration::from_millis(c.poll_ms))=>{}}
    }
    emit(
        json!({"event":"CONSUMER_STOPPED","generation":generation,"source_mutated":false,"orders":false}),
    )?;
    Ok(())
}
pub(crate) fn status_key(status: &Value) -> Value {
    let mut key = status.clone();
    if let Some(map) = key.as_object_mut() {
        map.remove("polled_at_ms");
    }
    key
}
fn emit(v: Value) -> Result<()> {
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, &v)?;
    writeln!(&mut out)?;
    out.flush()?;
    Ok(())
}
