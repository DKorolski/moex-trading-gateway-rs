//! Read-only DTO/validation mirror of unchanged MD9b/129 canonical surfaces.
//! No Publisher/Runtime/store/CAS/write command is imported into this adapter.
#![allow(dead_code)] // Retain pinned pure validation methods for compatibility.
pub(crate) mod calendar;
pub(crate) mod session;
pub(crate) mod slot;
use broker_core::{event::Bar, MarketDataSourceKind};
use broker_finam::ShadowInstrument;
pub(crate) use calendar::Plan;
use finam_md_gateway::{
    publication::{Origin, Record},
    Error, Result,
};
pub(crate) use slot::Slot;

pub(crate) fn record_bar(r: &Record) -> Result<Bar> {
    let dec = |s: &str| {
        s.parse::<rust_decimal::Decimal>()
            .map_err(|_| Error::CanonicalIntegrity)
    };
    Ok(Bar {
        instrument: r.instrument.instrument(),
        source_kind: if r.source == Origin::WsObserved {
            MarketDataSourceKind::LiveStream
        } else {
            MarketDataSourceKind::HistoricalPoll
        },
        timeframe_sec: 60,
        open_ts: chrono::DateTime::from_timestamp_millis(r.open_ms).ok_or(Error::Range)?,
        close_ts: chrono::DateTime::from_timestamp_millis(r.close_ms).ok_or(Error::Range)?,
        open: dec(&r.open)?,
        high: dec(&r.high)?,
        low: dec(&r.low)?,
        close: dec(&r.close)?,
        volume: dec(&r.volume)?,
        is_final: true,
    })
}
pub(crate) fn validate_record(r: &Record, i: ShadowInstrument) -> Result<()> {
    if r.schema != "finam.md.closed-m1.v2"
        || r.instrument != i
        || r.open_ms < 60000
        || r.open_ms % 60000 != 0
        || r.open_ms.checked_add(60000) != Some(r.close_ms)
        || r.close_ms > r.finalized_at_ms.saturating_sub(1000)
        || r.finalized_at_ms < r.received_at_ms
        || r.candidate_at_ms < r.finalized_at_ms
    {
        return Err(Error::CanonicalIntegrity);
    }
    finam_md_gateway::protocol::check(
        &record_bar(r)?,
        i,
        chrono::DateTime::from_timestamp_millis(r.received_at_ms).ok_or(Error::Range)?,
    )
}
