//! Explicit continuous lifecycle. No automatic restart, consumer or deployment.
mod data;
mod disk;
pub(crate) mod fence;
mod maintenance;
mod operations;
mod start_readiness;
mod startup;
pub use operations::{export_day, rewrite};
pub use start_readiness::{check_start_readiness, StartBranch, StartReadiness};
#[cfg(test)]
pub(crate) mod focused;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod tests_storage;
pub mod veto;

use crate::{
    config::Config,
    digest,
    journal::{Details, Event},
    Error, Result,
};
use broker_finam::ShadowInstrument;
pub use data::initialize;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tokio::sync::watch;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hold {
    reason: Error,
    instance: String,
    at_ms: i64,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Attempt {
    schema: String,
    instance: String,
    phase: String,
    orderly: bool,
    points: BTreeMap<String, data::Point>,
    holds_hash: String,
    reason: Option<Error>,
    #[serde(default)]
    epoch: Option<String>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    #[serde(default)]
    availability: Option<crate::availability::Observation>,
    phase: String,
    generation: u64,
    auth_generation: Option<u64>,
    auth_expires_at_ms: Option<i64>,
    last_ws_open_ms: Option<i64>,
    last_ws_received_at_ms: Option<i64>,
    #[serde(default)]
    last_ws_generation: Option<u64>,
    last_confirmed_at_ms: Option<i64>,
    last_open_ms: Option<i64>,
    plan_day_ms: Option<i64>,
    plan_sha256: Option<String>,
    accounted_slots: Option<usize>,
    next_due_at_ms: Option<i64>,
    event_counts: BTreeMap<String, u64>,
    last_reason: Option<Error>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Status {
    schema: String,
    dataset: String,
    instance: String,
    pid: u32,
    os_start: Option<String>,
    at_ms: i64,
    started_at_ms: i64,
    process: String,
    lines: BTreeMap<String, Line>,
    schedule: BTreeMap<String, (String, i64)>,
    redis: BTreeMap<String, String>,
    free_disk_bytes: Option<u64>,
    holds: BTreeMap<String, Hold>,
    reason: Option<Error>,
    exchange_disconnect: bool,
    model_readiness: bool,
    orders: bool,
}
pub(crate) struct Runtime {
    disk: disk::Disk,
    config: Config,
    descriptor: data::Descriptor,
    instance: String,
    status: Mutex<Status>,
    holds: Mutex<BTreeMap<String, Hold>>,
    points: BTreeMap<String, data::Point>,
    floors: BTreeMap<String, data::Floors>,
    policy_lock: Mutex<()>,
    failed: AtomicBool,
    unsafe_exit: AtomicBool,
    broken_identity: AtomicBool,
    write_state: tokio::sync::Mutex<fence::State>,
    #[cfg(test)]
    pub(crate) before_write: fence::TestBarrier,
    #[cfg(test)]
    pub(crate) after_write_script_load: fence::TestBarrier,
    #[cfg(test)]
    pub(crate) after_write: fence::TestBarrier,
    #[cfg(test)]
    pub(crate) after_read_barrier: fence::TestBarrier,
    #[cfg(test)]
    pub(crate) before_resource_read: fence::TestBarrier,
}
fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
fn key(i: ShadowInstrument, tf: u32) -> String {
    format!("{}:{tf}", i.symbol().to_ascii_lowercase())
}
fn hash<T: Serialize>(v: &T) -> Result<String> {
    Ok(digest(
        &serde_json::to_vec(v).map_err(|_| Error::LifecycleHold)?,
    ))
}
pub(crate) fn security(e: Error) -> bool {
    matches!(
        e,
        Error::AuthBinding
            | Error::AuthLifetime
            | Error::AuthRecoveryExhausted
            | Error::Clock
            | Error::LifecycleHold
    )
}
fn os_start(pid: u32) -> Option<String> {
    let raw = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, fields) = raw.rsplit_once(')')?;
    let tick = fields.split_whitespace().nth(19)?;
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    Some(format!("{}:{tick}", boot.trim()))
}
pub(crate) fn instance_token(c: &Config) -> Result<String> {
    Ok(digest(
        format!(
            "{}:{}:{}",
            c.dataset_binding()?,
            std::process::id(),
            chrono::Utc::now()
                .timestamp_nanos_opt()
                .ok_or(Error::Clock)?
        )
        .as_bytes(),
    ))
}
impl Runtime {
    pub(crate) async fn open(c: &Config, instance: String) -> Result<Arc<Self>> {
        let mut trace = startup::Trace::new(&instance);
        let result = Self::open_traced(c, instance, &mut trace).await;
        trace.finish(result.as_ref().err().copied());
        result
    }
    async fn open_traced(
        c: &Config,
        instance: String,
        trace: &mut startup::Trace,
    ) -> Result<Arc<Self>> {
        trace.stage(startup::Stage::Configuration);
        c.validate()?;
        trace.stage(startup::Stage::WriterLock);
        let disk = disk::Disk::lock(c, false)?;
        trace.stage(startup::Stage::LocalGuards);
        if maintenance::blocked(&disk)? || operations::blocked(&disk)? || operator_pending(&disk)? {
            return Err(Error::LifecycleHold);
        }
        trace.stage(startup::Stage::CalendarPolicy);
        let policy = veto::Policy::load(c, now())?;
        accept_policy(&disk, &policy)?;
        if policy.disconnect(now()) {
            return Err(Error::CalendarVeto);
        }
        trace.stage(startup::Stage::DescriptorAndHolds);
        let descriptor = data::read_descriptor(c, &disk)?;
        let holds: BTreeMap<String, Hold> = if disk.exists("holds.json")? {
            disk.read("holds.json")?
        } else {
            BTreeMap::new()
        };
        if holds.len() > 7
            || holds.keys().any(|k| {
                k != "global"
                    && !c
                        .instruments
                        .iter()
                        .any(|i| [key(*i, 60), key(*i, 600)].contains(k))
            })
        {
            return Err(Error::LifecycleHold);
        }
        let mut prior = BTreeMap::new();
        let mut prior_epoch = Some(format!("{}:init", descriptor.nonce));
        if disk.exists("attempt.json")? {
            trace.stage(startup::Stage::PriorTerminal);
            let a: Attempt = disk.read("attempt.json")?;
            if a.schema != "finam.md.continuous-attempt.v1"
                || a.phase != "terminal"
                || !a.orderly
                || a.holds_hash != hash(&holds)?
            {
                return Err(Error::LifecycleHold);
            }
            // One bounded durable predecessor. Never replace the only prior
            // terminal evidence with OPENING before this fsync/readback succeeds.
            startup::preserve(&disk, &a)?;
            prior = a.points;
            prior_epoch = a.epoch;
        }
        let had_attempt = disk.exists("attempt.json")?;
        // Durable OPENING precedes the first Redis/network await. A killed
        // startup is not silently reclassified as the last clean invocation.
        trace.stage(startup::Stage::DurableOpening);
        disk.write(
            "attempt.json",
            &Attempt {
                schema: "finam.md.continuous-attempt.v1".into(),
                instance: instance.clone(),
                phase: "opening".into(),
                orderly: false,
                points: prior.clone(),
                holds_hash: hash(&holds)?,
                reason: None,
                epoch: prior_epoch.clone(),
            },
            true,
        )?;
        trace.stage(startup::Stage::RedisDescriptor);
        data::check_descriptor(c, &disk).await?;
        trace.stage(startup::Stage::RedisIdentity);
        let mut conn = data::connection(c).await?;
        let started = data::get(&mut conn, &format!("{}:started", c.prefix())).await?;
        if started.as_ref().is_some_and(|v| v != &descriptor.nonce)
            || (!had_attempt && started.is_some())
            || (had_attempt && started.as_deref() != Some(descriptor.nonce.as_str()))
        {
            return Err(Error::LifecycleHold);
        }
        let raw_floor = data::get(&mut conn, &format!("{}:retention", c.prefix())).await?;
        if disk.exists("retention.json")? {
            if raw_floor.as_ref() != Some(&disk.read::<String>("retention.json")?) {
                return Err(Error::LifecycleHold);
            }
        } else if raw_floor.is_some() {
            return Err(Error::LifecycleHold);
        }
        trace.stage(startup::Stage::RetainedAuthority);
        data::validate_prior(c, &prior).await?;
        trace.stage(startup::Stage::WriteEpoch);
        let epoch = data::get(&mut conn, &format!("{}:write-epoch", c.prefix())).await?;
        if epoch.is_none() || epoch != prior_epoch {
            return Err(Error::LifecycleHold);
        }
        let archive = data::get(&mut conn, &format!("{}:retention-archive", c.prefix())).await?;
        let expected_archive = if disk.exists("maintenance.json")? {
            let m: serde_json::Value = disk.read("maintenance.json")?;
            Some(
                m["archive_hash"]
                    .as_str()
                    .ok_or(Error::LifecycleHold)?
                    .to_owned(),
            )
        } else {
            None
        };
        if archive != expected_archive {
            return Err(Error::LifecycleHold);
        }
        let mut frontiers = BTreeMap::new();
        for i in &c.instruments {
            let key = format!(
                "{}:{}:m10-frontier",
                c.prefix(),
                i.symbol().to_ascii_lowercase()
            );
            frontiers.insert(key.clone(), data::get(&mut conn, &key).await?);
        }
        trace.stage(startup::Stage::CanonicalAudit);
        let checked = data::audit(c).await?;
        let floors = data::floors(c, &mut conn).await?;
        let mut lines = BTreeMap::new();
        for i in &c.instruments {
            for tf in [60, 600] {
                let k = key(*i, tf);
                lines.insert(
                    k.clone(),
                    Line {
                        phase: if holds.contains_key(&k) || holds.contains_key("global") {
                            "HOLD"
                        } else {
                            "STARTING"
                        }
                        .into(),
                        ..Default::default()
                    },
                );
            }
        }
        let status = Status {
            schema: "finam.md.continuous-status.v1".into(),
            dataset: c.run_id.clone(),
            instance: instance.clone(),
            pid: std::process::id(),
            os_start: os_start(std::process::id()),
            at_ms: now(),
            started_at_ms: now(),
            process: "STARTING".into(),
            lines,
            schedule: BTreeMap::new(),
            redis: checked.info,
            free_disk_bytes: None,
            holds: holds.clone(),
            reason: None,
            exchange_disconnect: false,
            model_readiness: false,
            orders: false,
        };
        let had_holds = !holds.is_empty();
        let write_state = fence::State::new(
            c,
            &descriptor,
            &checked.points,
            epoch.ok_or(Error::LifecycleHold)?,
            raw_floor,
            archive,
            frontiers,
        )?;
        let runtime = Arc::new(Self {
            disk,
            config: c.clone(),
            descriptor,
            instance,
            status: Mutex::new(status),
            holds: Mutex::new(holds),
            points: checked.points,
            floors,
            policy_lock: Mutex::new(()),
            failed: AtomicBool::new(had_holds),
            unsafe_exit: AtomicBool::new(false),
            broken_identity: AtomicBool::new(false),
            write_state: tokio::sync::Mutex::new(write_state),
            #[cfg(test)]
            before_write: fence::TestBarrier::default(),
            #[cfg(test)]
            after_write_script_load: fence::TestBarrier::default(),
            #[cfg(test)]
            after_write: fence::TestBarrier::default(),
            #[cfg(test)]
            after_read_barrier: fence::TestBarrier::default(),
            #[cfg(test)]
            before_resource_read: fence::TestBarrier::default(),
        });
        trace.stage(startup::Stage::DurableRunning);
        runtime.disk.write(
            "attempt.json",
            &Attempt {
                schema: "finam.md.continuous-attempt.v1".into(),
                instance: runtime.instance.clone(),
                phase: "running".into(),
                orderly: false,
                points: runtime.points.clone(),
                holds_hash: hash(&*runtime.holds.lock().map_err(|_| Error::LifecycleHold)?)?,
                reason: None,
                epoch: prior_epoch,
            },
            true,
        )?;
        // Filesystem RUNNING is durable before this marker or any upstream work.
        trace.stage(startup::Stage::StartedMarker);
        let _: Option<String> = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            redis::cmd("SET")
                .arg(format!("{}:started", c.prefix()))
                .arg(&runtime.descriptor.nonce)
                .arg("NX")
                .query_async(&mut conn),
        )
        .await
        .map_err(|_| Error::RedisUnavailable)?
        .map_err(|_| Error::RedisUnavailable)?;
        if data::get(&mut conn, &format!("{}:started", c.prefix()))
            .await?
            .as_deref()
            != Some(runtime.descriptor.nonce.as_str())
        {
            return Err(Error::LifecycleHold);
        }
        trace.stage(startup::Stage::FinalValidation);
        runtime.validate_live().await?;
        runtime.snapshot()?;
        Ok(runtime)
    }
    pub(crate) fn instance(&self) -> &str {
        &self.instance
    }
    pub(crate) fn has_holds(&self) -> bool {
        self.holds.lock().map_or(true, |h| !h.is_empty())
    }
    pub(crate) fn held(&self, i: ShadowInstrument, tf: u32) -> bool {
        self.holds.lock().map_or(true, |h| {
            h.contains_key("global") || h.contains_key(&key(i, tf))
        })
    }
    pub(crate) fn latch(&self, i: ShadowInstrument, tf: u32, reason: Error) -> Result<()> {
        self.latch_named(
            if security(reason) {
                "global".into()
            } else {
                key(i, tf)
            },
            reason,
        )
    }
    fn latch_named(&self, name: String, reason: Error) -> Result<()> {
        // Sticky if any terminal failure cannot be persisted, even transiently.
        self.failed.store(true, Ordering::SeqCst);
        let mut holds = match self.holds.lock() {
            Ok(h) => h,
            Err(_) => {
                self.mark_unclean();
                return Err(Error::LifecycleHold);
            }
        };
        let already_unsafe = self.unsafe_exit.swap(true, Ordering::SeqCst);
        let mut next = holds.clone();
        next.insert(
            name,
            Hold {
                reason,
                instance: self.instance.clone(),
                at_ms: now(),
            },
        );
        self.disk.write("holds.json", &next, true)?;
        *holds = next;
        if !already_unsafe {
            self.unsafe_exit.store(false, Ordering::SeqCst);
        }
        Ok(())
    }
    pub(crate) fn mark_unclean(&self) {
        self.unsafe_exit.store(true, Ordering::SeqCst);
    }
    pub(crate) fn record(
        &self,
        i: ShadowInstrument,
        event: Event,
        generation: u64,
        d: &Details,
    ) -> Result<()> {
        let mut s = self.status.lock().map_err(|_| Error::LifecycleHold)?;
        let line = s
            .lines
            .get_mut(&key(i, d.timeframe_seconds.unwrap_or(60)))
            .ok_or(Error::LifecycleHold)?;
        let name = serde_json::to_value(event)
            .map_err(|_| Error::LogWrite)?
            .as_str()
            .ok_or(Error::LogWrite)?
            .to_owned();
        let count = line.event_counts.entry(name).or_default();
        *count = count.saturating_add(1);
        // Auxiliary refresh/reject events are not physical socket transitions.
        if generation > 0
            && !matches!(
                event,
                Event::CalendarReady
                    | Event::UpstreamRejected
                    | Event::RestResyncRejected
                    | Event::CandidateDiverged
                    | Event::PublicationVeto
            )
        {
            line.generation = generation;
        }
        match event {
            Event::AvailabilityState => {
                if let Some(a) = &d.availability {
                    use crate::availability::State;
                    if a.state != State::Observing
                        || !matches!(line.phase.as_str(), "READY" | "ACCOUNTING")
                    {
                        line.phase = serde_json::to_value(a.state)
                            .map_err(|_| Error::LogWrite)?
                            .as_str()
                            .ok_or(Error::LogWrite)?
                            .to_owned();
                    }
                    line.availability = Some(a.clone());
                }
            }
            Event::Backoff if d.timeframe_seconds.unwrap_or(60) == 60 => {
                // TransportLost closes the old connection. During a scheduled
                // external wait expose the wait, not CONNECTING; transitions
                // themselves may be deduped across connection generations.
                if let Some(a) = &line.availability {
                    if a.reason == d.reason && a.reason.is_some_and(crate::availability::waiting) {
                        line.phase = serde_json::to_value(a.state)
                            .map_err(|_| Error::LogWrite)?
                            .as_str()
                            .ok_or(Error::LogWrite)?
                            .to_owned();
                    }
                }
            }
            Event::Start
            | Event::WsConnecting
            | Event::TransportLost
            | Event::ResyncStarted
            | Event::TransportObserving
            | Event::Ready
            | Event::Stopped
            | Event::SourceHold
            | Event::SecurityHold => {
                line.phase = match event {
                    Event::Ready => "READY",
                    Event::TransportObserving => "OBSERVING",
                    Event::SourceHold | Event::SecurityHold => "HOLD",
                    Event::Stopped => "STOPPED",
                    Event::ResyncStarted => "RESYNC",
                    _ => "CONNECTING",
                }
                .into();
            }
            Event::M10Published | Event::M10EmptyConfirmed | Event::EodAccounted => {
                line.phase = "ACCOUNTING".into()
            }
            _ => {}
        }
        if let Some(g) = d.auth_generation {
            line.auth_generation = Some(g)
        }
        if let Some(at) = d.expires_at_ms {
            line.auth_expires_at_ms = Some(at)
        }
        if let Some(e) = d.reason {
            line.last_reason = Some(e)
        }
        if matches!(
            event,
            Event::BarPublished | Event::M10Published | Event::M10EmptyConfirmed
        ) {
            line.last_confirmed_at_ms = d.confirmed_at_ms;
            line.last_open_ms = d.last_open_ms;
        }
        Ok(())
    }
    pub(crate) fn observed_ws(&self, i: ShadowInstrument, open: i64, received: i64) -> Result<()> {
        let mut s = self.status.lock().map_err(|_| Error::LifecycleHold)?;
        let line = s.lines.get_mut(&key(i, 60)).ok_or(Error::LifecycleHold)?;
        line.last_ws_open_ms = Some(open);
        line.last_ws_received_at_ms = Some(received);
        line.last_ws_generation = Some(line.generation);
        Ok(())
    }
    pub(crate) fn schedule(&self, i: ShadowInstrument, phase: &str) -> Result<()> {
        self.status
            .lock()
            .map_err(|_| Error::LifecycleHold)?
            .schedule
            .insert(i.symbol().to_ascii_lowercase(), (phase.into(), now()));
        Ok(())
    }
    pub(crate) fn frontier(
        &self,
        i: ShadowInstrument,
        p: &crate::m10::Plan,
        next: usize,
    ) -> Result<()> {
        let mut s = self.status.lock().map_err(|_| Error::LifecycleHold)?;
        let line = s.lines.get_mut(&key(i, 600)).ok_or(Error::LifecycleHold)?;
        line.plan_day_ms = Some(p.day_start_ms);
        line.plan_sha256 = Some(p.fingerprint()?);
        line.accounted_slots = Some(next);
        line.next_due_at_ms = p.labels.get(next).map(|label| label + 601000);
        Ok(())
    }
    fn policy(&self) -> Result<veto::Policy> {
        let _guard = self.policy_lock.lock().map_err(|_| Error::Calendar)?;
        let p = veto::Policy::load(&self.config, now())?;
        check_policy(&self.disk, &p)?;
        Ok(p)
    }
    fn accept_live_policy(&self) -> Result<veto::Policy> {
        let _guard = self.policy_lock.lock().map_err(|_| Error::Calendar)?;
        let p = veto::Policy::load(&self.config, now())?;
        accept_policy(&self.disk, &p)?;
        Ok(p)
    }
    pub(crate) fn permits(&self, i: ShadowInstrument, tf: u32, from: i64, to: i64) -> Result<bool> {
        let p = self.policy()?;
        if p.disconnect(now()) {
            return Ok(false);
        }
        let floor = self
            .floors
            .get(&i.symbol().to_ascii_lowercase())
            .cloned()
            .unwrap_or_default();
        Ok(from >= if tf == 60 { floor.m1 } else { floor.m10 } && p.permits(from, to))
    }
    pub(crate) fn snapshot(&self) -> Result<()> {
        let mut s = self.status.lock().map_err(|_| Error::LifecycleHold)?;
        s.at_ms = now();
        s.free_disk_bytes = Some(self.disk.free_bytes()?);
        s.holds = self.holds.lock().map_err(|_| Error::LifecycleHold)?.clone();
        if s.process != "STOPPED" && s.process != "FAILED" {
            s.process = if s.holds.is_empty() {
                "RUNNING"
            } else {
                "DEGRADED"
            }
            .into();
        }
        self.disk.write("status.json", &*s, true)
    }
    pub(crate) async fn monitor(
        self: Arc<Self>,
        stop: watch::Sender<bool>,
        mut rx: watch::Receiver<bool>,
    ) -> Result<()> {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
        let mut count = 0u64;
        let resource_recovery = crate::recovery::Recovery::default();
        let mut resource_failed = false;
        let mut next_resource_probe = tokio::time::Instant::now();
        loop {
            tokio::select! {biased;_=crate::service::wait_stop(&mut rx)=>return Ok(()),_=interval.tick()=>{}}
            let checked = async {
                if self.disk.free_bytes()?
                    < self
                        .config
                        .continuous
                        .as_ref()
                        .ok_or(Error::Config)?
                        .capacity
                        .min_free_disk_bytes
                {
                    return Err(Error::Capacity);
                }
                if resource_failed {
                    resource_recovery.failed()?;
                }
                if tokio::time::Instant::now() >= next_resource_probe {
                    next_resource_probe =
                        tokio::time::Instant::now() + std::time::Duration::from_secs(30);
                    let probe = async {
                        self.validate_live().await?;
                        #[cfg(test)]
                        if self
                            .before_resource_read
                            .active
                            .swap(false, Ordering::SeqCst)
                        {
                            self.before_resource_read.entered.notify_one();
                            self.before_resource_read.release.notified().await;
                        }
                        let mut conn = data::connection(&self.config).await?;
                        data::info(&self.config, &mut conn).await
                    };
                    match resource_recovery.limit(probe).await {
                        Ok(mut info) => {
                            resource_recovery.progressed();
                            resource_failed = false;
                            info.insert("monitor_status".into(), "HEALTHY".into());
                            self.status.lock().map_err(|_| Error::LifecycleHold)?.redis = info;
                        }
                        Err(Error::RedisUnavailable) => {
                            resource_recovery.failed()?;
                            resource_failed = true;
                            self.status.lock().map_err(|_| Error::LifecycleHold)?.redis =
                                BTreeMap::from([("monitor_status".into(), "UNAVAILABLE".into())]);
                        }
                        Err(e) => return Err(e),
                    }
                }
                count = count.saturating_add(1);
                if count % 5 == 0 {
                    self.snapshot()?
                }
                Ok(())
            };
            let checked = tokio::select! {biased;_=crate::service::wait_stop(&mut rx)=>return Ok(()),result=checked=>result};
            if let Err(e) = checked {
                self.failed.store(true, Ordering::SeqCst);
                self.status.lock().map_err(|_| Error::LifecycleHold)?.reason = Some(e);
                let saved = self.latch_named("global".into(), e);
                let _ = stop.send(true);
                return saved.and(Err(e));
            }
        }
    }
    pub(crate) async fn finish(&self, orderly: bool, failed: bool) -> Result<()> {
        let failed = failed || self.failed.load(Ordering::SeqCst);
        if failed && !self.has_holds() {
            self.mark_unclean();
        }
        if !orderly || self.unsafe_exit.load(Ordering::SeqCst) {
            {
                let mut s = self.status.lock().map_err(|_| Error::LifecycleHold)?;
                s.process = "FAILED".into();
                s.reason = Some(Error::LifecycleHold);
            }
            self.snapshot()?;
            return Err(Error::Stopped);
        }
        // Bounded post-join tail readback; full retained validation runs at reopen.
        // Failed readback leaves RUNNING, not a falsely clean completion.
        let (points, epoch) =
            tokio::time::timeout(std::time::Duration::from_secs(3), self.terminal_witness())
                .await
                .map_err(|_| Error::RedisUnavailable)??;
        let holds = self.holds.lock().map_err(|_| Error::LifecycleHold)?.clone();
        self.disk.write(
            "attempt.json",
            &Attempt {
                schema: "finam.md.continuous-attempt.v1".into(),
                instance: self.instance.clone(),
                phase: "terminal".into(),
                orderly: true,
                points,
                holds_hash: hash(&holds)?,
                reason: failed.then_some(Error::LifecycleHold),
                epoch: Some(epoch),
            },
            true,
        )?;
        self.status
            .lock()
            .map_err(|_| Error::LifecycleHold)?
            .process = if failed { "FAILED" } else { "STOPPED" }.into();
        self.snapshot()
    }
    pub(crate) async fn calendar_watch(
        self: Arc<Self>,
        stop: watch::Sender<bool>,
        mut rx: watch::Receiver<bool>,
    ) -> Result<()> {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
        loop {
            tokio::select! {biased;_=crate::service::wait_stop(&mut rx)=>return Ok(()),_=tick.tick()=>{}}
            let checked = (|| {
                let proposed = self.policy()?;
                // Emergency close never waits on Redis INFO or a blocked commit.
                if proposed.disconnect(now()) {
                    self.status
                        .lock()
                        .map_err(|_| Error::LifecycleHold)?
                        .exchange_disconnect = true;
                    let _ = stop.send(true);
                }
                // Effective updates serialize with admission, but the watcher
                // never blocks its next emergency/expiry check on Redis work.
                if let Ok(_admission) = self.write_state.try_lock() {
                    self.accept_live_policy()?;
                }
                Ok(())
            })();
            if let Err(e) = checked {
                let saved = self.latch_named("global".into(), e);
                let _ = stop.send(true);
                return saved.and(Err(e));
            }
        }
    }
}
fn accept_policy(disk: &disk::Disk, p: &veto::Policy) -> Result<()> {
    check_policy(disk, p)?;
    let next = (p.revision, hash(p)?);
    if !disk.exists("calendar-history.json")?
        || hash(&disk.read::<veto::Policy>("calendar-history.json")?)? != next.1
    {
        disk.write("calendar-history.json", p, true)?;
    }
    if disk.exists("calendar-revision.json")? {
        let prior: (u64, String) = disk.read("calendar-revision.json")?;
        if next.0 < prior.0 || (next.0 == prior.0 && next.1 != prior.1) {
            return Err(Error::Calendar);
        }
        if next == prior {
            return Ok(());
        }
    }
    disk.write("calendar-revision.json", &next, true)
}
fn check_policy(disk: &disk::Disk, p: &veto::Policy) -> Result<()> {
    if disk.exists("calendar-revision.json")? {
        let old: (u64, String) = disk.read("calendar-revision.json")?;
        if p.revision < old.0 || p.revision == old.0 && hash(p)? != old.1 {
            return Err(Error::Calendar);
        }
    }
    // New proposals cannot erase earlier official veto/disconnect windows. No
    // automatic aging-out of cancelled sessions at a policy roll-forward.
    if disk.exists("calendar-history.json")? {
        let old: veto::Policy = disk.read("calendar-history.json")?;
        if old.windows.iter().any(|w| {
            !p.windows
                .iter()
                .any(|n| n.from_ms <= w.from_ms && n.to_ms >= w.to_ms && n.action == w.action)
        }) {
            return Err(Error::Calendar);
        }
    }
    Ok(())
}
pub(crate) fn cancel_open(c: &Config, instance: &str) -> Result<()> {
    let disk = disk::Disk::lock(c, false)?;
    if disk.exists("attempt.json")? {
        let mut a: Attempt = disk.read("attempt.json")?;
        if a.instance == instance && (a.phase == "opening" || a.phase == "running") {
            // Cancellation during startup may have an unresolved Redis epoch.
            a.phase = "opening".into();
            a.orderly = false;
            a.reason = Some(Error::Stopped);
            disk.write("attempt.json", &a, true)?;
        }
    }
    Ok(())
}

fn operator_pending(disk: &disk::Disk) -> Result<bool> {
    if !disk.exists("operator-receipt.json")? {
        return Ok(false);
    }
    let r: serde_json::Value = disk.read("operator-receipt.json")?;
    if r["schema"] != "finam.md.operator-receipt.v1" {
        return Err(Error::LifecycleHold);
    }
    Ok(r["phase"] != "terminal")
}
/// Read-only local status; never steals the writer lock or claims READY from PID.
pub fn inspect(c: &Config) -> Result<serde_json::Value> {
    let disk = disk::Disk::reader(c)?;
    let current_holds: BTreeMap<String, Hold> = if disk.exists("holds.json")? {
        disk.read("holds.json")?
    } else {
        BTreeMap::new()
    };
    let mut value = serde_json::json!({"schema":"finam.md.continuous-status.v1","dataset":c.run_id,
        "process":"NOT_OBSERVED","lines":{},"model_readiness":false,"orders":false});
    let mut alive = false;
    let mut fresh = false;
    let policy = veto::Policy::load(c, now()).and_then(|p| {
        check_policy(&disk, &p)?;
        Ok(p)
    });
    let vetoed = policy
        .as_ref()
        .map_or(true, |p| !p.permits(now(), now() + 1));
    if disk.exists("status.json")? {
        let s: Status = disk.read("status.json")?;
        let running_attempt = if disk.exists("attempt.json")? {
            let a: Attempt = disk.read("attempt.json")?;
            a.instance == s.instance && a.phase == "running" && !a.orderly
        } else {
            false
        };
        alive = s.os_start.is_some() && os_start(s.pid) == s.os_start;
        fresh = now() >= s.at_ms && now() - s.at_ms <= 10000;
        value = serde_json::to_value(&s).map_err(|_| Error::LifecycleHold)?;
        value["holds"] = serde_json::to_value(&current_holds).map_err(|_| Error::LifecycleHold)?;
        if alive
            && !current_holds.is_empty()
            && matches!(s.process.as_str(), "RUNNING" | "DEGRADED")
        {
            value["process"] = "DEGRADED".into();
        }
        for (name, line) in &s.lines {
            let auth = line.auth_expires_at_ms.is_some_and(|at| now() < at);
            let healthy = alive
                && fresh
                && running_attempt
                && matches!(s.process.as_str(), "RUNNING" | "DEGRADED")
                && !vetoed
                && !s.exchange_disconnect
                && !current_holds.contains_key(name)
                && !current_holds.contains_key("global")
                && s.redis.get("monitor_status").map(String::as_str) == Some("HEALTHY")
                && !maintenance::blocked(&disk)?
                && !operator_pending(&disk)?;
            let ready = healthy && line.phase == "READY" && auth;
            let data_fresh = line.last_ws_open_ms.is_some_and(|open| {
                s.started_at_ms <= open && open + 60000 <= now() && now() - open - 60000 <= 180000
            });
            value["lines"][name]["transport_ready"] = ready.into();
            value["lines"][name]["recent_ws_data"] = data_fresh.into();
            value["lines"][name]["fresh_ws_data"] =
                (ready && data_fresh && line.last_ws_generation == Some(line.generation)).into();
            let authority = line.availability.as_ref().map(|a| &a.authority);
            let trading = authority.is_some_and(|a| {
                matches!(
                    a.phase,
                    crate::availability::Phase::Trading | crate::availability::Phase::Auction
                ) && a.valid_until_ms.is_some_and(|at| now() < at)
                    && a.interval
                        .is_some_and(|(from, to)| from <= now() && now() < to)
            });
            value["lines"][name]["market_ready"] = (ready
                && data_fresh
                && trading
                && line.last_ws_generation == Some(line.generation))
            .into();
            let lane = name.split_once(':').map(|(lane, _)| lane).unwrap_or("");
            let schedule_known = s.schedule.get(lane).is_some_and(|(phase, at)| {
                ["trading", "quiet", "auction"].contains(&phase.as_str())
                    && now() >= *at
                    && now() - *at <= 900000
            });
            let plan_current = line.plan_day_ms == crate::m10::calendar::day_start(now()).ok();
            let accounting = healthy
                && schedule_known
                && plan_current
                && line.accounted_slots.is_some()
                && line.next_due_at_ms.map_or(true, |at| at > now())
                && line.phase != "HOLD";
            value["lines"][name]["canonical_accounting_current"] = accounting.into();
            value["lines"][name]["accounting_status"] =
                if !healthy || !schedule_known || !plan_current {
                    "UNKNOWN"
                } else if accounting {
                    "CURRENT"
                } else {
                    "DUE"
                }
                .into();
        }
    }
    value["process_alive"] = alive.into();
    if disk.exists("calendar-revision.json")? {
        let accepted: (u64, String) = disk.read("calendar-revision.json")?;
        value["effective_calendar_revision"] = accepted.0.into();
        value["effective_calendar_sha256"] = accepted.1.clone().into();
        value["calendar_proposal_effective"] = policy
            .as_ref()
            .is_ok_and(|p| p.revision == accepted.0 && hash(p).is_ok_and(|h| h == accepted.1))
            .into();
    }
    if !cfg!(target_os = "linux") {
        value["process_alive"] = serde_json::Value::Null;
    }
    value["calendar_policy_valid"] = policy.is_ok().into();
    value["exceptional_publication_veto"] = vetoed.into();
    value["exchange_disconnect_required"] =
        policy.as_ref().is_ok_and(|p| p.disconnect(now())).into();
    value["status_fresh"] = fresh.into();
    value["process_health"] = if alive && fresh {
        "ALIVE_CURRENT_STATUS"
    } else {
        "NOT_CURRENT"
    }
    .into();
    value["readiness_proven"] = false.into(); // per-line facts must be assessed separately
    value["server_validation"] = "NOT_RUN_FILE_ONLY".into();
    value["maintenance_pending"] = maintenance::blocked(&disk)?.into();
    value["rewrite_pending"] = operations::blocked(&disk)?.into();
    value["operator_ack_pending"] = operator_pending(&disk)?.into();
    if disk.exists("attempt.json")? {
        let a: Attempt = disk.read("attempt.json")?;
        let holds: BTreeMap<String, Hold> = if disk.exists("holds.json")? {
            disk.read("holds.json")?
        } else {
            BTreeMap::new()
        };
        value["last_attempt"] = serde_json::json!({"instance":a.instance,"phase":a.phase,"orderly":a.orderly,"reason":a.reason});
        value["operator_approval_template"] = serde_json::json!({"schema":"finam.md.operator-approval.v1","dataset":c.run_id,
            "attempt_sha256":disk.raw_hash("attempt.json")?,"holds_sha256":hash(&holds)?,"reason_code":"REPLACE_WITH_EXPLICIT_REASON",
            "approval_id":instance_token(c)?,"clear_holds":[]});
    }
    Ok(value)
}

/// Explicit operator acknowledgement, while holding the exact same writer lock.
/// Approval pins the observed attempt/holds hashes, is consumed once, and never
/// repairs corruption. No provider call or implicit restart is made.
pub async fn acknowledge(c: &Config) -> Result<()> {
    let disk = disk::Disk::lock(c, false)?;
    if maintenance::blocked(&disk)? || operations::blocked(&disk)? {
        return Err(Error::LifecycleHold);
    }
    data::check_descriptor(c, &disk).await?;
    let approval: serde_json::Value = disk.read("operator-approval.json")?;
    let approval_hash = disk.raw_hash("operator-approval.json")?;
    if disk.exists("operator-receipt.json")?
        && disk.read::<serde_json::Value>("operator-receipt.json")?["approval_sha256"]
            == approval_hash
    {
        return Err(Error::LifecycleHold);
    }
    if approval["schema"] != "finam.md.operator-approval.v1"
        || approval["dataset"] != c.run_id
        || approval["attempt_sha256"] != disk.raw_hash("attempt.json")?
        || approval["reason_code"].as_str().map_or(true, |r| {
            r.is_empty()
                || r == "REPLACE_WITH_EXPLICIT_REASON"
                || r.len() > 64
                || !r.bytes().all(|x| x.is_ascii_alphanumeric() || x == b'_')
        })
    {
        return Err(Error::LifecycleHold);
    }
    let mut holds: BTreeMap<String, Hold> = if disk.exists("holds.json")? {
        disk.read("holds.json")?
    } else {
        BTreeMap::new()
    };
    if approval["holds_sha256"] != hash(&holds)? {
        return Err(Error::LifecycleHold);
    }
    let prior: Attempt = disk.read("attempt.json")?;
    data::validate_prior(c, &prior.points).await?;
    let checked = data::audit(c).await?;
    let mut conn = data::connection(c).await?;
    let epoch = data::get(&mut conn, &format!("{}:write-epoch", c.prefix()))
        .await?
        .ok_or(Error::LifecycleHold)?;
    let descriptor = data::read_descriptor(c, &disk)?;
    if !epoch.starts_with(&format!("{}:", descriptor.nonce)) {
        return Err(Error::LifecycleHold);
    }
    let started_key = format!("{}:started", c.prefix());
    let started = data::get(&mut conn, &started_key).await?;
    if started.is_none()
        && epoch == format!("{}:init", descriptor.nonce)
        && checked.counts.values().all(|counts| *counts == [0, 0, 0])
    {
        let _: Option<String> = redis::cmd("SET")
            .arg(&started_key)
            .arg(&descriptor.nonce)
            .arg("NX")
            .query_async(&mut conn)
            .await
            .map_err(|_| Error::RedisUnavailable)?;
    }
    if data::get(&mut conn, &started_key).await?.as_deref() != Some(descriptor.nonce.as_str()) {
        return Err(Error::LifecycleHold);
    }
    let clear: Vec<String> = serde_json::from_value(approval["clear_holds"].clone())
        .map_err(|_| Error::LifecycleHold)?;
    if clear.len() > 7 || clear.iter().any(|k| !holds.contains_key(k)) {
        return Err(Error::LifecycleHold);
    }
    for k in clear {
        holds.remove(&k);
    }
    disk.write(
        "operator-receipt.json",
        &serde_json::json!({"schema":"finam.md.operator-receipt.v1",
        "phase":"pending","approval_sha256":approval_hash,"at_ms":now()}),
        true,
    )?;
    disk.write("holds.json", &holds, true)?;
    disk.write(
        "attempt.json",
        &Attempt {
            schema: "finam.md.continuous-attempt.v1".into(),
            instance: prior.instance,
            phase: "terminal".into(),
            orderly: true,
            points: checked.points,
            holds_hash: hash(&holds)?,
            reason: None,
            epoch: Some(epoch),
        },
        true,
    )?;
    // The changed attempt hash makes the same approval unusable for another
    // crash/maintenance. Retain the approval bytes and a bounded latest receipt.
    disk.write("operator-receipt.json",&serde_json::json!({"schema":"finam.md.operator-receipt.v1","phase":"terminal",
        "at_ms":now(),"approval_sha256":disk.raw_hash("operator-approval.json")?,"attempt_sha256":disk.raw_hash("attempt.json")?}),true)
}

pub async fn maintain(c: &Config) -> Result<serde_json::Value> {
    maintenance::run(c).await
}
