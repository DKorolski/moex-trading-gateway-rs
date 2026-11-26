//! One compact JSON line per transition. No free-text/provider/error/token fields.
use crate::{Error, Result};
use broker_finam::ShadowInstrument;
use serde::Serialize;
use std::{
    io::Write,
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Event {
    Start,
    RedisConnected,
    CheckpointLoaded,
    AuthReady,
    WsConnecting,
    WsConnected,
    Handshake,
    SubscribeSent,
    BarsSubscriptionBound,
    BarsReceived,
    ResyncStarted,
    ResyncCompleted,
    Ready,
    BarPublished,
    DuplicateSuppressed,
    RevisionObserved,
    TransportLost,
    Backoff,
    Heartbeat,
    Stopped,
    SecurityHold,
    SourceHold,
    CalendarReady,
    SessionStarted,
    M10Published,
    M10EmptyConfirmed,
    EodAccounted,
    M10Recovering,
    LateBarObserved,
    EodInventoryConflict,
    TransportObserving,
}
#[derive(Default, Serialize)]
pub struct Details {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_day_attested: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confirmed_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeframe_seconds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty_slots: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_start_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<Error>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_generation: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_open_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_open_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor_open_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub received_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delay_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history_snapshot_rows: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fresh_bar_observed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finalized_at_ms: Option<i64>,
}
pub struct Journal {
    run: String,
    instrument: ShadowInstrument,
    seq: AtomicU64,
    start: Instant,
    pid: u32,
    #[cfg(test)]
    lines: std::sync::Mutex<Vec<serde_json::Value>>,
}
impl Journal {
    pub fn new(run: String, instrument: ShadowInstrument) -> Self {
        Self {
            run,
            instrument,
            seq: AtomicU64::new(0),
            start: Instant::now(),
            pid: std::process::id(),
            #[cfg(test)]
            lines: std::sync::Mutex::new(Vec::new()),
        }
    }
    pub fn line(&self, event: Event, generation: u64, details: Details) -> Result<Vec<u8>> {
        let seq = self
            .seq
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |s| s.checked_add(1))
            .map_err(|_| Error::LogWrite)?
            + 1;
        let mut b=serde_json::to_vec(&serde_json::json!({"schema":"finam.md.lifecycle.v1","run_id":self.run,"instrument":self.instrument,"pid":self.pid,"sequence":seq,
    "at_ms":chrono::Utc::now().timestamp_millis(),"elapsed_ms":self.start.elapsed().as_millis(),"connection_generation":generation,"event":event,"details":details,
    "timeframe_seconds":details.timeframe_seconds.unwrap_or(60),"models_attached":false,"orders":false})).map_err(|_|Error::LogWrite)?;
        b.push(b'\n');
        Ok(b)
    }
    pub fn emit(&self, event: Event, generation: u64, details: Details) -> Result<()> {
        let mut out = std::io::stdout().lock();
        let b = self.line(event, generation, details)?;
        out.write_all(&b)
            .and_then(|_| out.flush())
            .map_err(|_| Error::LogWrite)?;
        #[cfg(test)]
        self.lines
            .lock()
            .unwrap()
            .push(serde_json::from_slice(&b).unwrap());
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn fixture_lines(&self) -> Vec<serde_json::Value> {
        self.lines.lock().unwrap().clone()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_typed_causal_lines() {
        let j = Journal::new("fixture-only".into(), ShadowInstrument::Imoexf);
        for (n, e) in [
            Event::Start,
            Event::AuthReady,
            Event::WsConnected,
            Event::SubscribeSent,
            Event::BarsSubscriptionBound,
            Event::BarsReceived,
            Event::TransportLost,
            Event::Backoff,
        ]
        .into_iter()
        .enumerate()
        {
            let b = j.line(e, 1, Details::default()).unwrap();
            assert_eq!(b.iter().filter(|&&x| x == b'\n').count(), 1);
            let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
            assert_eq!(v["sequence"], n + 1);
            assert_eq!(v["orders"], false);
            assert!(v.get("token").is_none());
        }
    }
}
