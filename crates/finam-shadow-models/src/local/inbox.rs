//! Independent durable source frontier / model delivery cursor. This is a
//! bounded local storage primitive, NOT native FINAM/LIVE admission. Callers
//! must still validate physical capabilities, clocks, STOP and model deadlines.
//! No network, credentials, callbacks, order emission or auto-restart policy.
use super::{
    contract::{Candle, Manifest, Purpose},
    hash, Commit, Journal,
};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    path::Path,
    sync::Arc,
    time::Duration,
};
mod ack;
pub use ack::{AckEpoch, AckIntent, AckOutcome, AckPoint, AckRecord, AckStatus};
/// Observation/fault-injection cuts. No callback here grants native admission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AckPhase {
    BeforeCommit,
    AfterCommit,
    AfterReadback,
}

const SCHEMA: &str = "finam.shadow.canonical-inbox.v2";
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frontiers {
    pub ingested: u64,
    pub consumed: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delivery {
    pub input_sha256: String,
    pub revision: u64,
    pub result_ids: Vec<String>,
}
pub struct Inbox {
    conn: Connection,
    manifest: Manifest,
    manifest_sha: String,
    poisoned: bool,
    owner: Arc<()>,
}
/// Opaque next-record claim. No inbox connection/lock is retained while the
/// model computes. Not a LIVE permit: its caller must check native admission.
pub struct PendingDelivery {
    owner: Arc<()>,
    manifest_sha256: String,
    previous_cursor: u64,
    candle: Candle,
}
pub struct AppliedDelivery {
    pending: PendingDelivery,
    delivery: Delivery,
}
impl PendingDelivery {
    pub fn candle(&self) -> &Candle {
        &self.candle
    }
    /// No ingress DB access, source advance or consumer ACK. Exact response
    /// loss lookup bypasses apply(), hence cannot emit a second model effect.
    pub fn apply(self, journal: &mut Journal) -> Result<AppliedDelivery> {
        ensure!(
            journal.manifest_sha256()? == self.manifest_sha256,
            "consumer generation binding"
        );
        let c = &self.candle;
        let existing = journal.committed_input(&c.instrument, c.source_sequence)?;
        let (revision, result_ids) = if let Some(read) = existing {
            ensure!(read.candle == *c, "response-loss model input conflict");
            (read.revision, read.result_ids)
        } else {
            match journal.apply(c.clone())? {
                Commit::Committed {
                    revision,
                    result_ids,
                }
                | Commit::AlreadyCommitted {
                    revision,
                    result_ids,
                } => (revision, result_ids),
            }
        };
        let read = journal
            .committed_input(&c.instrument, c.source_sequence)?
            .context("model readback absent")?;
        ensure!(
            read.candle == *c && read.revision == revision && read.result_ids == result_ids,
            "exact model SQL/readback"
        );
        let delivery = Delivery {
            input_sha256: c.sha256()?,
            revision,
            result_ids,
        };
        Ok(AppliedDelivery {
            pending: self,
            delivery,
        })
    }
}
impl AppliedDelivery {
    pub fn candle(&self) -> &Candle {
        &self.pending.candle
    }
    pub fn receipt(&self) -> &Delivery {
        &self.delivery
    }
}
fn connect(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(Duration::from_secs(2))?;
    conn.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL; PRAGMA journal_mode=DELETE;",
    )?;
    ensure!(
        conn.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok",
        "inbox integrity"
    );
    Ok(conn)
}
impl Inbox {
    /// Bounded read-only artifact inspection. This grants no native authority
    /// or operational restart. Caller must independently attest stopped writers.
    pub fn inspect(path: &Path, manifest: Manifest) -> Result<serde_json::Value> {
        manifest.validate()?;
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.busy_timeout(Duration::from_secs(2))?;
        ensure!(
            conn.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok",
            "inbox integrity"
        );
        let inbox = Self {
            conn,
            manifest_sha: manifest.sha256()?,
            manifest,
            poisoned: false,
            owner: Arc::new(()),
        };
        inbox.validate()?;
        let mut lanes = Vec::new();
        for seed in &inbox.manifest.seeds {
            let symbol = &seed.binding.instrument;
            let f = inbox.frontiers(symbol)?;
            let mut records = Vec::new();
            for seq in seed.history.len() as u64 + 1..=f.ingested {
                let receipt: Option<String> = inbox
                    .conn
                    .query_row(
                        "SELECT receipt FROM deliveries WHERE instrument=?1 AND seq=?2",
                        params![symbol, seq],
                        |r| r.get(0),
                    )
                    .optional()?;
                records.push(
                    serde_json::json!({"candle":inbox.read(symbol,seq)?.context("prefix gap")?,
                    "delivery":receipt.map(|r|serde_json::from_str::<Delivery>(&r)).transpose()?,
                    "ack":inbox.ack_record(symbol,seq)?}),
                );
            }
            lanes.push(
                serde_json::json!({"instrument":symbol,"ingested":f.ingested,
                "consumed":f.consumed,"records":records}),
            );
        }
        Ok(serde_json::json!({"schema":SCHEMA,"manifest_sha256":inbox.manifest_sha,"lanes":lanes}))
    }
    pub fn create(path: &Path, manifest: Manifest) -> Result<Self> {
        manifest.validate()?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(path)?.sync_all()?;
        let mut conn = connect(path)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch("
          CREATE TABLE meta(id INTEGER PRIMARY KEY CHECK(id=1), schema TEXT NOT NULL, manifest_sha TEXT NOT NULL);
          CREATE TABLE frontiers(instrument TEXT PRIMARY KEY, ingested INTEGER NOT NULL, consumed INTEGER NOT NULL,
            head TEXT NOT NULL, CHECK(consumed<=ingested));
          CREATE TABLE canonical(instrument TEXT NOT NULL REFERENCES frontiers(instrument), seq INTEGER NOT NULL,
            candle TEXT NOT NULL, sha TEXT NOT NULL, previous TEXT NOT NULL, head TEXT NOT NULL,
            PRIMARY KEY(instrument,seq));
          CREATE TABLE deliveries(instrument TEXT NOT NULL, seq INTEGER NOT NULL, receipt TEXT NOT NULL,
            PRIMARY KEY(instrument,seq), FOREIGN KEY(instrument,seq) REFERENCES canonical(instrument,seq));
          CREATE TABLE ack_outbox(instrument TEXT NOT NULL, seq INTEGER NOT NULL,
            intent TEXT NOT NULL, outcome TEXT, PRIMARY KEY(instrument,seq),
            FOREIGN KEY(instrument,seq) REFERENCES deliveries(instrument,seq));
        ")?;
        let manifest_sha = manifest.sha256()?;
        tx.execute(
            "INSERT INTO meta VALUES(1,?1,?2)",
            params![SCHEMA, manifest_sha],
        )?;
        for seed in &manifest.seeds {
            let seq = seed.history.len() as u64;
            let symbol = &seed.binding.instrument;
            let head = hash(&(SCHEMA, &manifest_sha, symbol, seq))?;
            tx.execute(
                "INSERT INTO frontiers VALUES(?1,?2,?2,?3)",
                params![symbol, seq, head],
            )?;
        }
        tx.commit()?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            File::open(parent)?.sync_all()?;
        }
        Ok(Self {
            conn,
            manifest_sha,
            manifest,
            poisoned: false,
            owner: Arc::new(()),
        })
    }
    /// Explicit local recovery only. Reopening files grants no operational
    /// restart or right to promote queued historical records to LIVE inputs.
    pub fn open(path: &Path, manifest: Manifest) -> Result<Self> {
        manifest.validate()?;
        let inbox = Self {
            conn: connect(path)?,
            manifest_sha: manifest.sha256()?,
            manifest,
            poisoned: false,
            owner: Arc::new(()),
        };
        inbox.validate()?;
        Ok(inbox)
    }
    fn usable(&self) -> Result<()> {
        ensure!(!self.poisoned, "ambiguous inbox commit: reopen required");
        Ok(())
    }
    fn validate_candle(&self, c: &Candle) -> Result<()> {
        let seed = self
            .manifest
            .seeds
            .iter()
            .find(|s| s.binding.instrument == c.instrument)
            .context("unknown inbox instrument")?;
        c.validate(&seed.binding)?;
        let slot = c
            .source_sequence
            .checked_sub(seed.history.len() as u64 + 1)
            .context("inbox sequence precedes seed")?;
        ensure!(
            slot < 101
                && c.purpose == Purpose::Model
                && c.start_ms == self.manifest.freeze_at_ms + slot as i64 * 600_000,
            "inbox model-day/grid/purpose"
        );
        Ok(())
    }
    pub fn frontiers(&self, symbol: &str) -> Result<Frontiers> {
        self.usable()?;
        self.conn
            .query_row(
                "SELECT ingested,consumed FROM frontiers WHERE instrument=?1",
                [symbol],
                |r| {
                    Ok(Frontiers {
                        ingested: r.get(0)?,
                        consumed: r.get(1)?,
                    })
                },
            )
            .map_err(Into::into)
    }
    pub fn read(&self, symbol: &str, seq: u64) -> Result<Option<Candle>> {
        self.usable()?;
        let row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT candle,sha FROM canonical WHERE instrument=?1 AND seq=?2",
                params![symbol, seq],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(text, sha)| {
            ensure!(
                text.len() <= super::contract::MAX_EVENT_BYTES,
                "inbox record size"
            );
            let candle: Candle = serde_json::from_str(&text)?;
            self.validate_candle(&candle)?;
            ensure!(
                candle.instrument == symbol
                    && candle.source_sequence == seq
                    && candle.sha256()? == sha,
                "inbox readback identity/hash"
            );
            Ok(candle)
        })
        .transpose()
    }
    /// First durable canonical value is immutable. Exact response-loss replay
    /// is readback only; even differing receipt clocks are not an overwrite.
    /// Bare JSON/candle storage does NOT constitute source admission.
    pub fn append_declared(&mut self, candle: Candle) -> Result<Candle> {
        self.usable()?;
        self.validate_candle(&candle)?;
        let text = serde_json::to_string(&candle)?;
        let sha = candle.sha256()?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<(String, String)> = tx
            .query_row(
                "SELECT candle,sha FROM canonical WHERE instrument=?1 AND seq=?2",
                params![candle.instrument, candle.source_sequence],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some(row) = existing {
            ensure!(row == (text, sha), "immutable canonical conflict");
            tx.commit()?;
        } else {
            let (seq, previous): (u64, String) = tx.query_row(
                "SELECT ingested,head FROM frontiers WHERE instrument=?1",
                [&candle.instrument],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            ensure!(
                seq.checked_add(1) == Some(candle.source_sequence),
                "canonical append gap"
            );
            let head = hash(&(&previous, candle.source_sequence, &sha))?;
            tx.execute(
                "INSERT INTO canonical VALUES(?1,?2,?3,?4,?5,?6)",
                params![
                    candle.instrument,
                    candle.source_sequence,
                    text,
                    sha,
                    previous,
                    head
                ],
            )?;
            tx.execute(
                "UPDATE frontiers SET ingested=?2,head=?3 WHERE instrument=?1",
                params![candle.instrument, candle.source_sequence, head],
            )?;
            if let Err(error) = tx.commit() {
                self.poisoned = true;
                return Err(error.into());
            }
        }
        let read = self
            .read(&candle.instrument, candle.source_sequence)?
            .context("append readback absent")?;
        ensure!(read == candle, "append readback mismatch");
        Ok(read)
    }
    /// No callbacks or marks are returned. Guard must enforce the caller's
    /// current admission/STOP/deadline both BEFORE a numerical effect and AFTER
    /// SQL/readback, before acknowledging its cursor. Replay may pass a no-op
    /// guard; a LIVE adapter must not. A failed guard leaves a recoverable ahead
    /// SQL prefix, never an acknowledged input without a checked model result.
    pub fn deliver_checked(
        &mut self,
        journal: &mut Journal,
        symbol: &str,
        mut guard: impl FnMut(&Candle) -> Result<()>,
    ) -> Result<Option<Delivery>> {
        let Some(pending) = self.prepare_delivery(journal, symbol)? else {
            return Ok(None);
        };
        guard(pending.candle())?;
        let applied = pending.apply(journal)?;
        self.acknowledge(journal, applied, guard).map(Some)
    }
    pub fn prepare_delivery(
        &self,
        journal: &Journal,
        symbol: &str,
    ) -> Result<Option<PendingDelivery>> {
        self.usable()?;
        ensure!(
            journal.manifest_sha256()? == self.manifest_sha,
            "consumer generation binding"
        );
        self.verify_consumer(journal, symbol)?;
        let cursor = self.frontiers(symbol)?.consumed;
        let Some(candle) = self.read(symbol, cursor + 1)? else {
            return Ok(None);
        };
        Ok(Some(PendingDelivery {
            owner: self.owner.clone(),
            manifest_sha256: self.manifest_sha.clone(),
            previous_cursor: cursor,
            candle,
        }))
    }
    pub fn acknowledge(
        &mut self,
        journal: &Journal,
        applied: AppliedDelivery,
        mut guard: impl FnMut(&Candle) -> Result<()>,
    ) -> Result<Delivery> {
        self.acknowledge_inner(journal, applied, |c| guard(c).map(|()| None), |_| {})
    }
    /// The intent is inserted atomically with the durable cursor. No physical
    /// mutex may span this transaction/readback. Complete its outcome later
    /// using actual post-readback clocks, or leave an honest pending ACK.
    pub fn acknowledge_observed(
        &mut self,
        journal: &Journal,
        applied: AppliedDelivery,
        mut guard: impl FnMut(&Candle) -> Result<AckIntent>,
        observe: impl FnMut(AckPhase),
    ) -> Result<Delivery> {
        self.acknowledge_inner(journal, applied, |c| guard(c).map(Some), observe)
    }
    fn acknowledge_inner(
        &mut self,
        journal: &Journal,
        applied: AppliedDelivery,
        mut guard: impl FnMut(&Candle) -> Result<Option<AckIntent>>,
        mut observe: impl FnMut(AckPhase),
    ) -> Result<Delivery> {
        self.usable()?;
        ensure!(
            Arc::ptr_eq(&self.owner, &applied.pending.owner)
                && self.manifest_sha == applied.pending.manifest_sha256
                && journal.manifest_sha256()? == applied.pending.manifest_sha256,
            "foreign delivery claim"
        );
        let candle = applied.pending.candle;
        let delivery = applied.delivery;
        let symbol = candle.instrument.as_str();
        let cursor = applied.pending.previous_cursor;
        ensure!(
            self.read(symbol, candle.source_sequence)?.as_ref() == Some(&candle),
            "delivery source changed"
        );
        let read = journal
            .committed_input(symbol, candle.source_sequence)?
            .context("model readback absent")?;
        ensure!(
            read.candle == candle
                && read.revision == delivery.revision
                && read.result_ids == delivery.result_ids
                && candle.sha256()? == delivery.input_sha256,
            "exact model SQL/readback"
        );
        guard(&candle)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let consumed: u64 = tx.query_row(
            "SELECT consumed FROM frontiers WHERE instrument=?1",
            [symbol],
            |r| r.get(0),
        )?;
        if consumed >= candle.source_sequence {
            let saved: String = tx.query_row(
                "SELECT receipt FROM deliveries WHERE instrument=?1 AND seq=?2",
                params![symbol, candle.source_sequence],
                |r| r.get(0),
            )?;
            ensure!(
                serde_json::from_str::<Delivery>(&saved)? == delivery,
                "conflicting repeated ACK"
            );
            tx.commit()?;
            return Ok(delivery);
        }
        ensure!(consumed == cursor, "concurrent consumer cursor");
        let intent = guard(&candle)?;
        if let Some(i) = &intent {
            i.validate()?;
        }
        tx.execute(
            "INSERT INTO deliveries VALUES(?1,?2,?3)",
            params![
                symbol,
                candle.source_sequence,
                serde_json::to_string(&delivery)?
            ],
        )?;
        tx.execute(
            "UPDATE frontiers SET consumed=?2 WHERE instrument=?1",
            params![symbol, candle.source_sequence],
        )?;
        if let Some(i) = intent {
            tx.execute(
                "INSERT INTO ack_outbox VALUES(?1,?2,?3,NULL)",
                params![symbol, candle.source_sequence, serde_json::to_string(&i)?],
            )?;
        }
        observe(AckPhase::BeforeCommit);
        if let Err(error) = tx.commit() {
            self.poisoned = true;
            return Err(error.into());
        }
        observe(AckPhase::AfterCommit);
        let receipt: String = self.conn.query_row(
            "SELECT receipt FROM deliveries WHERE instrument=?1 AND seq=?2",
            params![symbol, candle.source_sequence],
            |r| r.get(0),
        )?;
        ensure!(
            serde_json::from_str::<Delivery>(&receipt)? == delivery
                && self.frontiers(symbol)?.consumed == candle.source_sequence,
            "consumer cursor readback"
        );
        observe(AckPhase::AfterReadback);
        Ok(delivery)
    }
    pub fn ack_record(&self, symbol: &str, seq: u64) -> Result<Option<AckRecord>> {
        self.usable()?;
        let raw: Option<(String, Option<String>)> = self
            .conn
            .query_row(
                "SELECT intent,outcome FROM ack_outbox WHERE instrument=?1 AND seq=?2",
                params![symbol, seq],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        raw.map(|(i, o)| {
            let ack = AckRecord {
                intent: serde_json::from_str(&i)?,
                outcome: o.map(|s| serde_json::from_str(&s)).transpose()?,
            };
            ack.validate()?;
            Ok(ack)
        })
        .transpose()
    }
    pub fn complete_ack(
        &mut self,
        symbol: &str,
        seq: u64,
        outcome: AckOutcome,
    ) -> Result<AckRecord> {
        let before = self.ack_record(symbol, seq)?.context("ACK intent absent")?;
        outcome.validate(&before.intent)?;
        if let Some(saved) = before.outcome {
            ensure!(saved == outcome, "immutable ACK outcome");
        } else {
            let tx = self
                .conn
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            ensure!(tx.execute("UPDATE ack_outbox SET outcome=?3 WHERE instrument=?1 AND seq=?2 AND outcome IS NULL",
                params![symbol,seq,serde_json::to_string(&outcome)?])?==1,"ACK outbox race");
            if let Err(e) = tx.commit() {
                self.poisoned = true;
                return Err(e.into());
            }
        }
        let ack = self
            .ack_record(symbol, seq)?
            .context("ACK outcome readback absent")?;
        ensure!(
            ack.outcome.as_ref() == Some(&outcome),
            "ACK outcome readback"
        );
        Ok(ack)
    }
    fn verify_consumer(&self, journal: &Journal, symbol: &str) -> Result<()> {
        let mut stmt = self
            .conn
            .prepare("SELECT seq,receipt FROM deliveries WHERE instrument=?1 ORDER BY seq")?;
        let mut rows = stmt.query([symbol])?;
        let mut acknowledged = Vec::new();
        while let Some(row) = rows.next()? {
            let seq: u64 = row.get(0)?;
            let delivery: Delivery = serde_json::from_str(&row.get::<_, String>(1)?)?;
            let candle = self.read(symbol, seq)?.context("delivery input absent")?;
            acknowledged.push((seq, delivery, candle));
            ensure!(acknowledged.len() <= 101, "bounded consumer prefix");
        }
        let sequences = acknowledged
            .iter()
            .map(|(seq, _, _)| *seq)
            .collect::<Vec<_>>();
        let model = journal.committed_inputs(symbol, &sequences)?;
        for ((_, delivery, candle), read) in acknowledged.into_iter().zip(model) {
            let read = read.context("delivery model result absent")?;
            ensure!(
                read.candle == candle
                    && delivery.input_sha256 == candle.sha256()?
                    && delivery.revision == read.revision
                    && delivery.result_ids == read.result_ids,
                "acknowledged cursor/model result conflict"
            );
        }
        Ok(())
    }
    fn validate(&self) -> Result<()> {
        self.conn.execute_batch("BEGIN DEFERRED")?;
        let meta: (String, String) =
            self.conn
                .query_row("SELECT schema,manifest_sha FROM meta WHERE id=1", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
        ensure!(
            meta == (SCHEMA.into(), self.manifest_sha.clone()),
            "inbox generation/manifest"
        );
        ensure!(
            self.conn
                .query_row("SELECT COUNT(*) FROM frontiers", [], |r| r.get::<_, u64>(0))?
                == 3,
            "inbox three source owners"
        );
        let mut total = 0;
        let mut acks = 0;
        for seed in &self.manifest.seeds {
            let symbol = &seed.binding.instrument;
            let initial = seed.history.len() as u64;
            let f = self.frontiers(symbol)?;
            ensure!(
                initial <= f.consumed && f.consumed <= f.ingested && f.ingested <= initial + 101,
                "inbox frontier bounds"
            );
            let mut head = hash(&(SCHEMA, &self.manifest_sha, symbol, initial))?;
            for seq in initial + 1..=f.ingested {
                let c = self.read(symbol, seq)?.context("canonical prefix gap")?;
                let (previous, next): (String, String) = self.conn.query_row(
                    "SELECT previous,head FROM canonical WHERE instrument=?1 AND seq=?2",
                    params![symbol, seq],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                ensure!(
                    previous == head && next == hash(&(&head, seq, c.sha256()?))?,
                    "inbox prefix chain"
                );
                head = next;
                total += 1;
                if seq <= f.consumed {
                    let text: String = self.conn.query_row(
                        "SELECT receipt FROM deliveries WHERE instrument=?1 AND seq=?2",
                        params![symbol, seq],
                        |r| r.get(0),
                    )?;
                    let ack: Delivery = serde_json::from_str(&text)?;
                    ensure!(
                        ack.input_sha256 == c.sha256()?
                            && ack.revision > 0
                            && ack.result_ids.len() == 2
                            && ack.result_ids[0] != ack.result_ids[1],
                        "inbox delivery binding"
                    );
                    for id in &ack.result_ids {
                        super::contract::digest(id)?;
                    }
                    acks += 1;
                }
            }
            let saved: String = self.conn.query_row(
                "SELECT head FROM frontiers WHERE instrument=?1",
                [symbol],
                |r| r.get(0),
            )?;
            ensure!(head == saved, "inbox head mismatch");
        }
        ensure!(
            self.conn
                .query_row("SELECT COUNT(*) FROM canonical", [], |r| r.get::<_, u64>(0))?
                == total
                && self
                    .conn
                    .query_row("SELECT COUNT(*) FROM deliveries", [], |r| r
                        .get::<_, u64>(0))?
                    == acks,
            "inbox extra canonical/delivery rows"
        );
        let mut stmt = self.conn.prepare("SELECT instrument,seq FROM ack_outbox")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u64>(1)?)))? {
            let (symbol, seq) = row?;
            ensure!(
                seq <= self.frontiers(&symbol)?.consumed
                    && self.read(&symbol, seq)?.is_some()
                    && self.conn.query_row(
                        "SELECT COUNT(*) FROM deliveries WHERE instrument=?1 AND seq=?2",
                        params![symbol, seq],
                        |r| r.get::<_, u64>(0)
                    )? == 1
                    && self.ack_record(&symbol, seq)?.is_some(),
                "orphan ACK outbox"
            );
        }
        self.conn.execute_batch("COMMIT")?;
        Ok(())
    }
}
