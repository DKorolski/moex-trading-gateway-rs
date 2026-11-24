//! Explicit source+model task owner; no operational CLI or restart grant.
use super::*;
use serde::Deserialize;
use std::{future::Future, time::Duration};
use tokio::{task::JoinSet, time::Instant as AsyncInstant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Exit {
    Eod,
    Stop,
    Deadline,
    Failed,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceFacts {
    pub instrument: ShadowInstrument,
    pub exit: Exit,
    pub canonical: u64,
    pub io_joined: bool,
    pub finalized: bool,
    pub resolved: bool,
    pub completion: Option<super::super::eod::Completion>,
}
impl SourceFacts {
    pub(super) fn from_report(i: ShadowInstrument, report: &Value) -> anyhow::Result<Self> {
        let Some(r) = report.get("Ok") else {
            ensure!(
                report.get("Err").is_some() && report.as_object().is_some_and(|o| o.len() == 1),
                "source result"
            );
            return Ok(Self {
                instrument: i,
                exit: Exit::Failed,
                canonical: 0,
                io_joined: false,
                finalized: false,
                resolved: false,
                completion: None,
            });
        };
        ensure!(
            report.as_object().is_some_and(|o| o.len() == 1),
            "source result"
        );
        let boolean = |k: &str| r[k].as_bool().context("source bool");
        let exit = match r["cause"].as_str() {
            Some("EndOfSession") => Exit::Eod,
            Some("RequestedStop") => Exit::Stop,
            Some("RunDeadline") => Exit::Deadline,
            _ => Exit::Failed,
        };
        let joined =
            boolean("socket_drained")? && boolean("http_drained")? && boolean("writer_drained")?;
        ensure!(
            boolean("all_workers_drained")? == joined && !boolean("full_session_qualified")?,
            "source join/credit"
        );
        let resolved = r["unresolved_transport_fault"].is_null()
            && r["recovery"]
                .as_array()
                .context("recovery")?
                .iter()
                .all(|a| {
                    a["transport_unresolved"] == false
                        && a["canonical_unresolved"] == false
                        && a["terminal"].is_null()
                });
        Ok(Self {
            instrument: i,
            exit,
            canonical: r["canonical_commits"].as_u64().context("source count")?,
            io_joined: joined,
            finalized: boolean("session_finalized")?,
            resolved,
            completion: serde_json::from_value(r["completion"].clone())?,
        })
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum StopReason {
    SourcesFinished,
    OperatorOrSharedFault,
    RunDeadline,
    WorkerFailure,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopWitness {
    pub reason: StopReason,
    pub requested_at_ms: i64,
    pub joined_at_ms: i64,
    pub elapsed_ms: u64,
    pub budget_ms: u64,
}
impl StopWitness {
    pub(super) fn validate(&self) -> anyhow::Result<()> {
        let wall = i128::from(self.joined_at_ms) - i128::from(self.requested_at_ms);
        ensure!(
            wall >= 0
                && (wall - i128::from(self.elapsed_ms)).unsigned_abs() <= 100
                && (1..=15000).contains(&self.budget_ms)
                && self.elapsed_ms <= self.budget_ms,
            "supervisor STOP clocks/budget"
        );
        Ok(())
    }
}
/// Parent-issued after the artifact task actually joined within budget.
/// Candidate JSON cannot mint this witness.
/// ```compile_fail
/// use finam_signal_shadow::primary::separated::supervisor::Pin;
/// let forged: Pin = serde_json::from_str("{}").unwrap();
/// ```
#[derive(Debug, Clone, Serialize)]
pub struct Pin {
    pub(crate) sha256: String,
    pub(crate) bytes: u64,
    /// Out-of-band parent witness includes ACTUAL artifact-task join.
    pub(crate) stop: StopWitness,
}
impl Pin {
    pub fn sha256(&self) -> &str {
        &self.sha256
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    pub fn stop(&self) -> &StopWitness {
        &self.stop
    }
}
#[derive(Debug, Clone)]
pub(super) struct Candidate {
    pub sha256: String,
    pub bytes: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ArtifactPhase {
    BeforeStage,
    BeforeCandidate,
    BeforeFsync,
    AfterFsync,
}
#[derive(Debug)]
pub struct Finished {
    /// Absent if any writer is unjoined/ambiguous. No reads of mutable stores.
    pub completion: Option<Pin>,
    pub source_tasks_joined: bool,
    pub model_worker_joined: bool,
    pub artifact_writer_joined: bool,
    pub failure: Option<Error>,
    pending_worker: Option<worker::Worker>,
    pending_artifact: Option<tokio::task::JoinHandle<Result<Candidate>>>,
}
impl Finished {
    /// Cleanup only: no late publication or Pin can be created by this path.
    pub async fn join_remaining_artifact(&mut self, budget_ms: u64) -> bool {
        let Some(task) = self.pending_artifact.as_mut() else {
            return self.artifact_writer_joined;
        };
        if !(1..=15000).contains(&budget_ms) {
            return false;
        }
        if tokio::time::timeout(Duration::from_millis(budget_ms), task)
            .await
            .is_err()
        {
            return false;
        }
        self.pending_artifact = None;
        self.artifact_writer_joined = true;
        true
    }
    /// A late join can release resources but NEVER reseals or upgrades a
    /// failed bounded run. The returned completion remains absent.
    pub async fn join_remaining_model(&mut self, budget_ms: u64) -> bool {
        let Some(worker) = self.pending_worker.as_mut() else {
            return self.model_worker_joined;
        };
        if !(1..=15000).contains(&budget_ms) {
            return false;
        }
        let until = AsyncInstant::now() + Duration::from_millis(budget_ms);
        while !worker.finished() && AsyncInstant::now() < until {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        if !worker.finished() {
            return false;
        }
        let _ = worker.join();
        self.pending_worker = None;
        self.model_worker_joined = true;
        true
    }
}
struct CancelGuard {
    shared: Arc<Shared>,
    complete: bool,
}
impl Drop for CancelGuard {
    fn drop(&mut self) {
        if !self.complete {
            self.shared.root.stop();
        }
    }
}
impl Separated {
    pub async fn run(
        self,
        auth: Arc<crate::auth::AuthLifecycle>,
        clients: BTreeMap<ShadowInstrument, Arc<broker_finam::Stage8bP1fO2GetOnlyClientV1>>,
    ) -> anyhow::Result<Finished> {
        if clients.len() != self.sources.len() {
            self.shared.root.stop();
            anyhow::bail!("exact source clients");
        }
        for (i, b) in &self.shared.bindings {
            let valid = clients.get(i).is_some_and(|client| {
                client.shadow_instrument() == *i
                    && auth.binds(client.account_id())
                    && crate::seed::digest(client.account_id().as_bytes()) == b.account_sha256
            });
            if !valid {
                self.shared.source_error(*i, Error::Account);
                anyhow::bail!("account/instrument");
            }
        }
        self.run_with(move |source| {
            let auth = auth.clone();
            let client = clients[&source.instrument].clone();
            async move { source.run(auth, client).await }
        })
        .await
    }
    pub(super) async fn run_with<F, Fut>(mut self, factory: F) -> anyhow::Result<Finished>
    where
        F: Fn(SourceOwner) -> Fut,
        Fut: Future<Output = std::result::Result<live::RunReport, live::Cause>> + Send + 'static,
    {
        ensure!(
            self.sources.len() == self.shared.bindings.len() && !self.shared.root.is_stopped(),
            "fresh owned source set"
        );
        let mut cancel = CancelGuard {
            shared: self.shared.clone(),
            complete: false,
        };
        let budget = self
            .shared
            .bindings
            .values()
            .map(|b| b.stop_timeout_ms)
            .max()
            .context("source budget")?;
        ensure!((1..=15000).contains(&budget), "STOP budget");
        let run_until = self
            .shared
            .bindings
            .values()
            .map(|b| b.deadline.min(b.eod_ms))
            .max()
            .unwrap();
        let wall = crate::timing::now_ms();
        ensure!(
            run_until > wall && run_until - wall <= 86400000,
            "supervisor run window"
        );
        let mut worker = worker::Worker::start(self.shared.clone()).map_err(anyhow::Error::from)?;
        let deadline = AsyncInstant::now() + Duration::from_millis((run_until - wall) as u64);
        let mut tasks = JoinSet::new();
        for source in self.sources.drain(..) {
            let i = source.instrument;
            let work = factory(source);
            tasks.spawn(async move { (i, work.await) });
        }
        let mut facts = BTreeMap::new();
        let mut records = BTreeMap::new();
        let mut panic = false;
        let reason = loop {
            if tasks.is_empty() {
                break StopReason::SourcesFinished;
            }
            tokio::select! {biased;
                _=self.shared.root.cancelled()=>break StopReason::OperatorOrSharedFault,
                _=tokio::time::sleep_until(deadline)=>break StopReason::RunDeadline,
                result=tasks.join_next()=>{
                    match result {
                        Some(Ok((i,r)))=>self.record_source(i,r,&mut facts,&mut records)?,
                        _=>{panic=true;self.shared.root.stop();break StopReason::WorkerFailure;}
                    }
                }
                _=tokio::time::sleep(Duration::from_millis(20))=>{
                    if worker.finished(){self.shared.root.stop();break StopReason::WorkerFailure;}
                }
            }
        };
        // One clock anchor supplies BOTH wall and monotonic STOP evidence.
        let start = crate::timing::sample_clock();
        let stop_until = AsyncInstant::now() + Duration::from_millis(budget);
        worker.stop();
        for (i, stop) in self
            .shared
            .lock(&self.shared.control)
            .map_err(anyhow::Error::from)?
            .stops
            .iter()
        {
            // At EOD the native actor must observe its own EOD trigger, not
            // be relabelled operator STOP by a racing parent timer. Its own
            // callback/deadline guard is already closed. Only the existing
            // bounded join allowance remains; no extra market time is given.
            let b = &self.shared.bindings[i];
            if force_source_stop(reason, b.deadline, b.eod_ms) {
                stop.stop();
            }
        }
        let mut source_joined = !panic;
        while !tasks.is_empty() {
            match tokio::time::timeout_at(stop_until, tasks.join_next()).await {
                Ok(Some(Ok((i, r)))) => self.record_source(i, r, &mut facts, &mut records)?,
                Ok(_) => {
                    source_joined = false;
                    self.shared.root.stop();
                }
                Err(_) => {
                    source_joined = false;
                    self.shared.root.stop();
                    tasks.abort_all();
                    break;
                }
            }
        }
        while !worker.finished() && AsyncInstant::now() < stop_until {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        let model_joined = worker.finished();
        let worker_result = if model_joined {
            worker.join()
        } else {
            Err(Error::Stopped)
        };
        let joined = crate::timing::sample_clock();
        let witness = StopWitness {
            reason,
            requested_at_ms: start.0,
            joined_at_ms: joined.0,
            elapsed_ms: joined
                .1
                .checked_duration_since(start.1)
                .and_then(|d| u64::try_from(d.as_millis()).ok())
                .unwrap_or(u64::MAX),
            budget_ms: budget,
        };
        if !source_joined
            || !model_joined
            || worker_result.is_err()
            || facts.len() != self.shared.bindings.len()
            || facts.values().any(|f| !f.io_joined)
        {
            self.shared.root.stop();
            return Ok(Finished {
                completion: None,
                source_tasks_joined: source_joined,
                model_worker_joined: model_joined,
                artifact_writer_joined: false,
                failure: Some(Error::SharedStorage),
                pending_worker: if model_joined { None } else { Some(worker) },
                pending_artifact: None,
            });
        }
        witness.validate()?;
        self.shared
            .lock(&self.shared.control)
            .map_err(anyhow::Error::from)?
            .life
            .stop();
        #[cfg(test)]
        let clock = crate::timing::shared_fixture_sample();
        let mut seal = tokio::task::spawn_blocking(move || {
            #[cfg(test)]
            if let Some(clock) = clock {
                return crate::timing::with_shared_fixture_sample(clock, || {
                    self.stage(witness, facts, records)
                });
            }
            self.stage(witness, facts, records)
        });
        let candidate = match tokio::time::timeout_at(stop_until, &mut seal).await {
            Ok(Ok(Ok(candidate))) => candidate,
            Err(_) => {
                return Ok(Finished {
                    completion: None,
                    source_tasks_joined: true,
                    model_worker_joined: true,
                    artifact_writer_joined: false,
                    failure: Some(Error::ArtifactDeadline),
                    pending_worker: None,
                    pending_artifact: Some(seal),
                })
            }
            _ => {
                return Ok(Finished {
                    completion: None,
                    source_tasks_joined: true,
                    model_worker_joined: true,
                    artifact_writer_joined: true,
                    failure: Some(Error::SharedStorage),
                    pending_worker: None,
                    pending_artifact: None,
                })
            }
        };
        let joined = crate::timing::sample_clock();
        let stop = StopWitness {
            reason,
            requested_at_ms: start.0,
            joined_at_ms: joined.0,
            elapsed_ms: joined
                .1
                .checked_duration_since(start.1)
                .and_then(|d| u64::try_from(d.as_millis()).ok())
                .unwrap_or(u64::MAX),
            budget_ms: budget,
        };
        if AsyncInstant::now() > stop_until || stop.validate().is_err() {
            return Ok(Finished {
                completion: None,
                source_tasks_joined: true,
                model_worker_joined: true,
                artifact_writer_joined: true,
                failure: Some(Error::ArtifactDeadline),
                pending_worker: None,
                pending_artifact: None,
            });
        }
        // No more IO: only the parent can publish this out-of-band authority.
        let pin = Pin {
            sha256: candidate.sha256,
            bytes: candidate.bytes,
            stop,
        };
        cancel.complete = true;
        Ok(Finished {
            completion: Some(pin),
            source_tasks_joined: true,
            model_worker_joined: true,
            artifact_writer_joined: true,
            failure: None,
            pending_worker: None,
            pending_artifact: None,
        })
    }
    fn record_source(
        &self,
        i: ShadowInstrument,
        result: std::result::Result<live::RunReport, live::Cause>,
        facts: &mut BTreeMap<ShadowInstrument, SourceFacts>,
        records: &mut BTreeMap<ShadowInstrument, (Value, i64)>,
    ) -> anyhow::Result<()> {
        let report = serde_json::to_value(&result)?;
        let fact = SourceFacts::from_report(i, &report)?;
        if !fact.io_joined {
            self.shared.root.stop();
        }
        if let Some(cause) = result
            .as_ref()
            .err()
            .or_else(|| result.as_ref().ok().map(|r| &r.cause))
        {
            if shared_auth_or_clock(cause) {
                self.shared.source_error(i, Error::Account);
            }
        }
        ensure!(
            facts.insert(i, fact.clone()).is_none(),
            "duplicate source result"
        );
        records.insert(i, (report, crate::timing::now_ms()));
        Ok(())
    }
    fn stage(
        &self,
        witness: StopWitness,
        facts: BTreeMap<ShadowInstrument, SourceFacts>,
        records: BTreeMap<ShadowInstrument, (Value, i64)>,
    ) -> Result<Candidate> {
        self.shared.artifact_checkpoint(ArtifactPhase::BeforeStage);
        for (i, (report, at)) in records {
            self.shared.event(
                "source_result",
                json!({"instrument":i,"report":report,"facts":facts[&i],
                "observed_at_ms":at,"recorded_at_ms":crate::timing::now_ms()}),
            )?;
        }
        self.shared.event(
            "source_model_joined",
            json!({"stop":witness,"sources":facts.values().collect::<Vec<_>>(),
            "model_worker_joined":true,"source_tasks_joined":true}),
        )?;
        let summary = json!({"schema":reader::SCHEMA,"artifact_publication":"UNPUBLISHED_CANDIDATE","implementation_sha256":implementation_sha256().map_err(|_|Error::SharedStorage)?,
            "manifest_sha256":self.shared.manifest.sha256().map_err(|_|Error::SharedStorage)?,
            "stop":witness,"sources":facts.values().collect::<Vec<_>>(),"root_stopped":self.shared.root.is_stopped(),
            "bindings":self.shared.bindings.iter().map(|(i,b)|json!({"instrument":i,"config":b.config,"policy":b.policy,
                "first":b.first,"deadline":b.deadline,"eod_ms":b.eod_ms,"required":b.required,"seed_len":b.seed_len,
                "uncertainty_ms":b.uncertainty_ms,"stop_timeout_ms":b.stop_timeout_ms,"calendar_sha256":b.calendar_sha256})).collect::<Vec<_>>(),
            "model_worker_joined":true,"source_tasks_joined":true,
            "full_session_qualified":false,"operational_activation":false,"real_orders":false,
            "files":reader::file_pins(&self.output).map_err(|_|Error::SharedStorage)?});
        self.shared
            .artifact_checkpoint(ArtifactPhase::BeforeCandidate);
        reader::write_candidate(&self.output, &summary, |phase| {
            self.shared.artifact_checkpoint(phase)
        })
        .map_err(|_| Error::SharedStorage)
    }
}
pub(super) fn force_source_stop(reason: StopReason, deadline: i64, eod: i64) -> bool {
    reason != StopReason::RunDeadline || deadline < eod
}
