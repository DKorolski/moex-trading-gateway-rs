//! Shared MD/model lifecycle policy, not an operational runner or admission.
//! Network adapters must supply checked subscription/prefix receipts. Quiet
//! subscribed time is not physical outage time. No numerical state is owned
//! or reset here; durable cursor/result handling belongs to the inbox/journal.
use broker_finam::ShadowInstrument;
use serde::Serialize;
use std::collections::BTreeMap;

pub const RECOVERY_CEILING_MS: u64 = 600_000;
pub const PING_MS: u64 = 30_000;
pub const PONG_TIMEOUT_MS: u64 = 15_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Time {
    pub utc_ms: i64,
    /// Milliseconds since an arbitrary, fixed monotonic origin.
    pub mono_ms: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum SourceState {
    Recovering,
    SubscribedDataUnproven,
    Ready,
    Held,
    Stopped,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum ModelState {
    Ready,
    PausedRecovery,
    Incomplete,
    Complete,
    Stopped,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Transport,
    AuthExpiredOrUnavailable,
    Model,
    SourceIntegrity,
    SharedWriterIntegrity,
    AccountIdentity,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Instrument,
    Group,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Binding,
    Clock,
    Terminal,
    ModelDeadline,
    RecoveryCeiling,
}
/// Initial profile only; jitter is scheduling entropy, not cryptography.
/// The adapter supplies entropy; retries remain bounded even at u64::MAX.
pub fn retry_delay_ms(attempt: u64, entropy: u64) -> u64 {
    let base = 1_000_u64
        .saturating_mul(1_u64 << attempt.min(5))
        .min(30_000);
    let permille = 800 + entropy % 401;
    (base * permille / 1_000).min(30_000)
}

#[derive(Debug)]
pub struct Lane {
    instrument: ShadowInstrument,
    source: SourceState,
    model: ModelState,
    generation: u64,
    producer_cursor: u64,
    consumer_cursor: u64,
    next: usize,
    model_deadlines: Vec<i64>,
    eod_ms: i64,
    origin: Time,
    clock: Time,
    recovery_spent_ms: u64,
    recovering_since: Option<u64>,
    retry_ordinal: u64,
}
impl Lane {
    /// Cursors are absolute model-day slots here (0..101), not history seqs.
    /// A caller must restore them from independently checked durable stores.
    /// This policy constructor does NOT itself authorize restart/adoption.
    pub fn new(
        instrument: ShadowInstrument,
        generation: u64,
        producer_cursor: u64,
        consumer_cursor: u64,
        model_deadlines: Vec<i64>,
        eod_ms: i64,
        now: Time,
    ) -> Result<Self, Error> {
        if (generation == 0 && producer_cursor != 0)
            || model_deadlines.is_empty()
            || model_deadlines.len() > 101
            || model_deadlines.windows(2).any(|w| w[0] >= w[1])
            || *model_deadlines.last().unwrap() > eod_ms
            || consumer_cursor > producer_cursor
            || producer_cursor > model_deadlines.len() as u64
            || now.utc_ms >= eod_ms
        {
            return Err(Error::Binding);
        }
        let mut lane = Self {
            instrument,
            source: SourceState::Recovering,
            model: ModelState::PausedRecovery,
            generation,
            producer_cursor,
            consumer_cursor,
            next: consumer_cursor as usize,
            model_deadlines,
            eod_ms,
            origin: now,
            clock: now,
            recovery_spent_ms: 0,
            recovering_since: Some(now.mono_ms),
            retry_ordinal: 0,
        };
        lane.check_model_deadline(now);
        Ok(lane)
    }
    pub fn source(&self) -> SourceState {
        self.source
    }
    pub fn instrument(&self) -> ShadowInstrument {
        self.instrument
    }
    pub fn model(&self) -> ModelState {
        self.model
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn next_model_deadline_ms(&self) -> Option<i64> {
        self.model_deadlines.get(self.next).copied()
    }
    pub fn physical_remaining_ms(&mut self, now: Time) -> Result<Option<u64>, Error> {
        self.tick(now)?;
        if matches!(self.source, SourceState::Held | SourceState::Stopped) {
            return Err(Error::Terminal);
        }
        Ok(self.recovering_since.map(|start| {
            RECOVERY_CEILING_MS
                .saturating_sub(self.recovery_spent_ms.saturating_add(now.mono_ms - start))
        }))
    }
    /// Caller must prove the CURRENT physical DATA owner and the exact durable
    /// existing prefix. This is not new canonical progress and cannot reset a
    /// flapping budget. An expired model stays INCOMPLETE.
    pub(crate) fn prefix_revalidated(
        &mut self,
        generation: u64,
        cursor: u64,
        now: Time,
    ) -> Result<(), Error> {
        self.tick(now)?;
        if generation != self.generation
            || cursor != self.producer_cursor
            || !matches!(
                self.source,
                SourceState::SubscribedDataUnproven | SourceState::Ready
            )
        {
            return Err(Error::Binding);
        }
        self.source = SourceState::Ready;
        if self.model == ModelState::PausedRecovery {
            self.model = ModelState::Ready;
        }
        Ok(())
    }
    pub fn cursors(&self) -> (u64, u64) {
        (self.producer_cursor, self.consumer_cursor)
    }
    fn check_clock(&mut self, now: Time) -> Result<(), Error> {
        let wall = i128::from(now.utc_ms) - i128::from(self.origin.utc_ms);
        let Some(mono) = now.mono_ms.checked_sub(self.origin.mono_ms) else {
            return Err(Error::Clock);
        };
        if now.utc_ms < self.clock.utc_ms
            || now.mono_ms < self.clock.mono_ms
            || (wall - i128::from(mono)).unsigned_abs() > 100
        {
            return Err(Error::Clock);
        }
        self.clock = now;
        Ok(())
    }
    fn check_model_deadline(&mut self, now: Time) {
        if matches!(self.model, ModelState::Ready | ModelState::PausedRecovery) {
            if self.next == self.model_deadlines.len() {
                self.model = ModelState::Complete;
            } else if now.utc_ms >= self.model_deadlines[self.next] {
                self.model = ModelState::Incomplete;
            }
        }
    }
    pub fn tick(&mut self, now: Time) -> Result<(), Error> {
        self.check_clock(now)?;
        self.check_model_deadline(now);
        if now.utc_ms >= self.eod_ms {
            self.source = SourceState::Stopped;
            self.recovering_since = None;
            return Ok(());
        }
        if self.recovering_since.is_some_and(|start| {
            self.recovery_spent_ms.saturating_add(now.mono_ms - start) >= RECOVERY_CEILING_MS
        }) {
            self.source = SourceState::Held;
            self.recovering_since = None;
            if !matches!(self.model, ModelState::Complete | ModelState::Stopped) {
                self.model = ModelState::Incomplete;
            }
            return Err(Error::RecoveryCeiling);
        }
        Ok(())
    }
    pub fn fault(&mut self, fault: Fault, now: Time) -> Result<Scope, Error> {
        if fault == Fault::Model {
            self.model_incomplete(now)?;
            return Ok(Scope::Instrument);
        }
        if matches!(fault, Fault::SharedWriterIntegrity | Fault::AccountIdentity) {
            // Shared corruption outranks an expired local recovery budget.
            self.check_clock(now)?;
            return Ok(Scope::Group);
        }
        self.tick(now)?;
        if matches!(self.source, SourceState::Held | SourceState::Stopped) {
            return Err(Error::Terminal);
        }
        match fault {
            Fault::Transport | Fault::AuthExpiredOrUnavailable => {
                self.source = SourceState::Recovering;
                self.recovering_since.get_or_insert(now.mono_ms);
                if self.model == ModelState::Ready {
                    self.model = ModelState::PausedRecovery;
                }
            }
            Fault::Model => self.model = ModelState::Incomplete,
            Fault::SourceIntegrity => {
                self.source = SourceState::Held;
                self.recovering_since = None;
                if self.model != ModelState::Complete {
                    self.model = ModelState::Incomplete;
                }
            }
            Fault::SharedWriterIntegrity | Fault::AccountIdentity => unreachable!(),
        }
        Ok(Scope::Instrument)
    }
    /// A terminal model result never resets a source budget or resurrects a
    /// stopped source. Its clock is checked independently of physical retries.
    pub fn model_incomplete(&mut self, now: Time) -> Result<(), Error> {
        self.check_clock(now)?;
        if self.model != ModelState::Complete {
            self.model = ModelState::Incomplete;
        }
        Ok(())
    }
    /// A data-only continuity pause is not a physical reconnect and must not
    /// start/restart a transport outage clock on a still subscribed socket.
    pub fn data_unproven(&mut self, now: Time) -> Result<(), Error> {
        self.tick(now)?;
        if matches!(self.source, SourceState::Held | SourceState::Stopped) {
            return Err(Error::Terminal);
        }
        if self.source == SourceState::Ready {
            self.source = SourceState::SubscribedDataUnproven;
        }
        if self.model == ModelState::Ready {
            self.model = ModelState::PausedRecovery;
        }
        Ok(())
    }
    /// Call only after actual handshake and SUBSCRIBE send. No provider ACK
    /// is invented. This ends physical retry time, not the canonical latch.
    pub fn subscribed(&mut self, generation: u64, now: Time) -> Result<(), Error> {
        self.tick(now)?;
        if self.source != SourceState::Recovering || generation <= self.generation {
            return Err(Error::Binding);
        }
        let since = self.recovering_since.take().ok_or(Error::Binding)?;
        self.recovery_spent_ms = self.recovery_spent_ms.saturating_add(now.mono_ms - since);
        self.generation = generation;
        self.source = SourceState::SubscribedDataUnproven;
        Ok(())
    }
    /// A physical retry has no lifetime ordinal cap. Quiet waiting must not
    /// call this method or spend physical retry budget.
    pub fn retry_delay(&mut self, now: Time, entropy: u64) -> Result<u64, Error> {
        self.tick(now)?;
        if self.source != SourceState::Recovering {
            return Err(Error::Binding);
        }
        let delay = retry_delay_ms(self.retry_ordinal, entropy);
        self.retry_ordinal = self.retry_ordinal.saturating_add(1);
        Ok(delay)
    }
    /// Adapter-only contract: durable canonical append + exact readback of
    /// this next slot, current subscription/prefix and original clocks. A pong
    /// or snapshot alone cannot call this transition. LIVE admission remains
    /// independently required before a model callback.
    pub fn canonical_progress(
        &mut self,
        generation: u64,
        slot: u64,
        now: Time,
    ) -> Result<(), Error> {
        self.prefix_progress(generation, slot, now, true)
    }
    /// A durable historical prefix is useful MD progress, not proof of new
    /// DATA or permission to resume a paused/expired model.
    pub fn canonical_history_progress(
        &mut self,
        generation: u64,
        slot: u64,
        now: Time,
    ) -> Result<(), Error> {
        self.prefix_progress(generation, slot, now, false)
    }
    fn prefix_progress(
        &mut self,
        generation: u64,
        slot: u64,
        now: Time,
        live: bool,
    ) -> Result<(), Error> {
        self.tick(now)?;
        if !matches!(
            self.source,
            SourceState::SubscribedDataUnproven | SourceState::Ready
        ) || generation != self.generation
            || slot != self.producer_cursor + 1
            || slot > self.model_deadlines.len() as u64
        {
            return Err(Error::Binding);
        }
        self.producer_cursor = slot;
        if !live {
            return Ok(());
        }
        self.source = SourceState::Ready;
        self.recovery_spent_ms = 0;
        self.retry_ordinal = 0;
        if self.model == ModelState::PausedRecovery {
            self.model = ModelState::Ready;
        }
        Ok(())
    }
    /// Reflect an already validated model result/readback; this policy does
    /// not execute kernels, issue ACKs or persist a cursor on its own.
    pub fn model_progress(&mut self, slot: u64, now: Time) -> Result<(), Error> {
        self.tick(now)?;
        if self.model == ModelState::Incomplete {
            return Err(Error::ModelDeadline);
        }
        if self.model != ModelState::Ready
            || slot != self.consumer_cursor + 1
            || slot > self.producer_cursor
        {
            return Err(Error::Binding);
        }
        self.consumer_cursor = slot;
        self.next += 1;
        self.check_model_deadline(now);
        Ok(())
    }
    /// Reflect an already durable native source fact AFTER its log IO.
    /// A fault/STOP during that IO cannot erase the fact or create readiness.
    pub(crate) fn reconcile_source(
        &mut self,
        generation: u64,
        slot: u64,
        now: Time,
        healthy: bool,
    ) -> Result<(), Error> {
        self.check_clock(now)?;
        if generation != self.generation
            || slot != self.producer_cursor + 1
            || slot > self.model_deadlines.len() as u64
        {
            return Err(Error::Binding);
        }
        self.producer_cursor = slot;
        if now.utc_ms >= self.eod_ms {
            self.stop();
        } else if matches!(
            self.source,
            SourceState::Ready | SourceState::SubscribedDataUnproven
        ) {
            if healthy {
                self.source = SourceState::Ready;
                self.recovery_spent_ms = 0;
                self.retry_ordinal = 0;
                if self.model == ModelState::PausedRecovery {
                    self.model = ModelState::Ready;
                }
            } else {
                self.source = SourceState::SubscribedDataUnproven;
                if self.model == ModelState::Ready {
                    self.model = ModelState::PausedRecovery;
                }
            }
        }
        self.check_model_deadline(now);
        Ok(())
    }
    /// The durable ACK is authoritative. Qualified ACKs linearize here under
    /// a short native epoch fence; terminal ACKs advance only the durable cursor.
    /// This is NOT a second admission check that can undo a persisted ACK.
    pub(crate) fn reconcile_ack(
        &mut self,
        slot: u64,
        now: Time,
        qualified: bool,
    ) -> Result<(), Error> {
        if slot > 0 && slot == self.consumer_cursor {
            self.check_clock(now)?;
            self.check_model_deadline(now);
            return Ok(());
        }
        if slot != self.consumer_cursor + 1 || slot > self.producer_cursor {
            return Err(Error::Binding);
        }
        self.consumer_cursor = slot;
        self.next = slot as usize;
        if let Err(e) = self.check_clock(now) {
            self.model = ModelState::Incomplete;
            return Err(e);
        }
        if !qualified {
            self.model = ModelState::Incomplete;
        }
        self.check_model_deadline(now);
        Ok(())
    }
    pub fn stop(&mut self) {
        self.source = SourceState::Stopped;
        self.recovering_since = None;
        if !matches!(self.model, ModelState::Complete | ModelState::Incomplete) {
            self.model = ModelState::Stopped;
        }
    }
}
/// No shared per-lane StopHandle. Only explicit group-class faults fan out.
pub struct Supervisor {
    lanes: BTreeMap<ShadowInstrument, Lane>,
}
impl Supervisor {
    pub fn new(lanes: Vec<Lane>) -> Result<Self, Error> {
        let count = lanes.len();
        let lanes: BTreeMap<_, _> = lanes.into_iter().map(|l| (l.instrument, l)).collect();
        if count == 0 || lanes.len() != count {
            return Err(Error::Binding);
        }
        Ok(Self { lanes })
    }
    pub fn lane(&self, i: ShadowInstrument) -> Option<&Lane> {
        self.lanes.get(&i)
    }
    pub fn lane_mut(&mut self, i: ShadowInstrument) -> Option<&mut Lane> {
        self.lanes.get_mut(&i)
    }
    pub fn fault(&mut self, i: ShadowInstrument, fault: Fault, now: Time) -> Result<Scope, Error> {
        let result = self
            .lanes
            .get_mut(&i)
            .ok_or(Error::Binding)?
            .fault(fault, now);
        if result == Ok(Scope::Group) || result == Err(Error::Clock) {
            self.stop();
        }
        result
    }
    pub fn stop(&mut self) {
        for lane in self.lanes.values_mut() {
            lane.stop();
        }
    }
}

#[cfg(test)]
mod tests;
