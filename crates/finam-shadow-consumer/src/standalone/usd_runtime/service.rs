//! Standalone reference consumer. No order command, receipt, gateway lifecycle,
//! auto-init, latch reset, or unreviewed calendar migration.
use super::{Checkpoint, Poll, Selection, UsdrubfReader};
use crate::{
    adapter::{Binding, Profile},
    digest,
};
use anyhow::{ensure, Context, Result};
use chrono::{NaiveDate, Utc};
use finam_shadow_models::usdrubf_reference::{checked_profile, PROFILE_SHA256};
use serde::Deserialize;
use std::{
    fs::OpenOptions,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CalendarBody {
    schema: String,
    profile: String,
    valid_from_ms: i64,
    valid_until_ms: i64,
    sessions: Vec<NaiveDate>,
}

pub(crate) struct Calendar {
    sha256: String,
    body: CalendarBody,
}
impl Calendar {
    pub(crate) fn parse(raw: &[u8], sha: &str) -> Result<Self> {
        ensure!(digest(raw) == sha, "approved calendar byte pin");
        let body: CalendarBody = parse(raw)?;
        ensure!(
            body.schema == "finam.usdrubf.reference-calendar.v1"
                && body.profile == "weekday_only"
                && (3..=128).contains(&body.sessions.len())
                && body.sessions.windows(2).all(|p| p[0] < p[1])
                && body
                    .sessions
                    .iter()
                    .all(|d| Profile::WeekdayOnly.decisions(*d))
                && body.valid_from_ms < body.valid_until_ms,
            "approved calendar shape/profile"
        );
        Ok(Self {
            sha256: sha.to_owned(),
            body,
        })
    }
    fn check(&self, at_ms: i64) -> Result<()> {
        ensure!(
            (self.body.valid_from_ms..self.body.valid_until_ms).contains(&at_ms),
            "calendar not effective"
        );
        Ok(())
    }
    pub(crate) fn selection(&self, dataset: &Binding, day: NaiveDate) -> Result<Selection> {
        let idx = self
            .body
            .sessions
            .binary_search(&day)
            .ok()
            .context("day outside approved calendar")?;
        ensure!(idx >= 2, "two explicitly eligible prior sessions required");
        Ok(Selection {
            dataset: dataset.clone(),
            day,
            previous_eligible: [self.body.sessions[idx - 2], self.body.sessions[idx - 1]],
            calendar_sha256: self.sha256.clone(),
        })
    }
    pub(super) fn between(&self, from: NaiveDate, to: NaiveDate) -> Vec<String> {
        self.body
            .sessions
            .iter()
            .filter(|d| **d >= from && **d < to)
            .map(ToString::to_string)
            .collect()
    }
    pub(super) fn days(&self) -> &[NaiveDate] {
        &self.body.sessions
    }
    fn next(&self, day: NaiveDate) -> Option<NaiveDate> {
        self.body
            .sessions
            .binary_search(&day)
            .ok()
            .and_then(|i| self.body.sessions.get(i + 1).copied())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    schema: String,
    dataset: Binding,
    profile_sha256: String,
    calendar_file: PathBuf,
    calendar_sha256: String,
    redis_secret_file: PathBuf,
    state_file: PathBuf,
    first_model_day: NaiveDate,
    poll_ms: u64,
    max_db_bytes: u64,
}

fn private(path: &Path, bound: u64) -> Result<Vec<u8>> {
    ensure!(path.is_absolute(), "absolute private input required");
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let m = f.metadata()?;
    ensure!(
        m.is_file()
            && m.uid() == unsafe { libc::geteuid() }
            && m.mode() & 0o777 == 0o600
            && m.nlink() == 1
            && m.len() <= bound,
        "owner0600 bounded regular input required"
    );
    let mut raw = Vec::new();
    f.take(bound + 1).read_to_end(&mut raw)?;
    ensure!(raw.len() as u64 <= bound, "private input byte cap");
    Ok(raw)
}
fn parse<T: serde::de::DeserializeOwned>(raw: &[u8]) -> Result<T> {
    Ok(serde_json::from_value(
        crate::strict::parse(std::str::from_utf8(raw)?)
            .map_err(|_| anyhow::anyhow!("malformed standalone input"))?,
    )?)
}

impl Config {
    fn read(path: &Path) -> Result<Self> {
        let c: Self = parse(&private(path, 65536)?)?;
        ensure!(
            c.schema == "finam.usdrubf.reference-consumer.v1"
                && c.profile_sha256 == PROFILE_SHA256
                && (1000..=10000).contains(&c.poll_ms)
                && (16 * 1024 * 1024..=1024 * 1024 * 1024).contains(&c.max_db_bytes)
                && c.state_file.is_absolute(),
            "USDRUBF standalone config pins"
        );
        c.dataset.validate()?;
        checked_profile()?;
        Ok(c)
    }
    fn calendar(&self) -> Result<Calendar> {
        Calendar::parse(&private(&self.calendar_file, 65536)?, &self.calendar_sha256)
    }
    fn redis(&self) -> Result<String> {
        let url = String::from_utf8(private(&self.redis_secret_file, 4096)?)?
            .trim()
            .to_owned();
        let info = redis::Client::open(url.as_str())
            .map_err(|_| anyhow::anyhow!("invalid dedicated Redis credential reference"))?;
        let info = info.get_connection_info();
        ensure!(
            info.redis
                .username
                .as_ref()
                .is_some_and(|v| !v.is_empty() && v != "default")
                && info.redis.password.as_ref().is_some_and(|v| !v.is_empty()),
            "dedicated Redis read-only identity required"
        );
        Ok(url)
    }
}

pub(crate) struct Runtime {
    calendar: Calendar,
    redis_url: String,
    selected: UsdrubfReader,
    candidate: Option<UsdrubfReader>,
    pub(crate) journal: Checkpoint,
}
impl Runtime {
    pub(crate) fn new(calendar: Calendar, url: String, journal: Checkpoint) -> Result<Self> {
        Ok(Self {
            selected: UsdrubfReader::new(url.clone(), journal.selection.clone())?,
            candidate: None,
            calendar,
            redis_url: url,
            journal,
        })
    }

    pub(crate) async fn poll(&mut self, model_date: NaiveDate) -> Result<Poll> {
        if self.journal.hold.is_some()
            || !self
                .journal
                .current
                .as_ref()
                .is_some_and(|s| s.model_sealed)
        {
            let r = self.selected.poll(&mut self.journal).await?;
            return Ok(r);
        }
        // On reopen, prove the sealed session and its exact previous anchors
        // before any transition; dynamic relabeling on resume is forbidden.
        if self.journal.live.is_none() {
            return self.selected.poll(&mut self.journal).await;
        }
        let Some(next) = self
            .calendar
            .next(self.journal.selection.day)
            .filter(|d| *d <= model_date)
        else {
            return self.selected.wait_session(&mut self.journal).await;
        };
        if self.candidate.is_none() {
            let s = self
                .calendar
                .selection(&self.journal.selection.dataset, next)?;
            self.candidate = Some(UsdrubfReader::new(self.redis_url.clone(), s)?);
        }
        let r = self
            .candidate
            .as_mut()
            .unwrap()
            .poll(&mut self.journal)
            .await?;
        if self.journal.selection.day == next {
            self.selected = self.candidate.take().unwrap();
        }
        Ok(r)
    }
}

#[cfg(test)]
pub(crate) async fn transition_fixture(
    calendar: Calendar,
    url: String,
    journal: Checkpoint,
    date: NaiveDate,
) -> Result<(Poll, Checkpoint)> {
    let mut r = Runtime::new(calendar, url, journal)?;
    // At reopen the first poll re-proves the old sealed session.
    let first = r.poll(date).await?;
    let out = if matches!(first, Poll::Observed { sealed: true, .. }) {
        r.poll(date).await?
    } else {
        first
    };
    Ok((out, r.journal))
}

pub async fn command(
    action: &str,
    path: &Path,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> Result<()> {
    let cfg = Config::read(path)?;
    let calendar = cfg.calendar()?;
    calendar.check(Utc::now().timestamp_millis())?;
    let selected = calendar.selection(&cfg.dataset, cfg.first_model_day)?;
    let url = cfg.redis()?;
    match action {
        "check-config" => {
            UsdrubfReader::new(url, selected)?;
            Ok(())
        }
        "init" => {
            Checkpoint::open_for_calendar(&cfg.state_file, selected, true, &calendar)?;
            Ok(())
        }
        "run" => {
            let journal =
                Checkpoint::open_for_calendar(&cfg.state_file, selected, false, &calendar)?;
            let mut r = Runtime::new(calendar, url, journal)?;
            let mut last = None;
            loop {
                if *stop.borrow() {
                    return Ok(());
                }
                let at = Utc::now().timestamp_millis();
                r.calendar.check(at)?;
                ensure!(
                    std::fs::metadata(&cfg.state_file)?.len() <= cfg.max_db_bytes,
                    "local checkpoint capacity"
                );
                let day = crate::adapter::local(at)?.date();
                let next = if day < r.journal.selection.day && r.journal.hold.is_none() {
                    Poll::WaitSession
                } else {
                    tokio::select! {biased; _=stop.changed()=>return Ok(()), result=r.poll(day)=>result?}
                };
                let status = match &next {
                    Poll::WaitContext => "WAIT_CONTEXT",
                    Poll::WaitPlan => "WAIT_PLAN",
                    Poll::WaitRedis => "WAIT_REDIS",
                    Poll::WaitSession => "WAIT_SESSION",
                    Poll::SnapshotChanged => "WAIT_COHERENT_SNAPSHOT",
                    Poll::Observed { sealed: true, .. } => "REFERENCE_SESSION_SEALED",
                    Poll::Observed { .. } => "REFERENCE_OBSERVED",
                    Poll::WaitModelPolicy { .. } => "WAIT_MODEL_POLICY",
                    Poll::Hold(_) => "DURABLE_HOLD",
                };
                let progress = (
                    status,
                    r.journal.selection.day,
                    r.journal.current.as_ref().map(|s| s.marks.len()),
                );
                if last != Some(progress) {
                    println!(
                        "{}",
                        serde_json::json!({"event":status,"model_day":progress.1,"cursor":progress.2,
                        "hold":r.journal.hold,"instrument":"usdrubf","reference_only":true,"live_credit":false,"orders":false})
                    );
                    last = Some(progress);
                }
                if matches!(next, Poll::Hold(_)) {
                    anyhow::bail!("durable HOLD; explicit investigation required");
                }
                tokio::select! {biased; _=stop.changed()=>return Ok(()), _=tokio::time::sleep(Duration::from_millis(cfg.poll_ms))=>{}}
            }
        }
        _ => anyhow::bail!("unsupported standalone action"),
    }
}
