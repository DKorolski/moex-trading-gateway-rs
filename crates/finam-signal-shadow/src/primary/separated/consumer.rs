use super::*;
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
            .acknowledge(&models, applied, |_| {
                self.0.model_guard(i).map_err(anyhow::Error::from)
            })
            .map_err(|e| {
                e.downcast_ref::<Error>()
                    .copied()
                    .unwrap_or(Error::SharedStorage)
            })?;
        // Drop DB/model locks before lifecycle publication or control-log IO.
        drop(models);
        let acknowledged_at = {
            let mut control = self.0.lock(&self.0.control)?;
            let now = self.0.time()?;
            control
                .life
                .lane_mut(i)
                .ok_or(Error::Admission)?
                .model_progress(slot, now)
                .map_err(|e| {
                    if e == lifecycle::Error::Clock {
                        Error::Clock
                    } else {
                        Error::ModelDeadline
                    }
                })?;
            now.utc_ms
        };
        self.0.event(
            "consumer_cursor_checked",
            json!({"instrument":i,"sequence":seq,"receipt":receipt,
            "at_ms":acknowledged_at,"recorded_at_ms":crate::timing::now_ms(),"source_already_durable":true}),
        )?;
        Ok(Progress::Committed {
            sequence: seq,
            revision: receipt.revision,
            result_ids: receipt.result_ids,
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
