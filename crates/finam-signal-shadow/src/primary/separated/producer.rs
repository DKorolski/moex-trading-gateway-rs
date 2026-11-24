use super::*;
pub(crate) use crate::primary::additional_models::managed::Input;
use crate::{primary::ContinuityGate, session::SessionError};
use finam_shadow_models::local::contract::{Candle, Construction, Ohlcv, Purpose};

pub(crate) use crate::session::SourcePublication as Publication;
pub(crate) struct Producer {
    pub(super) shared: Arc<Shared>,
    pub(super) instrument: ShadowInstrument,
    pub(super) stop: StopHandle,
    pub(super) gate: Option<ContinuityGate>,
    pub(super) finished: bool,
}
impl Producer {
    pub(crate) fn recovery(&self) -> super::Recovery {
        super::Recovery {
            shared: self.shared.clone(),
            instrument: self.instrument,
        }
    }
    pub(crate) fn recovery_ready(
        &self,
        p: &PrimaryProcessor,
        receipt: &super::super::ResolvedRecovery,
    ) -> std::result::Result<(), SessionError> {
        self.fail(self.recovery().revalidated(p, receipt))
    }
    pub(crate) fn binding(&self) -> (&str, i64, &super::super::PrimaryPolicy) {
        let b = &self.shared.bindings[&self.instrument];
        (&b.config, b.first, &b.policy)
    }
    pub(crate) fn settings(&self) -> (RuntimeSettings, StopHandle) {
        let b = &self.shared.bindings[&self.instrument];
        (
            RuntimeSettings {
                config_sha256: b.config.clone(),
                deadline_ms: b.deadline,
                clock_uncertainty_ms: b.uncertainty_ms,
                stop_timeout_ms: b.stop_timeout_ms,
                policy: b.policy.clone(),
            },
            self.stop.clone(),
        )
    }
    fn guard(&self) -> Result<()> {
        if self.shared.root.is_stopped()
            || self.stop.is_stopped()
            || self.finished
            || crate::timing::now_ms() >= self.shared.bindings[&self.instrument].deadline
        {
            return Err(Error::Stopped);
        }
        Ok(())
    }
    fn fail<T>(&self, r: Result<T>) -> std::result::Result<T, SessionError> {
        if let Err(e) = &r {
            self.shared.source_error(self.instrument, *e);
        }
        r.map_err(|e| match e {
            Error::Admission => SessionError::Input,
            Error::Clock | Error::ModelDeadline => SessionError::Timing,
            _ => SessionError::Evidence,
        })
    }
    pub(crate) fn event(&self, event: Value) -> std::result::Result<(), SessionError> {
        let result = self.fail(self.shared.event(
            "transport",
            json!({"instrument":self.instrument,"event":event,
            "at_ms":crate::timing::now_ms()}),
        ));
        #[cfg(test)]
        if result.is_ok() {
            let probe = self.shared.transport_probe.lock().unwrap().clone();
            if let Some(probe) = probe {
                probe(self.instrument, &event);
            }
        }
        result
    }
    pub(crate) fn reference(
        &self,
        s: &broker_finam::sparse_m10::AdmittedClosedM1Snapshot,
    ) -> std::result::Result<(), SessionError> {
        let r = if s.instrument() != self.instrument {
            Err(Error::Admission)
        } else {
            self.shared.event(
                "snapshot",
                json!({"instrument":self.instrument,"sha256":s.sha256(),"evidence":s.evidence(),
            "at_ms":crate::timing::now_ms()}),
            )
        };
        self.fail(r)
    }
    pub(crate) fn bind_gate(&mut self, gate: ContinuityGate) {
        match self.shared.gates.lock() {
            Ok(mut gates) => {
                gates.insert(self.instrument, gate.clone());
                self.gate = Some(gate);
            }
            Err(_) => self
                .shared
                .source_error(self.instrument, Error::SharedStorage),
        }
    }
    pub(crate) fn subscribed(
        &self,
        sub: &crate::socket::primary::Subscription,
    ) -> std::result::Result<(), SessionError> {
        let r = (|| {
            if sub.instrument() != self.instrument {
                return Err(Error::Admission);
            }
            if sub.generation() == 1
                && crate::timing::now_ms()
                    > self.shared.bindings[&self.instrument].metadata_valid_until_ms
            {
                return Err(Error::Admission);
            }
            let mut c = self.shared.lock(&self.shared.control)?;
            let now = self.shared.time()?;
            c.life
                .lane_mut(self.instrument)
                .ok_or(Error::Admission)?
                .subscribed(sub.generation(), now)
                .map_err(|e| {
                    if e == lifecycle::Error::Clock {
                        Error::Clock
                    } else {
                        Error::Admission
                    }
                })
        })();
        self.fail(r)
    }
    pub(crate) fn pause(&self, data_only: bool) -> std::result::Result<(), SessionError> {
        let r = (|| {
            let mut c = self.shared.lock(&self.shared.control)?;
            let now = self.shared.time()?;
            let r = if data_only {
                c.life
                    .lane_mut(self.instrument)
                    .ok_or(Error::Admission)?
                    .data_unproven(now)
            } else {
                c.life
                    .fault(self.instrument, lifecycle::Fault::Transport, now)
                    .map(|_| ())
            };
            r.map_err(|e| {
                if e == lifecycle::Error::Clock {
                    Error::Clock
                } else {
                    Error::Continuity
                }
            })?;
            Ok(())
        })();
        self.fail(r)
    }
    pub(crate) fn finish(&mut self, reason: &str) -> std::result::Result<(), SessionError> {
        let r = (|| {
            if self.finished {
                return Err(Error::Stopped);
            }
            self.shared.event(
                "source_finished",
                json!({"instrument":self.instrument,"reason":reason,
                "model_result_attested":false,"at_ms":crate::timing::now_ms()}),
            )?;
            let mut c = self.shared.lock(&self.shared.control)?;
            c.finished.insert(self.instrument, true);
            c.life
                .lane_mut(self.instrument)
                .ok_or(Error::Admission)?
                .stop();
            self.finished = true;
            Ok(())
        })();
        self.fail(r)
    }
    pub(crate) fn consume(
        &mut self,
        p: &mut PrimaryProcessor,
        input: Input<'_>,
    ) -> std::result::Result<Publication, SessionError> {
        let result = (|| {
            self.guard()?;
            let live = matches!(input, Input::Canonical(_));
            let continuity = || -> Result<()> {
                if self.gate.as_ref().map_or(true, |g| live && !g.healthy()) {
                    Err(Error::Continuity)
                } else {
                    Ok(())
                }
            };
            continuity()?;
            let b = &self.shared.bindings[&self.instrument];
            if p.source_instrument() != self.instrument || p.config_sha256() != b.config {
                return Err(Error::Admission);
            }
            input.validate(p).map_err(|_| Error::Admission)?;
            let projection = input.projection();
            let source_sha256 = projection.provenance().map_err(|_| Error::Admission)?.0;
            let candle = project(
                &self.shared.manifest,
                self.instrument,
                &b.policy,
                projection,
            )?;
            if let Input::Rest(_, s) = &input {
                if s.instrument() != self.instrument {
                    return Err(Error::Admission);
                }
                self.shared.event(
                    "snapshot",
                    json!({"instrument":self.instrument,"sha256":s.sha256(),"evidence":s.evidence(),
                    "at_ms":crate::timing::now_ms()}),
                )?;
            }
            let label_ms = candle.start_ms;
            let slot = candle.source_sequence - b.seed_len;
            self.shared.event(
                "md_publication_intent",
                json!({"instrument":self.instrument,"candle":candle,
                "source_sha256":source_sha256,"at_ms":crate::timing::now_ms()}),
            )?;
            self.guard()?;
            continuity()?;
            input.validate(p).map_err(|_| Error::Admission)?;
            // NO model mutex or numerical computation in the producer.
            let read = self
                .shared
                .lock(&self.shared.inbox)?
                .append_declared(candle.clone())
                .map_err(|_| Error::SharedStorage)?;
            if read != candle {
                return Err(Error::SharedStorage);
            }
            self.shared.event("md_checked_readback", json!({"instrument":self.instrument,"sequence":candle.source_sequence,
                "input_sha256":candle.sha256().map_err(|_| Error::SharedStorage)?,"model_applied":false,
                "at_ms":crate::timing::now_ms()}))?;
            let generation = p.generation();
            let advance = || -> Result<i64> {
                self.guard()?;
                input.validate(p).map_err(|_| Error::Admission)?;
                let now = crate::timing::now_ms();
                input.advance(p, now).map_err(|_| Error::Admission)?;
                Ok(now)
            };
            // Only native in-memory advance is inside the physical fence.
            let committed_at_ms = if live {
                self.gate
                    .as_ref()
                    .ok_or(Error::Continuity)?
                    .with_healthy(generation, advance)
                    .ok_or(Error::Continuity)??
            } else {
                advance()?
            };
            self.shared.event(
                    "md_source_advanced",
                    json!({"instrument":self.instrument,
                    "sequence":candle.source_sequence,"slot":slot,"source_sha256":source_sha256,
                    "at_ms":committed_at_ms,"recorded_at_ms":crate::timing::now_ms(),"generation":p.generation()}),
                )?;
            let publish = |healthy: bool| -> Result<()> {
                let mut c = self.shared.lock(&self.shared.control)?;
                let time = self.shared.time()?;
                let lane = c.life.lane_mut(self.instrument).ok_or(Error::Admission)?;
                let r = lane.reconcile_source(
                    p.generation(),
                    slot,
                    time,
                    live && healthy && !self.shared.root.is_stopped() && !self.stop.is_stopped(),
                );
                r.map_err(|e| {
                    if e == lifecycle::Error::Clock {
                        Error::Clock
                    } else {
                        Error::Continuity
                    }
                })?;
                Ok(())
            };
            if live {
                match self
                    .gate
                    .as_ref()
                    .ok_or(Error::Continuity)?
                    .with_healthy(generation, || publish(true))
                {
                    Some(result) => result?,
                    None => publish(false)?,
                }
            } else {
                publish(false)?;
            }
            Ok(Publication {
                label_ms,
                source_sha256,
                committed_at_ms,
            })
        })();
        self.fail(result)
    }
}
fn project(
    m: &Manifest,
    i: ShadowInstrument,
    policy: &super::super::PrimaryPolicy,
    projection: super::super::models_bridge::Projection<'_>,
) -> Result<Candle> {
    let r = projection.receipt();
    if r.policy_sha256 != policy.fingerprint().map_err(|_| Error::Admission)? {
        return Err(Error::Admission);
    }
    let seed = m
        .seeds
        .iter()
        .find(|s| s.binding.instrument == i.symbol())
        .ok_or(Error::Admission)?;
    let offset = r
        .label_ms
        .checked_sub(m.freeze_at_ms)
        .ok_or(Error::Admission)?;
    if !(0..101 * 600_000).contains(&offset) || offset % 600_000 != 0 {
        return Err(Error::Admission);
    }
    let aggregate = broker_core::canonical_m1::aggregate_m1_window(
        &i.instrument(),
        chrono::DateTime::from_timestamp_millis(r.label_ms).ok_or(Error::Admission)?,
        &r.actual_m1,
    )
    .map_err(|_| Error::Admission)?;
    let mut expected = super::super::cache::runtime_bar(&aggregate.provisional_bar)
        .map_err(|_| Error::Admission)?;
    if !matches!(
        projection,
        super::super::models_bridge::Projection::Canonical(_)
    ) {
        expected.origin = broker_core::HybridRuntimeBarOrigin::Replay;
    }
    if expected != *projection.bar() || aggregate.minute_bitmap != r.minute_bitmap {
        return Err(Error::Admission);
    }
    let (sha, rest, recovery, raw) = projection.provenance().map_err(|_| Error::Admission)?;
    let provenance = json!({"schema":"finam.shadow.separated.native-projection.v1","canonical_receipt":r,
        "implementation_sha256":super::implementation_sha256().map_err(|_| Error::Admission)?,
        "source_receipt_sha256":sha,"source_receipt_json":raw,"rest_evidence":rest,"recovery_receipt":recovery,
        "clock_basis":"declared_numerical_availability_not_physical_durability","order_emission_allowed":false});
    let b = aggregate.provisional_bar;
    Ok(Candle {
        instrument: i.symbol().into(),
        source_sequence: seed.history.len() as u64 + (offset / 600_000) as u64 + 1,
        provider_id: i.venue_symbol().into(),
        binding_sha256: seed.binding.sha256().map_err(|_| Error::Admission)?,
        start_ms: r.label_ms,
        end_ms: r.close_ms,
        received_ms: r
            .proof_received_at_ms
            .or(r.boundary_received_at_ms)
            .ok_or(Error::Admission)?,
        durable_ms: r.canonical_ready_at_ms,
        source_processed_ms: r.canonical_ready_at_ms,
        purpose: Purpose::Model,
        data: Ohlcv {
            open: b.open.to_string(),
            high: b.high.to_string(),
            low: b.low.to_string(),
            close: b.close.to_string(),
            volume: b.volume.to_string(),
        },
        construction: Construction::DeclaredCanonicalProjectionV1 {
            provenance_sha256: crate::seed::digest(
                &serde_json::to_vec(&provenance).map_err(|_| Error::Admission)?,
            ),
            provenance,
        },
    })
}
