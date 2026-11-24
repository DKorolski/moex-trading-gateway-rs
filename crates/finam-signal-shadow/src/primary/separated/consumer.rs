use super::*;
use finam_shadow_models::local::inbox::{AckEpoch, AckIntent, AckOutcome, AckPoint, AckStatus};
use finam_shadow_models::local::ModelStepFailure;

#[derive(Debug, Serialize)]
pub enum Progress {
    Waiting,
    Paused,
    Incomplete,
    Complete,
    Committed {
        sequence: u64,
        revision: u64,
        result_ids: Vec<String>,
    },
}
#[derive(Clone)]
pub struct Consumer(pub(super) Arc<Shared>);
impl Consumer {
    /// Blocking work: drive from a joined numerical worker, not socket/HTTP
    /// tasks. An ingress DB lock is NEVER held over numerical computation.
    /// This explicit API is not yet the qualified operational supervisor.
    pub fn step(&self, instrument: ShadowInstrument) -> Result<Progress> {
        let _call = self.0.lock(&self.0.consumer_admission)?;
        if self
            .0
            .consumer_claimed
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            return Err(Error::Admission);
        }
        self.step_owned(instrument)
    }
    pub(super) fn step_owned(&self, instrument: ShadowInstrument) -> Result<Progress> {
        if !self.0.bindings.contains_key(&instrument) {
            return Err(Error::Admission);
        }
        if self
            .0
            .lock(&self.0.control)?
            .life
            .lane(instrument)
            .ok_or(Error::Admission)?
            .model()
            == ModelState::Complete
        {
            return Ok(Progress::Complete);
        }
        match self.0.model_guard(instrument) {
            Ok(()) => (),
            Err(Error::Paused) => return Ok(Progress::Paused),
            Err(Error::ModelDeadline | Error::Stopped) => return Ok(Progress::Incomplete),
            Err(e) => {
                self.0.source_error(instrument, e);
                return Err(e);
            }
        }
        let r = self.deliver(instrument);
        match r {
            Err(Error::ModelDeadline | Error::Model) => {
                let mut control = self.0.lock(&self.0.control)?;
                let now = self.0.time()?;
                let update = control
                    .life
                    .lane_mut(instrument)
                    .ok_or(Error::Admission)?
                    .model_incomplete(now);
                drop(control);
                if update.is_err() {
                    self.0.source_error(instrument, Error::Clock);
                    return Err(Error::Clock);
                }
            }
            Err(Error::Paused) => return Ok(Progress::Paused),
            Err(e) => self.0.source_error(instrument, e),
            Ok(_) => (),
        }
        r
    }
    fn deliver(&self, i: ShadowInstrument) -> Result<Progress> {
        let cursors = self
            .0
            .lock(&self.0.control)?
            .life
            .lane(i)
            .ok_or(Error::Admission)?
            .cursors();
        if cursors.0 == cursors.1 {
            return Ok(Progress::Waiting);
        }
        #[cfg(test)]
        self.0
            .before_model_lock
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let mut models = self.0.lock(&self.0.models)?;
        let pending = self
            .0
            .lock(&self.0.inbox)?
            .prepare_delivery(&models, i.symbol())
            .map_err(|_| Error::SharedStorage)?;
        let Some(pending) = pending else {
            return Ok(Progress::Waiting);
        };
        let seq = pending.candle().source_sequence;
        let slot = seq
            .checked_sub(self.0.bindings[&i].seed_len)
            .ok_or(Error::SharedStorage)?;
        // An MD append that did not pass its final native advance/readiness
        // barrier stays retained but cannot reach a model callback.
        {
            let control = self.0.lock(&self.0.control)?;
            if control.life.lane(i).ok_or(Error::Admission)?.cursors().0 < slot {
                return Ok(Progress::Waiting);
            }
        }
        self.0.model_guard(i)?;
        let applied = pending.apply(&mut models).map_err(|e| {
            if e.is::<ModelStepFailure>() {
                Error::Model
            } else {
                Error::SharedStorage
            }
        })?;
        self.0.model_guard(i)?;
        let receipt = self
            .0
            .lock(&self.0.inbox)?
            .acknowledge_observed(
                &models,
                applied,
                |_| self.ack_intent(i, slot).map_err(anyhow::Error::from),
                |phase| {
                    #[cfg(test)]
                    {
                        let probe = self.0.ack_probe.lock().unwrap().clone();
                        if let Some(probe) = probe {
                            probe(i, phase);
                        }
                    }
                    #[cfg(not(test))]
                    let _ = phase;
                },
            )
            .map_err(|e| {
                e.downcast_ref::<Error>()
                    .copied()
                    .unwrap_or(Error::SharedStorage)
            })?;
        // Drop DB/model locks before lifecycle publication or control-log IO.
        drop(models);
        let intent = self
            .0
            .lock(&self.0.inbox)?
            .ack_record(i.symbol(), seq)
            .map_err(|_| Error::SharedStorage)?
            .ok_or(Error::SharedStorage)?
            .intent;
        let outcome = self.ack_completed(i, slot, &intent)?;
        let ack = self
            .0
            .lock(&self.0.inbox)?
            .complete_ack(i.symbol(), seq, outcome)
            .map_err(|_| Error::SharedStorage)?;
        let acknowledged_at = ack
            .outcome
            .as_ref()
            .ok_or(Error::SharedStorage)?
            .completed
            .at_ms;
        self.0.event(
            "consumer_cursor_checked",
            json!({"instrument":i,"sequence":seq,"receipt":receipt,"ack":ack,
            "at_ms":acknowledged_at,"recorded_at_ms":crate::timing::now_ms(),"source_already_durable":true}),
        )?;
        if !ack.qualified() {
            return Ok(Progress::Incomplete);
        }
        Ok(Progress::Committed {
            sequence: seq,
            revision: receipt.revision,
            result_ids: receipt.result_ids,
        })
    }
    fn physical_gate(&self, i: ShadowInstrument) -> Result<super::super::ContinuityGate> {
        self.0
            .lock(&self.0.gates)?
            .get(&i)
            .cloned()
            .ok_or(Error::Continuity)
    }
    fn ack_intent(&self, i: ShadowInstrument, slot: u64) -> Result<AckIntent> {
        self.physical_gate(i)?.with_snapshot(|state| {
            let mut c = self.0.lock(&self.0.control)?;
            let now = self.0.time()?;
            if self.0.root.is_stopped() || c.stops[&i].is_stopped() {
                return Err(Error::Stopped);
            }
            let lane = c.life.lane_mut(i).ok_or(Error::Admission)?;
            lane.tick(now).map_err(|_| Error::Clock)?;
            if lane.model() == ModelState::Incomplete {
                return Err(Error::ModelDeadline);
            }
            if state.lost
                || state.failure.is_some()
                || state.generation != lane.generation()
                || lane.model() != ModelState::Ready
            {
                return Err(Error::Paused);
            }
            if lane.cursors().1 + 1 != slot || slot > lane.cursors().0 {
                return Err(Error::Admission);
            }
            let deadline = lane
                .next_model_deadline_ms()
                .ok_or(Error::Stopped)?
                .min(self.0.bindings[&i].deadline);
            if now.utc_ms >= deadline {
                return Err(Error::ModelDeadline);
            }
            Ok(AckIntent {
                epoch: AckEpoch {
                    generation: state.generation,
                    revision: state.revision,
                },
                started: AckPoint {
                    at_ms: now.utc_ms,
                    mono_ms: now.mono_ms,
                },
                deadline_ms: deadline,
            })
        })
    }
    fn ack_completed(
        &self,
        i: ShadowInstrument,
        slot: u64,
        intent: &AckIntent,
    ) -> Result<AckOutcome> {
        self.physical_gate(i)?.with_snapshot(|state| {
            let mut c = self.0.lock(&self.0.control)?;
            let now = self.0.time()?;
            let stopped = self.0.root.is_stopped() || c.stops[&i].is_stopped();
            let lane = c.life.lane_mut(i).ok_or(Error::Admission)?;
            let mut outcome = AckOutcome {
                status: AckStatus::Qualified,
                completed: AckPoint {
                    at_ms: now.utc_ms,
                    mono_ms: now.mono_ms,
                },
                observed_epoch: AckEpoch {
                    generation: state.generation,
                    revision: state.revision,
                },
                continuity_proven: !state.lost
                    && state.failure.is_none()
                    && state.generation == lane.generation()
                    && lane.model() == ModelState::Ready,
                stop_observed: stopped || lane.source() == lifecycle::SourceState::Stopped,
            };
            outcome.status = if !outcome.clocks_consistent(intent) {
                AckStatus::Clock
            } else if outcome.stop_observed {
                AckStatus::Stopped
            } else if now.utc_ms >= intent.deadline_ms {
                AckStatus::Late
            } else if !outcome.continuity_proven || outcome.observed_epoch != intent.epoch {
                AckStatus::ContinuityLost
            } else {
                AckStatus::Qualified
            };
            let qualified = outcome.status == AckStatus::Qualified;
            lane.reconcile_ack(slot, now, qualified).map_err(|e| {
                if e == lifecycle::Error::Clock {
                    self.0.root.stop();
                    Error::Clock
                } else {
                    Error::SharedStorage
                }
            })?;
            outcome.validate(intent).map_err(|_| Error::SharedStorage)?;
            Ok(outcome)
        })
    }
    pub fn snapshot(&self) -> Result<Value> {
        let result = self.snapshot_inner();
        if let Err(e @ (Error::SharedStorage | Error::Clock)) = result {
            if let Some(i) = self.0.bindings.keys().next() {
                self.0.source_error(*i, e);
            }
            return Err(e);
        }
        result
    }
    fn snapshot_inner(&self) -> Result<Value> {
        let mut states = Vec::new();
        {
            let mut control = self.0.lock(&self.0.control)?;
            for i in self.0.bindings.keys() {
                let now = self.0.time()?;
                let lane = control.life.lane_mut(*i).ok_or(Error::Admission)?;
                let tick = lane.tick(now);
                if tick == Err(lifecycle::Error::Clock) {
                    self.0.root.stop();
                    return Err(Error::Clock);
                }
                states.push(
                    json!({"instrument":i,"source":lane.source(),"model":lane.model(),
                    "slots":lane.cursors(),"generation":lane.generation()}),
                );
            }
        }
        let models = self
            .0
            .lock(&self.0.models)?
            .export()
            .map_err(|_| Error::SharedStorage)?;
        let inbox = self.0.lock(&self.0.inbox)?;
        let frontiers = self
            .0
            .bindings
            .keys()
            .map(|i| {
                let f = inbox
                    .frontiers(i.symbol())
                    .map_err(|_| Error::SharedStorage)?;
                Ok(json!({"instrument":i,"ingested":f.ingested,"consumed":f.consumed}))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(
            json!({"schema":"finam.shadow.separated.snapshot.v1","lanes":states,"frontiers":frontiers,"models":models,
            "full_session_qualified":false,"real_orders":false,"root_stopped":self.0.root.is_stopped()}),
        )
    }
}
