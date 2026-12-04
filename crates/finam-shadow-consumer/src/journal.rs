//! Per-binding/profile reference journal. No network, live admission or dispatch.
//! Commit input identity/disposition/model/cursor/dedup/outcomes atomically.
use crate::{
    adapter::{self, Binding, DayAuthority, DayExport, Profile, Role, VerifiedDay},
    digest,
};
use anyhow::{ensure, Context, Result};
use finam_shadow_models::reference::{ModelPolicyWait, ReferenceSession, PROFILE_SHA256};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::OpenOptions,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    time::Duration,
};

#[derive(Debug, thiserror::Error)]
#[error("reference binding BLOCKED; explicit investigation required: {0}")]
pub struct BindingError(String);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub binding: Binding,
    pub profile: Profile,
    pub model_profile_sha256: String,
    pub adapter_version: String,
}
impl Identity {
    fn validate(&self) -> Result<()> {
        self.binding.validate()?;
        ensure!(
            self.model_profile_sha256 == PROFILE_SHA256
                && self.adapter_version == "imoexf-reference-v1",
            "model/adapter identity"
        );
        Ok(())
    }
}
pub struct Journal {
    conn: Connection,
    identity: Identity,
    identity_raw: String,
    revision: u64,
    generation: u64,
    poisoned: bool,
    authority_connection: Option<u64>,
    _lock: std::fs::File,
    #[cfg(test)]
    pub(crate) crash_at: Option<&'static str>,
}
type SessionRow = (
    String,
    String,
    usize,
    Option<Vec<u8>>,
    bool,
    String,
    Option<String>,
);
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Commit {
    pub committed: usize,
    pub already_committed: usize,
    pub generation: u64,
    pub sealed: bool,
    pub mode: String,
    pub live_credit: bool,
}
fn protected(path: &Path) -> Result<()> {
    let p = path.parent().context("state parent")?;
    let m = std::fs::symlink_metadata(p)?;
    ensure!(
        m.is_dir()
            && !m.file_type().is_symlink()
            && m.uid() == unsafe { libc::geteuid() }
            && m.mode() & 0o777 == 0o700,
        "private owner700 state directory required"
    );
    if path.exists() {
        let m = std::fs::symlink_metadata(path)?;
        ensure!(
            m.is_file()
                && !m.file_type().is_symlink()
                && m.uid() == unsafe { libc::geteuid() }
                && m.mode() & 0o777 == 0o600
                && m.nlink() == 1,
            "private owner600 checkpoint required"
        );
    }
    Ok(())
}
impl Journal {
    pub fn create(path: &Path, identity: Identity) -> Result<Self> {
        identity.validate()?;
        protected(path)?;
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)?;
        file.sync_all()?;
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA synchronous=FULL; PRAGMA journal_mode=DELETE; PRAGMA user_version=2;
            CREATE TABLE meta(id INTEGER PRIMARY KEY CHECK(id=1),identity TEXT NOT NULL,revision INTEGER NOT NULL,hold TEXT);
            CREATE TABLE starts(generation INTEGER PRIMARY KEY,started_ms INTEGER NOT NULL,live_from_ms INTEGER NOT NULL);
            CREATE TABLE sessions(day TEXT PRIMARY KEY,plan_sha TEXT NOT NULL,calendar_sha TEXT NOT NULL,cursor INTEGER NOT NULL,checkpoint BLOB,state TEXT NOT NULL,sealed INTEGER NOT NULL,contexts TEXT NOT NULL,eod_authority TEXT);
            CREATE TABLE inputs(day TEXT NOT NULL,slot_index INTEGER NOT NULL,id TEXT NOT NULL,values_sha TEXT NOT NULL,payload_sha TEXT NOT NULL,disposition TEXT NOT NULL,admitted_ms INTEGER NOT NULL,generation INTEGER NOT NULL,outcome TEXT NOT NULL,PRIMARY KEY(day,slot_index));")?;
        conn.execute(
            "INSERT INTO meta VALUES(1,?1,0,NULL)",
            [serde_json::to_string(&identity)?],
        )?;
        conn.close().map_err(|(_, e)| e)?;
        std::fs::File::open(path.parent().unwrap())?.sync_all()?;
        Self::open(path, identity)
    }
    pub fn open(path: &Path, identity: Identity) -> Result<Self> {
        identity.validate()?;
        protected(path)?;
        ensure!(
            path.is_file(),
            "missing checkpoint; explicit create required"
        );
        let lock_path = path.with_extension("reference-writer.lock");
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&lock_path)?;
        ensure!(
            unsafe {
                libc::flock(
                    std::os::fd::AsRawFd::as_raw_fd(&lock),
                    libc::LOCK_EX | libc::LOCK_NB,
                )
            } == 0,
            "consumer writer already active"
        );
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.busy_timeout(Duration::from_secs(2))?;
        ensure!(
            conn.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))? == 2,
            "R1 checkpoint schema required; no implicit R0 migration"
        );
        conn.execute_batch("PRAGMA synchronous=FULL; PRAGMA journal_mode=DELETE;")?;
        ensure!(
            conn.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok",
            "SQLite integrity"
        );
        let expected = serde_json::to_string(&identity)?;
        let (raw, revision, hold): (String, u64, Option<String>) = conn.query_row(
            "SELECT identity,revision,hold FROM meta WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        ensure!(
            raw == expected && hold.is_none(),
            "foreign/held reference binding"
        );
        let journal = Self {
            conn,
            identity,
            identity_raw: raw,
            revision,
            generation: 0,
            poisoned: false,
            authority_connection: None,
            _lock: lock,
            #[cfg(test)]
            crash_at: None,
        };
        journal.validate_state()?;
        Ok(journal)
    }
    fn validate_state(&self) -> Result<()> {
        self.validate_rows(None)
    }
    fn validate_rows(&self, only_day: Option<&str>) -> Result<()> {
        let mut q = self
            .conn
            .prepare("SELECT day,cursor,checkpoint,state,contexts,eod_authority,sealed FROM sessions WHERE (?1 IS NULL OR day=?1) ORDER BY day")?;
        let rows = q.query_map([only_day], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, usize>(1)?,
                r.get::<_, Option<Vec<u8>>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, bool>(6)?,
            ))
        })?;
        let mut total = 0;
        for row in rows {
            let (day, cursor, checkpoint, state, contexts, eod, sealed) = row?;
            let deps: Vec<DayAuthority> = serde_json::from_str(&contexts)?;
            ensure!(deps.len() <= 2, "context dependency bound");
            if let Some(raw) = &eod {
                let e: DayAuthority = serde_json::from_str(raw)?;
                ensure!(e.day.to_string() == day, "foreign EOD authority");
            }
            ensure!(
                !sealed || eod.is_some(),
                "sealed session lost its EOD authority"
            );
            ensure!(cursor <= 144, "cursor bound");
            let mut inputs=self.conn.prepare("SELECT slot_index,disposition,outcome,id,payload_sha,generation,admitted_ms FROM inputs WHERE day=?1 ORDER BY slot_index")?;
            let rows = inputs.query_map([&day], |r| {
                Ok((
                    r.get::<_, usize>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, u64>(5)?,
                    r.get::<_, i64>(6)?,
                ))
            })?;
            let mut regular = 0;
            let mut count = 0;
            for row in rows {
                let (index, disposition, outcome, id, payload_sha, generation, admitted) = row?;
                ensure!(index == count, "checkpoint cursor/dedup gap");
                let v: Value = serde_json::from_str(&outcome)?;
                ensure!(
                    v["mode"] == "reference_counterfactual"
                        && v["live_credit"] == false
                        && v["order_emission_allowed"] == false
                        && v["source_id"] == id
                        && v["source_payload_sha256"] == payload_sha
                        && v["generation"].as_u64() == Some(generation)
                        && v["role"] == disposition,
                    "invalid reference disposition"
                );
                ensure!(
                    ["regular", "preopen_context", "profile_context_only"]
                        .contains(&disposition.as_str()),
                    "unknown role"
                );
                let started: i64 = self.conn.query_row(
                    "SELECT started_ms FROM starts WHERE generation=?1",
                    [generation],
                    |r| r.get(0),
                )?;
                ensure!(started <= admitted, "admission before actual START");
                if disposition == "regular" {
                    regular += 1;
                }
                count += 1;
            }
            ensure!(count == cursor, "checkpoint advanced ahead of inputs");
            total += count;
            if let Some(raw) = checkpoint {
                let saved: Value = serde_json::from_slice(&raw)?;
                ensure!(
                    deps.len() == 2,
                    "model checkpoint lacks exact context dependencies"
                );
                for (key, dep) in ["previous", "previous2"].into_iter().zip(&deps) {
                    ensure!(
                        saved[key]["day"] == dep.day.to_string()
                            && saved[key]["source_sha256"] == dep.canonical_sha256,
                        "checkpoint/context authority mismatch"
                    );
                }
                let model = ReferenceSession::restore(&raw)?;
                ensure!(
                    model.state()? == serde_json::from_str::<Value>(&state)?
                        && model.state()?["regular_slots_accounted"].as_u64() == Some(regular),
                    "state/cursor mismatch"
                );
            } else {
                ensure!(
                    regular == 0 && deps.is_empty(),
                    "context-only session cannot have model decisions"
                );
            }
        }
        if only_day.is_some() {
            total = self
                .conn
                .query_row("SELECT COUNT(*) FROM inputs", [], |r| r.get(0))?;
        }
        ensure!(
            total == self.revision as usize,
            "global revision/dedup mismatch"
        );
        Ok(())
    }
    /// Actual START obtains its own clock and durable generation. No replay can
    /// reuse an old cutover as authority; timing remains closed in this V1 slice.
    pub fn start(&mut self) -> Result<u64> {
        ensure!(!self.poisoned, "reference binding blocked");
        self.validate_state()?;
        self.authority_connection = None;
        let at = chrono::Utc::now().timestamp_millis();
        let from = at.checked_add(599999).context("clock")?.div_euclid(600000) * 600000;
        let last: Option<i64> =
            self.conn
                .query_row("SELECT MAX(started_ms) FROM starts", [], |r| r.get(0))?;
        ensure!(
            last.map_or(true, |last| at >= last),
            "start clock regression"
        );
        self.conn.execute(
            "INSERT INTO starts(started_ms,live_from_ms) VALUES(?1,?2)",
            params![at, from],
        )?;
        self.generation = self.conn.last_insert_rowid() as u64;
        Ok(self.generation)
    }
    pub fn consume_export(
        &mut self,
        raw: DayExport,
        expected_sessions: &[chrono::NaiveDate],
        contexts: &[VerifiedDay],
    ) -> Result<Commit> {
        ensure!(
            !self.poisoned && self.generation > 0,
            "binding blocked/not started"
        );
        let result = VerifiedDay::validate(&self.identity.binding, raw).and_then(|day| {
            self.check_calendar(expected_sessions)?;
            if self.authority_connection.is_none() {
                let mut supplied = contexts.to_vec();
                supplied.push(day.clone());
                self.accept_authorities(&supplied, 0)?;
            }
            self.consume(&day, expected_sessions, contexts)
        });
        match result {
            Ok(commit) => Ok(commit),
            Err(error) if error.downcast_ref::<ModelPolicyWait>().is_some() => Err(error),
            Err(error) => {
                self.poisoned = true;
                // No raw source data or credentials in the latch. If persistence
                // fails, in-memory poison remains and this instance cannot continue.
                let saved = self.conn.execute(
                    "UPDATE meta SET hold='REFERENCE_BINDING_BLOCKED' WHERE id=1",
                    [],
                );
                Err(BindingError(format!("{error:#}; durable_latch={}", saved.is_ok())).into())
            }
        }
    }
    fn consume(
        &mut self,
        day: &VerifiedDay,
        expected_sessions: &[chrono::NaiveDate],
        contexts: &[VerifiedDay],
    ) -> Result<Commit> {
        ensure!(
            day.binding() == &self.identity.binding
                && contexts
                    .iter()
                    .all(|c| c.binding() == &self.identity.binding),
            "foreign day/context"
        );
        let date = day.day()?;
        for context in contexts {
            let d = context.day()?.to_string();
            let old: Option<(String, usize)> = self
                .conn
                .query_row(
                    "SELECT plan_sha,cursor FROM sessions WHERE day=?1",
                    [&d],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((plan, count)) = old {
                ensure!(
                    plan == context.plan_sha256()? && context.len() >= count,
                    "changed known context Plan"
                );
                for index in 0..count {
                    let old:(String,String,String)=self.conn.query_row("SELECT id,values_sha,payload_sha FROM inputs WHERE day=?1 AND slot_index=?2",params![d,index],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
                    let e = context.entry(index)?;
                    ensure!(
                        old == (
                            e.id.clone(),
                            e.values_sha256.clone(),
                            digest(e.payload.as_bytes())
                        ),
                        "known context prefix changed"
                    );
                }
            }
        }
        let key = date.to_string();
        let plan = day.plan_sha256()?;
        // Append-only future calendar extension cannot rebind an accepted past.
        let calendar = digest(&serde_json::to_vec(
            &expected_sessions
                .iter()
                .filter(|d| **d <= date)
                .collect::<Vec<_>>(),
        )?);
        let prior: Option<SessionRow> = self
            .conn
            .query_row(
                "SELECT plan_sha,calendar_sha,cursor,checkpoint,sealed,contexts,eod_authority FROM sessions WHERE day=?1",
                [&key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?,r.get(5)?,r.get(6)?)),
            )
            .optional()?;
        if prior.is_none() {
            // A warmup date need not have its own sessions row. Bind newly
            // selected contexts against every previously accepted dependency,
            // not just modeled-session prefixes or the latest cached proof.
            self.check_context_authorities(contexts)?;
        }
        let eod_authority = day
            .is_sealed()
            .then(|| day.sealed_authority())
            .transpose()?
            .map(|v| serde_json::to_string(&v))
            .transpose()?;
        let (mut cursor, mut model, was_sealed) =
            if let Some((p, c, cursor, raw, sealed, _deps, known_eod)) = prior {
                ensure!(
                    !sealed || known_eod.is_some(),
                    "sealed-state/EOD authority regression"
                );
                if let Some(known) = &known_eod {
                    ensure!(
                        Some(known) == eod_authority.as_ref(),
                        "previously accepted EOD disappeared/changed"
                    );
                }
                if known_eod.is_none() && eod_authority.is_some() {
                    self.conn.execute(
                        "UPDATE sessions SET eod_authority=?2 WHERE day=?1",
                        params![key, eod_authority],
                    )?;
                    self.authority_connection = None;
                }
                ensure!(
                    p == plan && c == calendar && day.len() >= cursor,
                    "changed Plan/calendar or missing known canonical"
                );
                for index in 0..cursor {
                    let old: (String, String, String) = self.conn.query_row(
                    "SELECT id,values_sha,payload_sha FROM inputs WHERE day=?1 AND slot_index=?2",
                    params![key, index],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )?;
                    let e = day.entry(index)?;
                    ensure!(
                        old == (
                            e.id.clone(),
                            e.values_sha256.clone(),
                            digest(e.payload.as_bytes())
                        ),
                        "canonical prefix changed"
                    );
                }
                (
                    cursor,
                    raw.map(|b| ReferenceSession::restore(&b)).transpose()?,
                    sealed,
                )
            } else {
                ensure!(
                    self.conn.query_row(
                        "SELECT COUNT(*) FROM sessions WHERE sealed=0",
                        [],
                        |r| { r.get::<_, usize>(0) }
                    )? == 0,
                    "previous session unresolved"
                );
                let last: Option<String> =
                    self.conn
                        .query_row("SELECT MAX(day) FROM sessions", [], |r| r.get(0))?;
                ensure!(
                    last.as_ref().map_or(true, |last| last < &key),
                    "session order regression"
                );
                let mut dependencies = vec![];
                let model = if self.identity.profile.decisions(date) {
                    let (a, b) = adapter::context_anchors(
                        date,
                        self.identity.profile,
                        expected_sessions,
                        contexts,
                    )?;
                    for anchor in [&a, &b] {
                        let source = contexts
                            .iter()
                            .find(|c| c.day().ok() == Some(anchor.day))
                            .context("exact selected dependency")?;
                        dependencies.push(source.sealed_authority()?);
                    }
                    Some(ReferenceSession::new(date, a, b)?)
                } else {
                    None
                };
                let state = state(&model)?;
                self.conn.execute(
                    "INSERT INTO sessions VALUES(?1,?2,?3,0,?4,?5,0,?6,?7)",
                    params![
                        key,
                        plan,
                        calendar,
                        checkpoint(&model)?,
                        serde_json::to_string(&state)?,
                        serde_json::to_string(&dependencies)?,
                        eod_authority
                    ],
                )?;
                (0, model, false)
            };
        let already = cursor;
        let mut committed = 0;
        while cursor < day.len() {
            let role = day.role(cursor, self.identity.profile)?;
            let mut staged = model.clone();
            let before = state(&model)?;
            if role == Role::Regular {
                staged
                    .as_mut()
                    .context("reference context not ready")?
                    .observe(day.model_input(cursor)?)?;
            }
            let after = state(&staged)?;
            let marks = marks(&before, &after)?;
            let entry = day.entry(cursor)?;
            let at = chrono::Utc::now().timestamp_millis();
            ensure!(at >= day.open_ms(cursor)? + 600000, "unclosed source");
            let outcome = json!({"mode":"reference_counterfactual","live_credit":false,"order_emission_allowed":false,"source_id":entry.id,
                "source_payload_sha256":digest(entry.payload.as_bytes()),"role":role,"marks":marks,"state_sha256":digest(&serde_json::to_vec(&after)?),"generation":self.generation});
            let tx = self
                .conn
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            let live: (String, u64, Option<String>) = tx.query_row(
                "SELECT identity,revision,hold FROM meta WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            ensure!(
                live == (self.identity_raw.clone(), self.revision, None),
                "stale/held reference transaction"
            );
            let role = serde_json::to_value(role)?.as_str().unwrap().to_string();
            tx.execute(
                "INSERT INTO inputs VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![
                    key,
                    cursor,
                    entry.id,
                    entry.values_sha256,
                    digest(entry.payload.as_bytes()),
                    role,
                    at,
                    self.generation,
                    serde_json::to_string(&outcome)?
                ],
            )?;
            tx.execute(
                "UPDATE sessions SET cursor=?2,checkpoint=?3,state=?4 WHERE day=?1",
                params![
                    key,
                    cursor + 1,
                    checkpoint(&staged)?,
                    serde_json::to_string(&after)?
                ],
            )?;
            tx.execute("UPDATE meta SET revision=revision+1 WHERE id=1", [])?;
            self.poisoned = true;
            #[cfg(test)]
            test_fault(self.crash_at, "before_commit", cursor);
            tx.commit()?;
            #[cfg(test)]
            test_fault(self.crash_at, "after_commit", cursor);
            self.poisoned = false;
            self.revision += 1;
            cursor += 1;
            committed += 1;
            model = staged;
        }
        let sealed = if day.is_sealed() {
            if !model.as_ref().map_or(true, ReferenceSession::complete) {
                return Err(ModelPolicyWait("EOD model unresolved; no fabricated flatten").into());
            }
            self.conn
                .execute("UPDATE sessions SET sealed=1 WHERE day=?1", [&key])?;
            if !was_sealed {
                self.authority_connection = None;
            }
            true
        } else {
            was_sealed
        };
        self.validate_rows(Some(&key))?;
        Ok(Commit {
            committed,
            already_committed: already,
            generation: self.generation,
            sealed,
            mode: "reference_counterfactual".into(),
            live_credit: false,
        })
    }
    pub fn session_state(&self, day: chrono::NaiveDate) -> Result<Value> {
        let raw: String = self.conn.query_row(
            "SELECT state FROM sessions WHERE day=?1",
            [day.to_string()],
            |r| r.get(0),
        )?;
        Ok(serde_json::from_str(&raw)?)
    }
    pub fn latest_day(&self) -> Result<Option<(chrono::NaiveDate, bool)>> {
        let row: Option<(String, bool)> = self
            .conn
            .query_row(
                "SELECT day,sealed FROM sessions ORDER BY day DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(d, s)| Ok((d.parse()?, s))).transpose()
    }
    pub fn contains_day(&self, day: chrono::NaiveDate) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM sessions WHERE day=?1",
            [day.to_string()],
            |r| r.get::<_, usize>(0),
        )? == 1)
    }
    /// Bounded restart/transition dependencies of the latest checkpoint, not a
    /// full historical scan on every poll. Reconnect invalidates this cache.
    pub fn authority_check_due(&self, connection: u64) -> bool {
        self.authority_connection != Some(connection)
    }
    pub fn check_calendar(&mut self, sessions: &[chrono::NaiveDate]) -> Result<()> {
        let latest: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT day,calendar_sha FROM sessions ORDER BY day DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((day, accepted)) = latest {
            let day: chrono::NaiveDate = day.parse()?;
            let actual = digest(&serde_json::to_vec(
                &sessions.iter().filter(|d| **d <= day).collect::<Vec<_>>(),
            )?);
            if actual != accepted {
                self.block()?;
                return Err(BindingError("accepted past calendar changed".into()).into());
            }
        }
        Ok(())
    }
    pub fn required_authorities(&self) -> Result<Vec<DayAuthority>> {
        let row: Option<(String, Option<String>)> = self
            .conn
            .query_row(
                "SELECT contexts,eod_authority FROM sessions ORDER BY day DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((contexts, eod)) = row else {
            return Ok(vec![]);
        };
        let mut deps: Vec<DayAuthority> = serde_json::from_str(&contexts)?;
        if let Some(raw) = eod {
            deps.push(serde_json::from_str(&raw)?);
        }
        ensure!(deps.len() <= 3, "authority dependency bound");
        Ok(deps)
    }
    /// Only on context selection/new-session admission. Local metadata scan;
    /// no remote history fetch or numerical replay on ordinary same-day polls.
    pub fn check_context_authorities(&mut self, days: &[VerifiedDay]) -> Result<()> {
        let checked = (|| -> Result<()> {
            let mut query = self
                .conn
                .prepare("SELECT contexts,eod_authority FROM sessions ORDER BY day")?;
            let rows = query.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            })?;
            for row in rows {
                let (contexts, eod) = row?;
                let mut known: Vec<DayAuthority> = serde_json::from_str(&contexts)?;
                if let Some(eod) = eod {
                    known.push(serde_json::from_str(&eod)?);
                }
                ensure!(known.len() <= 3, "authority dependency bound");
                for accepted in known {
                    for day in days {
                        if day.day()? == accepted.day {
                            ensure!(
                                day.binding() == &self.identity.binding
                                    && day.sealed_authority()? == accepted,
                                "selected context contradicts previously accepted authority"
                            );
                        }
                    }
                }
            }
            Ok(())
        })();
        if let Err(error) = checked {
            self.block()?;
            return Err(BindingError(error.to_string()).into());
        }
        Ok(())
    }
    pub fn accept_authorities(&mut self, days: &[VerifiedDay], connection: u64) -> Result<()> {
        let checked = (|| -> Result<()> {
            for required in self.required_authorities()? {
                let candidates: Vec<_> = days
                    .iter()
                    .filter(|d| d.day().ok() == Some(required.day))
                    .collect();
                ensure!(
                    candidates.len() == 1,
                    "accepted context/EOD missing or ambiguous"
                );
                ensure!(
                    candidates[0].binding() == &self.identity.binding
                        && candidates[0].sealed_authority()? == required,
                    "accepted context/EOD changed or unsealed"
                );
            }
            Ok(())
        })();
        if let Err(error) = checked {
            self.block()?;
            return Err(BindingError(error.to_string()).into());
        }
        self.authority_connection = Some(connection);
        Ok(())
    }
    pub fn block(&mut self) -> Result<()> {
        self.poisoned = true;
        self.conn.execute(
            "UPDATE meta SET hold='READER_BINDING_BLOCKED' WHERE id=1",
            [],
        )?;
        Ok(())
    }
}
fn checkpoint(model: &Option<ReferenceSession>) -> Result<Option<Vec<u8>>> {
    model.as_ref().map(ReferenceSession::checkpoint).transpose()
}
#[cfg(test)]
fn test_fault(selected: Option<&str>, stage: &str, cursor: usize) {
    if selected != Some(stage) {
        return;
    }
    if let Ok(path) = std::env::var("FINAM_CONSUMER_CRASH_READY") {
        if cursor != 2 {
            return;
        }
        std::fs::write(path, stage).unwrap();
        loop {
            std::thread::park_timeout(Duration::from_secs(1));
        }
    } else {
        panic!("synthetic transaction boundary {stage}");
    }
}
fn state(model: &Option<ReferenceSession>) -> Result<Value> {
    model.as_ref().map_or_else(
        || Ok(json!({"mode":"reference_context_only","live_credit":false})),
        ReferenceSession::state,
    )
}
fn marks(before: &Value, after: &Value) -> Result<Vec<Value>> {
    let mut out = vec![];
    for kind in ["events", "trades"] {
        if let Some(new) = after["model"][kind].as_array() {
            let old = before["model"][kind].as_array().context("mark prefix")?;
            ensure!(new.starts_with(old), "model mark prefix changed");
            out.extend(
                new[old.len()..]
                    .iter()
                    .map(|v| json!({"kind":kind,"value":v,"counterfactual":true})),
            );
        }
    }
    Ok(out)
}
