//! Local development runtime: fixed USDRUBF reader, incremental reference-only
//! admission and SQLite checkpoint. No service activation.
use super::{SparseUsdContext, UsdrubfDay};
use crate::{
    adapter::{self, Binding, DayAuthority, Profile, Role, VerifiedDay},
    digest, reader,
};
use anyhow::{ensure, Context, Result};
use broker_finam::ShadowInstrument;
use chrono::{Duration, NaiveDate};
use finam_shadow_models::{
    reference::Input,
    usdrubf,
    usdrubf_reference::{Session, PROFILE_SHA256},
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

const MAX_CHECKPOINT: usize = 2 * 1024 * 1024;
const VERSION: &str = "finam.usdrubf.weekday-h4w4-reference-journal.v3";

pub mod service;

/// Selected separately from a cleared calendar; never inferred from Redis rows.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub dataset: Binding,
    pub day: NaiveDate,
    pub previous_eligible: [NaiveDate; 2],
    pub calendar_sha256: String,
}
impl Selection {
    fn validate(&self) -> Result<()> {
        self.dataset.validate()?;
        let [older, newer] = self.previous_eligible;
        ensure!(
            older < newer
                && newer < self.day
                && [older, newer, self.day]
                    .into_iter()
                    .all(|d| Profile::WeekdayOnly.decisions(d)),
            "explicit weekday selection"
        );
        ensure!(
            self.calendar_sha256.len() == 64
                && self
                    .calendar_sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "calendar pin"
        );
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Poll {
    WaitSession,
    WaitContext,
    WaitPlan,
    WaitRedis,
    SnapshotChanged,
    Observed {
        advanced: usize,
        cursor: usize,
        sealed: bool,
    },
    WaitModelPolicy {
        advanced: usize,
        cursor: usize,
    },
    Hold(Hold),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hold {
    pub reason: HoldReason,
    pub selected_day: NaiveDate,
    pub at_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HoldReason {
    ReaderSecurity,
    CanonicalAuthority,
    LocalCheckpoint,
}

pub struct UsdrubfReader {
    redis: reader::Reader,
    selection: Selection,
    contexts: Option<(u64, [UsdrubfDay; 2])>,
    sealed_generation: Option<u64>,
}
impl UsdrubfReader {
    pub fn new(url: String, selection: Selection) -> Result<Self> {
        selection.validate()?;
        let redis = reader::Reader::for_usdrubf(url, selection.dataset.clone())?;
        Ok(Self {
            redis,
            selection,
            contexts: None,
            sealed_generation: None,
        })
    }

    async fn verify_latest_dependencies(
        &mut self,
        journal: &Checkpoint,
        generation: u64,
    ) -> Result<()> {
        let last = journal
            .current
            .as_ref()
            .context("missing accepted checkpoint")?;
        for expected in last.anchors.iter().chain(last.eod.iter()) {
            ensure!(
                journal.known_authority(expected.day)?.as_ref() == Some(expected),
                "checkpoint authority ledger drift"
            );
            let raw = match self.redis.day(expected.day).await {
                Ok(raw) => raw,
                Err(reader::ReadError::WaitingPlan) => {
                    anyhow::bail!("previously accepted Plan/EOD missing")
                }
                Err(e) => return Err(e.into()),
            };
            let day = VerifiedDay::validate_instrument(
                &self.selection.dataset,
                raw,
                ShadowInstrument::Usdrubf,
            )?;
            ensure!(
                &day.sealed_authority()? == expected,
                "previously accepted EOD changed"
            );
        }
        if self.redis.successful_connections != generation {
            return Err(reader::ReadError::Changed.into());
        }
        Ok(())
    }

    async fn wait_session_read(&mut self, journal: &Checkpoint) -> Result<Poll> {
        let generation = self.redis.canonical_generation().await?;
        if self.sealed_generation != Some(generation) {
            self.verify_latest_dependencies(journal, generation).await?;
            self.sealed_generation = Some(generation);
        }
        Ok(Poll::WaitSession)
    }

    pub(super) async fn wait_session(&mut self, journal: &mut Checkpoint) -> Result<Poll> {
        if let Some(hold) = &journal.hold {
            return Ok(Poll::Hold(hold.clone()));
        }
        let result = self.wait_session_read(journal).await;
        Self::map_outcome(result, journal, self.selection.day)
    }

    async fn read(&mut self, journal: &mut Checkpoint) -> Result<Poll> {
        let generation = self.redis.connection_generation().await?;
        if self.contexts.as_ref().map(|(g, _)| *g) != Some(generation)
            || journal.selection != self.selection
        {
            let [older, newer] = self.selection.previous_eligible;
            let mut days = Vec::new();
            for date in [older, newer] {
                let accepted = journal.known_authority(date)?;
                let raw = match self.redis.day(date).await {
                    Ok(raw) => raw,
                    Err(reader::ReadError::WaitingPlan) if accepted.is_none() => {
                        return Ok(Poll::WaitContext)
                    }
                    Err(reader::ReadError::WaitingPlan) => anyhow::bail!("known context Plan lost"),
                    Err(e) => return Err(e.into()),
                };
                if raw.sessions.len() == 1 && accepted.is_none() {
                    return Ok(Poll::WaitContext);
                }
                let loaded = match UsdrubfDay::from_sealed(&self.selection.dataset, raw) {
                    Err(e) if accepted.is_none() && e.is::<SparseUsdContext>() => {
                        return Ok(Poll::WaitContext)
                    }
                    v => v?,
                };
                ensure!(
                    accepted
                        .as_ref()
                        .map_or(true, |previous| previous == loaded.authority()),
                    "known context EOD changed"
                );
                days.push(loaded);
            }
            self.contexts = Some((
                generation,
                days.try_into().ok().context("two exact context days")?,
            ));
        }
        let raw = match self.redis.day(self.selection.day).await {
            Ok(raw) => raw,
            Err(reader::ReadError::WaitingPlan)
                if journal.selection == self.selection && journal.current.is_some() =>
            {
                anyhow::bail!("known model Plan lost")
            }
            Err(e) => return Err(e.into()),
        };
        if self.redis.successful_connections != generation {
            return Ok(Poll::SnapshotChanged);
        }
        let verified = VerifiedDay::validate_instrument(
            &self.selection.dataset,
            raw,
            ShadowInstrument::Usdrubf,
        )?;
        if journal.selection != self.selection {
            // Revalidate the LAST accepted day, including the warm-up that
            // leaves the new two-day window, on this connection before commit.
            self.verify_latest_dependencies(journal, generation).await?;
        }
        let [older, newer] = &self.contexts.as_ref().context("context authority")?.1;
        journal.admit(&self.selection, &verified, older, newer)
    }

    pub async fn poll(&mut self, journal: &mut Checkpoint) -> Result<Poll> {
        if let Some(hold) = &journal.hold {
            return Ok(Poll::Hold(hold.clone()));
        }
        ensure!(
            self.selection == journal.selection || journal.may_transition(&self.selection),
            "reader/checkpoint selection mismatch"
        );
        let result = self.read(journal).await;
        Self::map_outcome(result, journal, self.selection.day)
    }

    fn map_outcome(result: Result<Poll>, journal: &mut Checkpoint, day: NaiveDate) -> Result<Poll> {
        match result {
            Err(err) => match err.downcast_ref::<reader::ReadError>() {
                Some(reader::ReadError::Unavailable) => Ok(Poll::WaitRedis),
                Some(reader::ReadError::Changed) => Ok(Poll::SnapshotChanged),
                Some(reader::ReadError::WaitingPlan) => Ok(Poll::WaitPlan),
                Some(reader::ReadError::Security) => journal.latch(HoldReason::ReaderSecurity, day),
                _ => journal.latch(
                    if err.downcast_ref::<rusqlite::Error>().is_some() {
                        HoldReason::LocalCheckpoint
                    } else {
                        HoldReason::CanonicalAuthority
                    },
                    day,
                ),
            },
            same => same,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Mark {
    id: String,
    values_sha256: String,
    payload_sha256: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    anchors: [DayAuthority; 2],
    plan_sha256: String,
    marks: Vec<Mark>,
    state: Value,
    eod: Option<DayAuthority>,
    blocked_mark: Option<Mark>,
    model_sealed: bool,
}

#[derive(Debug, thiserror::Error)]
#[error("sealed archive integrity: {0}")]
struct ArchiveFault(&'static str);

fn archive_digest(scope: &str, saved: &[u8]) -> Result<String> {
    Ok(digest(&serde_json::to_vec(&(
        "finam.usdrubf.sealed-archive.v1",
        scope,
        digest(saved),
    ))?))
}

fn archive_valid(ok: bool, reason: &'static str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(ArchiveFault(reason).into())
    }
}
impl Saved {
    fn check(&self, db: &Connection, selection: &Selection) -> Result<()> {
        ensure!(
            self.marks.len() <= 102
                && self.anchors.each_ref().map(|a| a.day) == selection.previous_eligible
                && self.state["day"] == selection.day.to_string(),
            "checkpoint selection/cursor mismatch"
        );
        if self.model_sealed {
            ensure!(
                self.eod.is_some() && self.blocked_mark.is_none(),
                "sealed model without EOD authority"
            );
        }
        if let Some(eod) = &self.eod {
            ensure!(
                eod.day == selection.day && eod.plan_sha256 == self.plan_sha256,
                "stored EOD selection mismatch"
            );
        }
        for a in self.anchors.iter().chain(self.eod.iter()) {
            let body: String = db.query_row(
                "SELECT body FROM authority WHERE day=?1",
                [a.day.to_string()],
                |r| r.get(0),
            )?;
            ensure!(
                serde_json::from_str::<DayAuthority>(&body)? == *a,
                "stored authority ledger drift"
            );
        }
        Ok(())
    }
}
pub struct Checkpoint {
    db: Connection,
    selection: Selection,
    current: Option<Saved>,
    current_bytes: Option<Vec<u8>>,
    live: Option<Session>,
    hold: Option<Hold>,
    hold_path: PathBuf,
    eligible_days: Option<Vec<NaiveDate>>,
    poisoned: bool,
    #[cfg(test)]
    pub(crate) crash_at: Option<&'static str>,
    _lock: File,
}
fn private(file: &std::fs::Metadata, mode: u32) -> bool {
    file.uid() == unsafe { libc::geteuid() } && file.mode() & 0o777 == mode
}
impl Checkpoint {
    /// Dedicated file inside a private consumer-owned directory. Opening a
    /// missing file is not bootstrap unless the caller explicitly requests it.
    pub fn open(path: &Path, selection: Selection, create: bool) -> Result<Self> {
        Self::open_inner(path, selection, create, None)
    }

    pub(crate) fn open_for_calendar(
        path: &Path,
        selection: Selection,
        create: bool,
        calendar: &service::Calendar,
    ) -> Result<Self> {
        Self::open_inner(path, selection, create, Some(calendar))
    }

    fn open_inner(
        path: &Path,
        selection: Selection,
        create: bool,
        calendar: Option<&service::Calendar>,
    ) -> Result<Self> {
        selection.validate()?;
        let parent = path.parent().context("state directory")?;
        let p = parent.symlink_metadata()?;
        ensure!(p.is_dir() && private(&p, 0o700), "private state directory");
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path.with_extension("usd-writer.lock"))?;
        let l = lock.metadata()?;
        ensure!(
            l.is_file() && l.nlink() == 1 && private(&l, 0o600),
            "private lock file"
        );
        ensure!(
            unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0,
            "another writer"
        );
        if create {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW)
                .open(path)?
                .sync_all()?;
        }
        let m = path.symlink_metadata()?;
        ensure!(
            m.is_file() && m.nlink() == 1 && private(&m, 0o600),
            "private checkpoint file"
        );
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        db.execute_batch("PRAGMA synchronous=FULL; PRAGMA trusted_schema=OFF;")?;
        ensure!(
            db.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))? == "delete",
            "existing checkpoint mode; no implicit change"
        );
        if create {
            db.execute_batch("BEGIN IMMEDIATE;
                CREATE TABLE checkpoint(id INTEGER PRIMARY KEY CHECK(id=1), schema TEXT NOT NULL,
                    profile TEXT NOT NULL, selection TEXT NOT NULL, value BLOB, hold TEXT);
                CREATE TABLE authority(day TEXT PRIMARY KEY, body TEXT NOT NULL);
                CREATE TABLE history(day TEXT PRIMARY KEY, selection TEXT NOT NULL, value BLOB NOT NULL);
                CREATE TABLE history_commit(day TEXT PRIMARY KEY, sha256 TEXT NOT NULL);")?;
            db.execute(
                "INSERT INTO checkpoint VALUES(1,?1,?2,?3,NULL,NULL)",
                rusqlite::params![VERSION, PROFILE_SHA256, serde_json::to_string(&selection)?],
            )?;
            db.execute_batch("COMMIT;")?;
            File::open(parent)?.sync_all()?;
        }
        ensure!(
            db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok",
            "checkpoint integrity"
        );
        let (stored, bytes, hold): (String, Option<Vec<u8>>, Option<String>) = db.query_row(
            "SELECT selection,value,hold FROM checkpoint WHERE schema=?1 AND profile=?2 AND id=1",
            rusqlite::params![VERSION, PROFILE_SHA256],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let stored: Selection = serde_json::from_str(&stored)?;
        if let Some(calendar) = calendar {
            ensure!(
                stored == calendar.selection(&selection.dataset, stored.day)?
                    && stored.day >= selection.day,
                "stored session is outside approved calendar"
            );
            if stored.day != selection.day {
                ensure!(bytes.is_some(), "post-transition checkpoint missing");
            }
        } else {
            ensure!(stored == selection, "checkpoint selection pin");
        }
        let hold: Option<Hold> = hold.map(|r| serde_json::from_str(&r)).transpose()?;
        let hold_path = path.with_extension("usd-hold.json");
        let marker = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&hold_path)
        {
            Ok(f) => {
                let m = f.metadata()?;
                ensure!(
                    m.is_file() && m.nlink() == 1 && private(&m, 0o600) && m.len() < 4096,
                    "invalid durable HOLD marker"
                );
                let mut raw = Vec::new();
                f.take(4096).read_to_end(&mut raw)?;
                Some(serde_json::from_slice::<Hold>(&raw)?)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        if let (Some(a), Some(b)) = (&marker, &hold) {
            ensure!(a == b, "inconsistent durable HOLD witnesses");
        }
        let hold = hold.or(marker);
        let current = bytes
            .as_ref()
            .map(|raw| -> Result<Saved> {
                ensure!(raw.len() < MAX_CHECKPOINT, "checkpoint size");
                let saved: Saved = serde_json::from_slice(raw)?;
                saved.check(&db, &stored)?;
                Ok(saved)
            })
            .transpose()?;
        let mut checkpoint = Self {
            db,
            selection: stored,
            current,
            current_bytes: bytes,
            live: None,
            hold,
            hold_path,
            eligible_days: calendar.map(|c| c.days().to_vec()),
            poisoned: false,
            #[cfg(test)]
            crash_at: None,
            _lock: lock,
        };
        if let Some(calendar) = calendar {
            if let Err(e) = checkpoint.verify_sealed_archive(calendar, &selection) {
                if e.is::<ArchiveFault>() {
                    // Private owner, exclusive writer lock and exact schema,
                    // profile and operator calendar were verified above.
                    checkpoint
                        .latch(HoldReason::LocalCheckpoint, checkpoint.selection.day)
                        .context(
                            "archive rejected; durable HOLD write unconfirmed; startup refused",
                        )?;
                }
                return Err(e);
            }
        }
        Ok(checkpoint)
    }

    fn verify_sealed_archive(&self, calendar: &service::Calendar, first: &Selection) -> Result<()> {
        let expected = calendar.between(first.day, self.selection.day);
        let witness_count: u64 =
            self.db
                .query_row("SELECT count(*) FROM history_commit", [], |r| r.get(0))?;
        archive_valid(witness_count == expected.len() as u64, "witness count")?;
        let mut stmt = self.db.prepare(
            "SELECT h.day,h.selection,length(h.value),h.value,c.sha256
             FROM history h LEFT JOIN history_commit c ON h.day=c.day ORDER BY h.day",
        )?;
        let mut rows = stmt.query([])?;
        for expected_day in expected {
            let row = rows.next()?.ok_or(ArchiveFault("archive day missing"))?;
            let (day, scope, len, witness): (String, String, usize, Option<String>) =
                (row.get(0)?, row.get(1)?, row.get(2)?, row.get(4)?);
            archive_valid(
                day == expected_day && len < MAX_CHECKPOINT,
                "archive boundary",
            )?;
            let raw: Vec<u8> = row.get(3)?;
            let computed = archive_digest(&scope, &raw)?;
            archive_valid(
                witness.as_deref() == Some(computed.as_str()),
                "checkpoint bytes differ from commit witness",
            )?;
            let prior: Selection = serde_json::from_str(&scope)
                .map_err(|_| ArchiveFault("archive selection parse"))?;
            let approved = calendar
                .selection(&first.dataset, prior.day)
                .map_err(|_| ArchiveFault("archive calendar identity"))?;
            archive_valid(
                day == prior.day.to_string() && prior == approved,
                "archive selection changed",
            )?;
            let saved: Saved = serde_json::from_slice(&raw)
                .map_err(|_| ArchiveFault("archive checkpoint encoding"))?;
            let count = (23 * 60 + 50 - usdrubf::opening(prior.day, 7) * 60) / 10;
            let model = &saved.state["model"];
            archive_valid(
                saved.model_sealed
                    && saved.eod.is_some()
                    && saved.blocked_mark.is_none()
                    && [count as usize, count as usize + 1].contains(&saved.marks.len())
                    && saved.state["regular_slots_accounted"].as_u64() == Some(u64::from(count))
                    && model.get("pending").is_some_and(Value::is_null)
                    && model.get("position").is_some_and(Value::is_null)
                    && model.get("trades").is_some_and(Value::is_array),
                "sealed state/cursor invariant",
            )?;
            if let Err(e) = saved.check(&self.db, &prior) {
                match e.downcast_ref::<rusqlite::Error>() {
                    Some(rusqlite::Error::QueryReturnedNoRows) | None => {
                        return Err(ArchiveFault("sealed authority or structure").into())
                    }
                    Some(_) => return Err(e),
                }
            }
        }
        archive_valid(rows.next()?.is_none(), "extra sealed archive rows")
    }

    pub fn state(&self) -> Option<&Value> {
        self.current.as_ref().map(|s| &s.state)
    }

    fn known_authority(&self, day: NaiveDate) -> Result<Option<DayAuthority>> {
        let raw: Option<String> = self
            .db
            .query_row(
                "SELECT body FROM authority WHERE day=?1",
                [day.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw.map(|v| serde_json::from_str(&v)).transpose()?)
    }

    fn may_transition(&self, next: &Selection) -> bool {
        let next_approved = self.eligible_days.as_ref().and_then(|dates| {
            let i = dates.binary_search(&self.selection.day).ok()?;
            dates.get(i + 1)
        });
        self.current
            .as_ref()
            .is_some_and(|s| s.model_sealed && s.eod.is_some() && s.blocked_mark.is_none())
            && next.dataset == self.selection.dataset
            && next.calendar_sha256 == self.selection.calendar_sha256
            && next_approved == Some(&next.day)
            && next.day > self.selection.day
            && next.previous_eligible == [self.selection.previous_eligible[1], self.selection.day]
    }

    fn latch(&mut self, reason: HoldReason, selected_day: NaiveDate) -> Result<Poll> {
        self.poisoned = true;
        if let Some(ref existing) = self.hold {
            return Ok(Poll::Hold(existing.clone()));
        }
        let hold = Hold {
            reason,
            selected_day,
            at_ms: chrono::Utc::now().timestamp_millis(),
        };
        let raw = serde_json::to_string(&hold)?;
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&self.hold_path)?;
        f.write_all(raw.as_bytes())?;
        f.sync_all()?;
        File::open(self.hold_path.parent().context("HOLD parent")?)?.sync_all()?;
        self.hold = Some(hold.clone());
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure!(
            tx.execute(
                "UPDATE checkpoint SET hold=?1 WHERE id=1 AND hold IS NULL",
                [&raw]
            )? == 1,
            "durable HOLD not confirmed; no further admission"
        );
        tx.commit()?;
        let back: String =
            self.db
                .query_row("SELECT hold FROM checkpoint WHERE id=1", [], |r| r.get(0))?;
        ensure!(back == raw, "durable HOLD readback mismatch");
        Ok(Poll::Hold(hold))
    }

    pub(crate) fn admit(
        &mut self,
        selection: &Selection,
        day: &VerifiedDay,
        older: &UsdrubfDay,
        newer: &UsdrubfDay,
    ) -> Result<Poll> {
        ensure!(
            !self.poisoned,
            "ambiguous commit: reopen and validate before resuming"
        );
        let transition = selection != &self.selection;
        ensure!(
            !transition || self.may_transition(selection),
            "previous model session is not sealed"
        );
        ensure!(
            day.binding() == &selection.dataset && day.day()? == selection.day,
            "model day binding"
        );
        let anchors =
            UsdrubfDay::anchors(selection.previous_eligible, selection.day, older, newer)?;
        ensure!(
            &older.binding == day.binding() && &newer.binding == day.binding(),
            "foreign context dataset"
        );
        let plan_sha256 = day.plan_sha256()?;
        let plan = day.labels();
        let first = selection
            .day
            .and_hms_opt(usdrubf::opening(selection.day, 7), 0, 0)
            .context("start")?;
        let last = selection.day.and_hms_opt(23, 40, 0).context("end")?;
        let regular = ((last - first).num_minutes() / 10 + 1) as usize;
        let has_auction = plan
            .first()
            .is_some_and(|p| adapter::local(*p).is_ok_and(|t| t.time() == usdrubf::time(6, 50)));
        let model_plan = &plan[usize::from(has_auction)..];
        ensure!(
            model_plan.len() == regular
                && model_plan
                    .iter()
                    .enumerate()
                    .all(|(i, ms)| adapter::local(*ms)
                        .is_ok_and(|t| t == first + Duration::minutes(i as i64 * 10))),
            "unsupported USDRUBF Plan hours"
        );
        let marks = (0..day.len())
            .map(|i| -> Result<_> {
                let e = day.entry(i)?;
                Ok(Mark {
                    id: e.id.clone(),
                    values_sha256: e.values_sha256.clone(),
                    payload_sha256: digest(e.payload.as_bytes()),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let same = if transition {
            None
        } else {
            self.current.as_ref()
        };
        let cursor = same.map_or(0, |s| s.marks.len());
        if let Some(saved) = same {
            ensure!(
                anchors == saved.anchors
                    && plan_sha256 == saved.plan_sha256
                    && marks.get(..cursor) == Some(saved.marks.as_slice()),
                "known canonical authority changed"
            );
            if let Some(ref eod) = saved.eod {
                ensure!(
                    &day.sealed_authority()? == eod,
                    "known EOD missing or changed"
                );
            }
            if let Some(ref blocked) = saved.blocked_mark {
                ensure!(
                    marks.get(cursor) == Some(blocked),
                    "previously observed empty slot missing or changed"
                );
            }
        }
        let apply = |s: &mut Session, i: usize| -> Result<bool> {
            match day.role(i, Profile::WeekdayOnly)? {
                Role::PreopenContext => {
                    ensure!(has_auction && i == 0, "auction Plan mismatch");
                    Ok(true)
                }
                Role::Regular => match day.model_input(i)? {
                    Input::Bar { bar } => {
                        s.observe(bar)?;
                        Ok(true)
                    }
                    Input::ConfirmedEmpty { .. } => Ok(false),
                },
                Role::ProfileContextOnly => anyhow::bail!("non-model slot"),
            }
        };
        let mut session = if let Some(s) = self.live.as_ref().filter(|_| !transition) {
            s.clone()
        } else {
            let mut s = Session::new(selection.day, older.bars(), newer.bars())?;
            if let Some(saved) = same {
                for i in 0..cursor {
                    ensure!(apply(&mut s, i)?, "non-admissible checkpoint step");
                }
                ensure!(s.state() == saved.state, "checkpoint replay state mismatch");
            }
            s
        };
        let mut next = cursor;
        while next < marks.len() && apply(&mut session, next)? {
            next += 1;
        }
        let blocked = next < marks.len();
        let blocked_mark = marks.get(next).cloned();
        // Canonical EOD continuity is independent of model completeness.
        let eod = day
            .is_sealed()
            .then(|| day.sealed_authority())
            .transpose()?;
        let model_sealed = eod.is_some() && !blocked && session.complete();
        if next != cursor
            || same.and_then(|s| s.eod.as_ref()) != eod.as_ref()
            || same.and_then(|s| s.blocked_mark.as_ref()) != blocked_mark.as_ref()
        {
            let saved = Saved {
                anchors,
                plan_sha256,
                marks: marks[..next].to_vec(),
                state: session.state(),
                eod: eod.clone(),
                blocked_mark,
                model_sealed,
            };
            let value = serde_json::to_vec(&saved)?;
            ensure!(value.len() < MAX_CHECKPOINT, "state growth");
            let tx = self
                .db
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            let previous: Option<(String, Option<Vec<u8>>)> = tx
                .query_row(
                    "SELECT selection,value FROM checkpoint WHERE id=1 AND hold IS NULL",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            ensure!(
                previous
                    == Some((
                        serde_json::to_string(&self.selection)?,
                        self.current_bytes.clone()
                    )),
                "checkpoint compare-and-set"
            );
            for authority in saved.anchors.iter().chain(saved.eod.iter()) {
                let expected = serde_json::to_string(authority)?;
                let key = authority.day.to_string();
                let old: Option<String> = tx
                    .query_row("SELECT body FROM authority WHERE day=?1", [&key], |r| {
                        r.get(0)
                    })
                    .optional()?;
                if let Some(old) = old {
                    ensure!(
                        old == expected,
                        "accepted calendar-context fingerprint changed"
                    );
                } else {
                    tx.execute(
                        "INSERT INTO authority VALUES(?1,?2)",
                        rusqlite::params![key, expected],
                    )?;
                }
            }
            if transition {
                let old = self
                    .current_bytes
                    .as_ref()
                    .context("missing sealed checkpoint")?;
                let old_scope = serde_json::to_string(&self.selection)?;
                let key = self.selection.day.to_string();
                let seal = archive_digest(&old_scope, old)?;
                ensure!(
                    tx.execute(
                        "INSERT INTO history VALUES(?1,?2,?3)",
                        rusqlite::params![key, old_scope, old]
                    )? == 1,
                    "sealed archive commit"
                );
                ensure!(
                    tx.execute(
                        "INSERT INTO history_commit VALUES(?1,?2)",
                        rusqlite::params![key, seal]
                    )? == 1,
                    "sealed commit witness"
                );
            }
            ensure!(
                tx.execute(
                    "UPDATE checkpoint SET selection=?1,value=?2 WHERE id=1",
                    rusqlite::params![serde_json::to_string(selection)?, &value]
                )? == 1,
                "checkpoint write"
            );
            self.poisoned = true;
            #[cfg(test)]
            crash(self.crash_at, "before_commit");
            tx.commit()?;
            #[cfg(test)]
            crash(self.crash_at, "after_commit");
            self.current = Some(saved);
            self.current_bytes = Some(value);
            self.selection = selection.clone();
            self.poisoned = false;
        }
        if self.selection == *selection {
            self.live = self.current.as_ref().map(|_| session);
        }
        if blocked {
            Ok(Poll::WaitModelPolicy {
                advanced: next - cursor,
                cursor: next,
            })
        } else {
            Ok(Poll::Observed {
                advanced: next - cursor,
                cursor: next,
                sealed: model_sealed,
            })
        }
    }
}

#[cfg(test)]
fn crash(selected: Option<&str>, point: &str) {
    if selected == Some(point) {
        // Test-only child; never present in a production build.
        unsafe {
            libc::kill(libc::getpid(), libc::SIGKILL);
        }
        panic!("expected test child SIGKILL");
    }
}
