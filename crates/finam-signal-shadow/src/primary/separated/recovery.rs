//! Private authority shared by the serial network engine and MD lifecycle.
//! It does not grant a callback, deserialize admission, or reset model state.
use super::*;
use finam_shadow_models::local::contract::{Candle, Construction, Ohlcv};

// A matching digest POINTER is not enough. Bind the exact original receipt
// bytes to native memory, then independently cross-check the stored OHLCV and
// availability clocks against that receipt. No JSON creates native authority.
pub(super) fn checked_prefix_projection(candle: &Candle, expected: &str) -> Result<()> {
    let Construction::DeclaredCanonicalProjectionV1 { provenance, .. } = &candle.construction
    else {
        return Err(Error::SharedStorage);
    };
    let raw = provenance["source_receipt_json"]
        .as_str()
        .ok_or(Error::SharedStorage)?;
    if raw.len() > finam_shadow_models::local::contract::MAX_EVENT_BYTES
        || crate::seed::digest(raw.as_bytes()) != expected
        || provenance["source_receipt_sha256"] != expected
    {
        return Err(Error::SharedStorage);
    }
    let receipt: Value = serde_json::from_str(raw).map_err(|_| Error::SharedStorage)?;
    let canonical = &provenance["canonical_receipt"];
    let structured = if provenance["recovery_receipt"].is_null() {
        canonical
    } else {
        &provenance["recovery_receipt"]
    };
    let keys = [
        "config_sha256",
        "policy_sha256",
        "origin",
        "reason",
        "label_ms",
        "close_ms",
        "generation",
        "subscribed_at_ms",
        "last_component_received_at_ms",
        "boundary_received_at_ms",
        "proof_received_at_ms",
        "rest_snapshot_sha256",
        "canonical_ready_at_ms",
        "minute_bitmap",
        "canonical_digest",
        "actual_m1",
        "source_frame_sha256",
    ];
    if structured != &receipt
        || canonical.as_object().map_or(true, |fields| {
            fields.len() != keys.len()
                || keys
                    .iter()
                    .any(|key| fields.get(*key).is_none() || fields.get(*key) != receipt.get(*key))
        })
    {
        return Err(Error::SharedStorage);
    }
    let label = receipt["label_ms"].as_i64().ok_or(Error::SharedStorage)?;
    let bars: Vec<broker_core::event::Bar> =
        serde_json::from_value(receipt["actual_m1"].clone()).map_err(|_| Error::SharedStorage)?;
    let aggregate = broker_core::canonical_m1::aggregate_m1_window(
        &candle_instrument(candle)?.instrument(),
        chrono::DateTime::from_timestamp_millis(label).ok_or(Error::SharedStorage)?,
        &bars,
    )
    .map_err(|_| Error::SharedStorage)?;
    let b = aggregate.provisional_bar;
    let data = Ohlcv {
        open: b.open.to_string(),
        high: b.high.to_string(),
        low: b.low.to_string(),
        close: b.close.to_string(),
        volume: b.volume.to_string(),
    };
    if data != candle.data
        || candle.start_ms != label
        || receipt["close_ms"].as_i64() != Some(candle.end_ms)
        || receipt["minute_bitmap"].as_u64() != Some(u64::from(aggregate.minute_bitmap))
        || receipt["proof_received_at_ms"]
            .as_i64()
            .or_else(|| receipt["boundary_received_at_ms"].as_i64())
            != Some(candle.received_ms)
        || receipt["canonical_ready_at_ms"].as_i64() != Some(candle.durable_ms)
        || candle.durable_ms != candle.source_processed_ms
    {
        return Err(Error::SharedStorage);
    }
    Ok(())
}
fn candle_instrument(c: &Candle) -> Result<ShadowInstrument> {
    match c.instrument.as_str() {
        "IMOEXF" => Ok(ShadowInstrument::Imoexf),
        "USDRUBF" => Ok(ShadowInstrument::Usdrubf),
        "RIZ6" => Ok(ShadowInstrument::Riz6),
        _ => Err(Error::SharedStorage),
    }
}
#[derive(Clone)]
pub(crate) struct Recovery {
    pub(super) shared: Arc<Shared>,
    pub(super) instrument: ShadowInstrument,
}
#[derive(Clone, Debug, Serialize)]
pub struct RecoveryView {
    pub source: lifecycle::SourceState,
    pub model: ModelState,
    pub physical_remaining_ms: Option<u64>,
    pub model_deadline_ms: Option<i64>,
    pub data_deadline_ms: i64,
}
impl Recovery {
    pub(crate) fn view(&self) -> Result<RecoveryView> {
        if self.shared.root.is_stopped() {
            return Err(Error::Stopped);
        }
        let mut c = self.shared.lock(&self.shared.control)?;
        if c.stops[&self.instrument].is_stopped() {
            return Err(Error::Stopped);
        }
        let now = self.shared.time()?;
        let lane = c.life.lane_mut(self.instrument).ok_or(Error::Admission)?;
        let physical_remaining_ms = lane.physical_remaining_ms(now).map_err(|e| {
            if e == lifecycle::Error::Clock {
                Error::Clock
            } else {
                Error::Continuity
            }
        })?;
        Ok(RecoveryView {
            source: lane.source(),
            model: lane.model(),
            physical_remaining_ms,
            model_deadline_ms: lane.next_model_deadline_ms(),
            data_deadline_ms: self.shared.bindings[&self.instrument].deadline,
        })
    }
    pub(crate) fn physical_fault(&self) -> Result<()> {
        let mut c = self.shared.lock(&self.shared.control)?;
        let now = self.shared.time()?;
        c.life
            .fault(self.instrument, lifecycle::Fault::Transport, now)
            .map_err(|e| {
                if e == lifecycle::Error::Clock {
                    Error::Clock
                } else {
                    Error::Continuity
                }
            })?;
        Ok(())
    }
    pub(crate) fn retry_delay(&self, entropy: u64) -> Result<u64> {
        let mut c = self.shared.lock(&self.shared.control)?;
        let now = self.shared.time()?;
        c.life
            .lane_mut(self.instrument)
            .ok_or(Error::Admission)?
            .retry_delay(now, entropy)
            .map_err(|e| {
                if e == lifecycle::Error::Clock {
                    Error::Clock
                } else {
                    Error::Continuity
                }
            })
    }
    pub(crate) fn revalidated(
        &self,
        p: &PrimaryProcessor,
        receipt: &super::super::ResolvedRecovery,
    ) -> Result<()> {
        if !p.accepts_resolution(receipt)
            || p.source_instrument() != self.instrument
            || p.config_sha256() != self.shared.bindings[&self.instrument].config
        {
            return Err(Error::Admission);
        }
        let cursor = p.counters().committed;
        if cursor > 101 {
            return Err(Error::SharedStorage);
        }
        {
            let inbox = self.shared.lock(&self.shared.inbox)?;
            let b = &self.shared.bindings[&self.instrument];
            let f = inbox
                .frontiers(self.instrument.symbol())
                .map_err(|_| Error::SharedStorage)?;
            if f.ingested != b.seed_len + cursor {
                return Err(Error::SharedStorage);
            }
            for slot in 0..cursor {
                let candle = inbox
                    .read(self.instrument.symbol(), b.seed_len + slot + 1)
                    .map_err(|_| Error::SharedStorage)?
                    .ok_or(Error::SharedStorage)?;
                let label = b.first + slot as i64 * 600_000;
                if candle.start_ms != label {
                    return Err(Error::SharedStorage);
                }
                checked_prefix_projection(
                    &candle,
                    p.committed_source_hash(label).ok_or(Error::SharedStorage)?,
                )?;
            }
        }
        // The writer calls only after the physical continuity gate and opaque
        // resolution have been checked. No DB lock is held across this update.
        let gate = self
            .shared
            .lock(&self.shared.gates)?
            .get(&self.instrument)
            .cloned()
            .ok_or(Error::Continuity)?;
        gate.with_healthy(p.generation(), || {
            let mut c = self.shared.lock(&self.shared.control)?;
            let now = self.shared.time()?;
            c.life
                .lane_mut(self.instrument)
                .ok_or(Error::Admission)?
                .prefix_revalidated(p.generation(), cursor, now)
                .map_err(|e| {
                    if e == lifecycle::Error::Clock {
                        Error::Clock
                    } else {
                        Error::Continuity
                    }
                })
        })
        .ok_or(Error::Continuity)?
    }
}
