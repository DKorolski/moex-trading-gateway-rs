//! Native source-only Coordinator adapter and separately driven consumers.
//! Explicit library composition, not an operational CLI/auto-restart grant.
//! The serial driver uses independent recovery clocks only for this native
//! mode. Aggregate consumer-worker/EOD qualification is still pending.
use super::{
    calendar::AdmittedCalendar,
    lifecycle::{self, ModelState, Supervisor, Time},
    PrimaryProcessor,
};
use crate::{
    runner::primary::{live, runtimes::RuntimeSettings, Coordinator},
    transport::StopHandle,
};
use anyhow::{ensure, Context};
use broker_finam::ShadowInstrument;
use finam_shadow_models::local::{contract::Manifest, inbox::Inbox, Journal};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::Write,
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};
mod consumer;
pub mod entry;
pub mod evidence;
pub mod inputs;
mod producer;
pub mod reader;
mod recovery;
pub mod supervisor;
mod worker;
pub use consumer::{Consumer, Progress};
pub(crate) use producer::{Input, Producer};
pub(crate) use recovery::Recovery;
pub use recovery::RecoveryView;
#[cfg(test)]
pub(crate) mod tests;

pub fn implementation_sha256() -> anyhow::Result<String> {
    let parts: &[&[u8]] = &[
        include_bytes!("mod.rs"),
        include_bytes!("producer.rs"),
        include_bytes!("consumer.rs"),
        include_bytes!("entry.rs"),
        include_bytes!("evidence.rs"),
        include_bytes!("inputs.rs"),
        include_bytes!("../../../../../scripts/finam_separated_capture.py"),
        include_bytes!("../../models_cli/separated.rs"),
        include_bytes!("recovery.rs"),
        include_bytes!("worker.rs"),
        include_bytes!("supervisor.rs"),
        include_bytes!("reader.rs"),
        include_bytes!("reader/source.rs"),
        include_bytes!("reader/facts.rs"),
        include_bytes!("reader/lineage.rs"),
        include_bytes!("../lifecycle.rs"),
        include_bytes!("../entry.rs"),
        include_bytes!("../additional_models/separated.rs"),
        include_bytes!("../../runner/primary/runtimes.rs"),
        include_bytes!("../../runner/primary.rs"),
    ];
    Ok(crate::seed::digest(&serde_json::to_vec(&(
        "finam.shadow.separated.impl.v1",
        parts
            .iter()
            .map(|p| crate::seed::digest(p))
            .collect::<Vec<_>>(),
        finam_shadow_models::local::implementation_sha256()?,
        super::additional_models::implementation(),
    ))?))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Error {
    ArtifactDeadline,
    Admission,
    Continuity,
    Paused,
    ModelDeadline,
    Model,
    Stopped,
    Clock,
    SharedStorage,
    Account,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "separated runtime: {self:?}")
    }
}
impl std::error::Error for Error {}
type Result<T> = std::result::Result<T, Error>;
pub(crate) struct AdmittedSource {
    pub processor: PrimaryProcessor,
    pub calendar: AdmittedCalendar,
    pub settings: RuntimeSettings,
    pub account_sha256: String,
    pub metadata_valid_until_ms: i64,
}
struct Binding {
    config: String,
    policy: super::PrimaryPolicy,
    first: i64,
    deadline: i64,
    account_sha256: String,
    seed_len: u64,
    uncertainty_ms: u64,
    stop_timeout_ms: u64,
    metadata_valid_until_ms: i64,
    required: Vec<i64>,
    eod_ms: i64,
    calendar_sha256: String,
}
struct Control {
    life: Supervisor,
    stops: BTreeMap<ShadowInstrument, StopHandle>,
    finished: BTreeMap<ShadowInstrument, bool>,
}
struct Log {
    file: File,
    seq: u64,
    head: String,
    bytes: u64,
}
impl Log {
    fn append(&mut self, kind: &str, data: Value) -> std::io::Result<()> {
        let payload =
            json!({"sequence":self.seq,"previous_sha256":self.head,"kind":kind,"data":data});
        let bytes = serde_json::to_vec(&payload)?;
        let sha = crate::seed::digest(&bytes);
        let row = serde_json::to_vec(&json!({"sha256":sha,"payload":payload}))?;
        if row.len() > 2 * 1024 * 1024 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "control record bound",
            ));
        }
        let total = self
            .bytes
            .checked_add(row.len() as u64 + 1)
            .filter(|n| *n <= reader::MAX_FILE)
            .ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "control file bound")
            })?;
        self.file.write_all(&row)?;
        self.file.write_all(b"\n")?;
        self.file.sync_all()?;
        self.head = sha;
        self.seq += 1;
        self.bytes = total;
        Ok(())
    }
}
#[cfg(test)]
type LogProbe = Arc<dyn Fn(&str) + Send + Sync>;
#[cfg(test)]
type TransportProbe = Arc<dyn Fn(ShadowInstrument, &Value) + Send + Sync>;
#[cfg(test)]
type ArtifactProbe = Arc<dyn Fn(supervisor::ArtifactPhase) + Send + Sync>;
#[cfg(test)]
type AckProbe =
    Arc<dyn Fn(ShadowInstrument, finam_shadow_models::local::inbox::AckPhase) + Send + Sync>;
struct Shared {
    #[cfg(test)]
    transport_probe: Mutex<Option<TransportProbe>>,
    #[cfg(test)]
    log_probe: Mutex<Option<LogProbe>>,
    #[cfg(test)]
    artifact_probe: Mutex<Option<ArtifactProbe>>,
    #[cfg(test)]
    ack_probe: Mutex<Option<AckProbe>>,
    #[cfg(test)]
    before_model_lock: std::sync::atomic::AtomicBool,
    consumer_claimed: std::sync::atomic::AtomicBool,
    consumer_admission: Mutex<()>,
    manifest: Manifest,
    bindings: BTreeMap<ShadowInstrument, Binding>,
    inbox: Mutex<Inbox>,
    models: Mutex<Journal>,
    control: Mutex<Control>,
    gates: Mutex<BTreeMap<ShadowInstrument, super::ContinuityGate>>,
    log: Mutex<Log>,
    root: StopHandle,
    origin: Instant,
}
impl Shared {
    fn artifact_checkpoint(&self, phase: supervisor::ArtifactPhase) {
        #[cfg(test)]
        {
            let probe = self.artifact_probe.lock().unwrap().clone();
            if let Some(probe) = probe {
                probe(phase);
            }
        }
        #[cfg(not(test))]
        let _ = phase;
    }
    fn lock<'a, T>(&self, m: &'a Mutex<T>) -> Result<MutexGuard<'a, T>> {
        m.lock().map_err(|_| {
            self.root.stop();
            Error::SharedStorage
        })
    }
    fn time(&self) -> Result<Time> {
        let (utc_ms, mono) = crate::timing::sample_clock();
        let mono_ms = mono
            .checked_duration_since(self.origin)
            .and_then(|d| u64::try_from(d.as_millis()).ok())
            .ok_or_else(|| {
                self.root.stop();
                Error::Clock
            })?;
        Ok(Time { utc_ms, mono_ms })
    }
    fn event(&self, kind: &str, data: Value) -> Result<()> {
        #[cfg(test)]
        {
            let probe = self.log_probe.lock().unwrap().clone();
            if let Some(probe) = probe {
                probe(kind);
            }
        }
        let r = self
            .lock(&self.log)?
            .append(kind, data)
            .map_err(|_| Error::SharedStorage);
        if r.is_err() {
            self.root.stop();
        }
        r
    }
    fn source_error(&self, i: ShadowInstrument, e: Error) {
        if matches!(e, Error::SharedStorage | Error::Clock | Error::Account) {
            self.root.stop();
        }
        if let Ok(mut c) = self.control.lock() {
            if self.root.is_stopped() {
                c.life.stop();
                for stop in c.stops.values() {
                    stop.stop();
                }
            } else {
                if let Ok(now) = self.time() {
                    if let Some(lane) = c.life.lane_mut(i) {
                        let _ = lane.model_incomplete(now);
                    }
                    let _ = c.life.fault(i, lifecycle::Fault::SourceIntegrity, now);
                }
                if let Some(stop) = c.stops.get(&i) {
                    stop.stop();
                }
            }
        } else {
            self.root.stop();
        }
    }
    fn model_guard(&self, i: ShadowInstrument) -> Result<()> {
        if self.root.is_stopped() {
            return Err(Error::Stopped);
        }
        {
            let mut c = self.lock(&self.control)?;
            let now = self.time()?;
            let lane = c.life.lane_mut(i).ok_or(Error::Admission)?;
            lane.tick(now).map_err(|e| {
                if e == lifecycle::Error::Clock {
                    Error::Clock
                } else {
                    Error::Continuity
                }
            })?;
            match lane.model() {
                ModelState::Ready => (),
                ModelState::Incomplete => return Err(Error::ModelDeadline),
                ModelState::Stopped => return Err(Error::Stopped),
                _ => return Err(Error::Paused),
            }
            if now.utc_ms >= self.bindings[&i].deadline {
                return Err(Error::Stopped);
            }
        }
        // Do not hold the lifecycle lock while acquiring a physical gate.
        if !self.lock(&self.gates)?.get(&i).is_some_and(|g| g.healthy()) {
            return Err(Error::Paused);
        }
        Ok(())
    }
}
pub struct Separated {
    shared: Arc<Shared>,
    sources: Vec<SourceOwner>,
    output: std::path::PathBuf,
    entry_inputs: Option<inputs::InputReceipt>,
}
impl Separated {
    pub(crate) fn create(
        manifest: Manifest,
        sources: Vec<AdmittedSource>,
        output: &Path,
        root: StopHandle,
        admission: Value,
    ) -> anyhow::Result<Self> {
        manifest.validate()?;
        ensure!(
            !root.is_stopped() && !output.exists() && !sources.is_empty(),
            "fresh separated output/STOP"
        );
        let (utc_ms, origin) = crate::timing::sample_clock();
        let mut lanes = Vec::new();
        let mut stops = BTreeMap::new();
        let mut bindings = BTreeMap::new();
        for s in &sources {
            s.calendar
                .validate_entry(utc_ms)
                .map_err(|_| anyhow::anyhow!("fresh source calendar"))?;
            let i = s.processor.source_instrument();
            let seed = manifest
                .seeds
                .iter()
                .find(|seed| seed.binding.instrument == i.symbol())
                .context("source seed")?;
            ensure!(
                s.processor.config_sha256() == s.settings.config_sha256
                    && s.processor.next_label_ms() == Some(manifest.freeze_at_ms)
                    && s.calendar.required().first() == Some(&manifest.freeze_at_ms)
                    && s.settings.deadline_ms > utc_ms
                    && seed.binding.provider_id == i.venue_symbol(),
                "native source/manifest binding"
            );
            let required = s.calendar.required();
            let deadlines = required
                .iter()
                .enumerate()
                .map(|(n, label)| {
                    if n + 1 == required.len() {
                        s.calendar.eod_check_at_ms()
                    } else {
                        label + 600_000 + 2_000 - s.settings.clock_uncertainty_ms as i64 + 1
                    }
                })
                .collect();
            lanes.push(
                lifecycle::Lane::new(
                    i,
                    0,
                    0,
                    0,
                    deadlines,
                    s.calendar.eod_check_at_ms(),
                    Time { utc_ms, mono_ms: 0 },
                )
                .map_err(|_| anyhow::anyhow!("source lifecycle"))?,
            );
            ensure!(
                bindings
                    .insert(
                        i,
                        Binding {
                            config: s.settings.config_sha256.clone(),
                            policy: s.settings.policy.clone(),
                            first: manifest.freeze_at_ms,
                            deadline: s.settings.deadline_ms,
                            account_sha256: s.account_sha256.clone(),
                            seed_len: seed.history.len() as u64,
                            uncertainty_ms: s.settings.clock_uncertainty_ms,
                            stop_timeout_ms: s.settings.stop_timeout_ms,
                            metadata_valid_until_ms: s.metadata_valid_until_ms,
                            required: s.calendar.required().to_vec(),
                            eod_ms: s.calendar.eod_check_at_ms(),
                            calendar_sha256: s.calendar.sha256().to_owned()
                        }
                    )
                    .is_none(),
                "duplicate physical source"
            );
            stops.insert(i, StopHandle::connection_scope());
        }
        std::fs::create_dir(output)?;
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(output.join("model-manifest.json"))?;
        file.write_all(&serde_json::to_vec(&manifest)?)?;
        file.sync_all()?;
        let inbox = Inbox::create(&output.join("canonical.sqlite"), manifest.clone())?;
        let models = Journal::create(&output.join("models.sqlite"), manifest.clone())?;
        let mut log = Log {
            file: OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(output.join("separated-control.jsonl"))?,
            seq: 0,
            head: "0".repeat(64),
            bytes: 0,
        };
        log.append("admission", json!({"admission":admission,"manifest_sha256":manifest.sha256()?,
            "schema":"finam.shadow.separated-source.v1","full_session_qualified":false,"real_orders":false}))?;
        File::open(output)?.sync_all()?;
        if let Some(parent) = output.parent().filter(|p| !p.as_os_str().is_empty()) {
            File::open(parent)?.sync_all()?;
        }
        let control = Control {
            life: Supervisor::new(lanes).map_err(|_| anyhow::anyhow!("source set"))?,
            finished: stops.keys().map(|i| (*i, false)).collect(),
            stops,
        };
        let shared = Arc::new(Shared {
            #[cfg(test)]
            log_probe: Mutex::new(None),
            #[cfg(test)]
            transport_probe: Mutex::new(None),
            #[cfg(test)]
            artifact_probe: Mutex::new(None),
            #[cfg(test)]
            ack_probe: Mutex::new(None),
            #[cfg(test)]
            before_model_lock: std::sync::atomic::AtomicBool::new(false),
            consumer_claimed: std::sync::atomic::AtomicBool::new(false),
            consumer_admission: Mutex::new(()),
            manifest,
            bindings,
            inbox: Mutex::new(inbox),
            models: Mutex::new(models),
            control: Mutex::new(control),
            gates: Mutex::new(BTreeMap::new()),
            log: Mutex::new(log),
            root,
            origin,
        });
        let mut owners = Vec::new();
        for s in sources {
            let i = s.processor.source_instrument();
            let stop = shared.lock(&shared.control)?.stops[&i].clone();
            let producer = Producer {
                shared: shared.clone(),
                instrument: i,
                stop: stop.clone(),
                gate: None,
                finished: false,
            };
            let owner = Coordinator::with_md(s.processor, producer)
                .map_err(|_| anyhow::anyhow!("MD coordinator"))?;
            owners.push(SourceOwner {
                instrument: i,
                owner,
                calendar: s.calendar,
                stop,
                shared: shared.clone(),
            });
        }
        Ok(Self {
            entry_inputs: None,
            shared,
            sources: owners,
            output: output.to_owned(),
        })
    }
    /// Each source remains independent. Taking sources does not start tasks;
    /// callers must separately drive/join consumers and qualify the supervisor.
    pub fn take_sources(&mut self) -> Vec<SourceOwner> {
        std::mem::take(&mut self.sources)
    }
    pub fn consumer(&self) -> Consumer {
        Consumer(self.shared.clone())
    }
    pub fn snapshot(&self) -> Result<Value> {
        self.consumer().snapshot()
    }
}
pub struct SourceOwner {
    instrument: ShadowInstrument,
    owner: Coordinator,
    calendar: AdmittedCalendar,
    stop: StopHandle,
    shared: Arc<Shared>,
}
impl SourceOwner {
    pub fn instrument(&self) -> ShadowInstrument {
        self.instrument
    }
    pub async fn run(
        self,
        auth: Arc<crate::auth::AuthLifecycle>,
        client: Arc<broker_finam::Stage8bP1fO2GetOnlyClientV1>,
    ) -> std::result::Result<live::RunReport, live::Cause> {
        if crate::timing::now_ms() > self.shared.bindings[&self.instrument].metadata_valid_until_ms
        {
            self.shared.source_error(self.instrument, Error::Admission);
            return Err(live::Cause::Binding);
        }
        if !auth.binds(client.account_id())
            || client.shadow_instrument() != self.instrument
            || crate::seed::digest(client.account_id().as_bytes())
                != self.shared.bindings[&self.instrument].account_sha256
        {
            self.shared.source_error(self.instrument, Error::Account);
            return Err(live::Cause::Binding);
        }
        struct StopOnDrop(StopHandle);
        impl Drop for StopOnDrop {
            fn drop(&mut self) {
                self.0.stop();
            }
        }
        let _guard = StopOnDrop(self.stop.clone());
        let work = live::run(self.owner, self.calendar, auth, client);
        tokio::pin!(work);
        // A terminal result never stops its healthy sibling. Root cancellation
        // is explicitly relayed and the actual driver is awaited for its drain.
        let result = tokio::select! {biased;
            _=self.shared.root.cancelled()=>{ self.stop.stop(); work.await },
            result=&mut work=>result,
        };
        let cause = match &result {
            Ok(r) => &r.cause,
            Err(e) => e,
        };
        if shared_auth_or_clock(cause) {
            self.shared.source_error(self.instrument, Error::Account);
        } else if !matches!(
            cause,
            live::Cause::RequestedStop | live::Cause::RunDeadline | live::Cause::EndOfSession
        ) {
            self.shared.source_error(self.instrument, Error::Continuity);
        }
        result
    }
}
fn shared_auth_or_clock(cause: &live::Cause) -> bool {
    use crate::{
        auth::PrimaryAuthClass,
        runner::primary::{reconnect, CoordinatorError, RestFailure},
        socket::primary::Kind,
    };
    match cause {
        live::Cause::Socket(f) => match f.kind {
            Kind::Auth(c) => c != PrimaryAuthClass::Unavailable,
            Kind::Clock => true,
            _ => false,
        },
        live::Cause::Recovery(reconnect::Error::Auth(c)) => *c != PrimaryAuthClass::Unavailable,
        live::Cause::Recovery(reconnect::Error::Source(super::PrimaryError::Clock))
        | live::Cause::Coordinator(CoordinatorError::Source(super::PrimaryError::Clock))
        | live::Cause::Coordinator(CoordinatorError::Rest(RestFailure::Authentication))
        | live::Cause::Http(RestFailure::Authentication) => true,
        _ => false,
    }
}
