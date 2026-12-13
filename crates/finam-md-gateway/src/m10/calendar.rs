use crate::{digest, Error, Result};
use broker_finam::{PrimaryScheduleSnapshotV1, ShadowInstrument};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plan {
    pub schema: String,
    pub instrument: ShadowInstrument,
    pub day_start_ms: i64,
    pub labels: Vec<i64>,
    pub calendar: PrimaryScheduleSnapshotV1,
    pub admitted_at_ms: i64,
}
#[derive(Clone)]
pub(crate) struct Calendar {
    pub days: BTreeMap<i64, Vec<i64>>,
    snapshot: PrimaryScheduleSnapshotV1,
    instrument: ShadowInstrument,
    admitted: i64,
    windows: Vec<(i64, i64, u8)>,
}
pub(crate) fn day_start(ms: i64) -> Result<i64> {
    if ms < 86400000 || DateTime::<Utc>::from_timestamp_millis(ms).is_none() {
        return Err(Error::Calendar);
    }
    Ok((ms + 10800000).div_euclid(86400000) * 86400000 - 10800000)
}
impl Calendar {
    pub(crate) fn authority(&self, now: i64) -> Result<crate::availability::Authority> {
        self.fresh(now)?;
        use crate::availability::{Authority, Phase};
        let interval = self.windows.iter().find(|(a, b, _)| *a <= now && now < *b);
        Ok(Authority {
            phase: match interval.map(|w| w.2) {
                Some(0) => Phase::Quiet,
                Some(1) => Phase::Trading,
                Some(2) => Phase::Auction,
                _ => Phase::Unknown,
            },
            evaluated_at_ms: now,
            received_at_ms: Some(self.snapshot.received_at.timestamp_millis()),
            valid_until_ms: Some(self.snapshot.received_at.timestamp_millis() + 86400000),
            interval: interval.map(|w| (w.0, w.1)),
            schedule_sha256: Some(self.snapshot.response_sha256.clone()),
        })
    }
    /// Only positively covered CLOSED/CLEARING time may be omitted. Unknown
    /// gaps still require REST proof, and known overlap is never skipped.
    pub(crate) fn closed_m1(&self, open: i64, close: i64, now: i64) -> bool {
        self.fresh(now).is_ok()
            && close == open + 60000
            && self
                .windows
                .iter()
                .any(|&(a, b, k)| k == 0 && a <= open && close <= b)
    }
    pub fn admit(
        snapshot: PrimaryScheduleSnapshotV1,
        i: ShadowInstrument,
        now: i64,
    ) -> Result<Self> {
        let (days, windows) = admit_windows(&snapshot, i.venue_symbol(), now)?;
        Ok(Self {
            days,
            snapshot,
            instrument: i,
            admitted: now,
            windows,
        })
    }
}

type AdmittedWindows = (BTreeMap<i64, Vec<i64>>, Vec<(i64, i64, u8)>);
fn admit_windows(
    snapshot: &PrimaryScheduleSnapshotV1,
    venue_symbol: &str,
    now: i64,
) -> Result<AdmittedWindows> {
    let received = snapshot.received_at.timestamp_millis();
    if snapshot.endpoint != format!("https://api.finam.ru/v1/assets/{}/schedule", venue_symbol)
        || snapshot.symbol != venue_symbol
        || snapshot.status != 200
        || !snapshot.transport_complete
        || snapshot.requested_at > snapshot.received_at
        || received > now
        || now - received > 86400000
        || snapshot.received_at - snapshot.requested_at > chrono::Duration::seconds(5)
        || snapshot.raw_body.len() > 65536
        || snapshot.raw_body.is_empty()
        || snapshot
            .declared_body_bytes
            .is_some_and(|n| n != snapshot.raw_body.len() as u64)
        || snapshot.response_sha256 != digest(snapshot.raw_body.as_bytes())
    {
        return Err(Error::Calendar);
    }
    let value = crate::protocol::strict::parse(&snapshot.raw_body).map_err(|_| Error::Calendar)?;
    if !value
        .get("sessions")
        .is_some_and(serde_json::Value::is_array)
    {
        return Err(Error::Calendar);
    }
    let raw: broker_finam::dto::AssetScheduleResponse =
        serde_json::from_value(value).map_err(|_| Error::Calendar)?;
    if raw.symbol != venue_symbol || raw.sessions.is_empty() || raw.sessions.len() > 512 {
        return Err(Error::Calendar);
    }
    let mut windows = Vec::new();
    for s in raw.sessions {
        let kind = match s.session_type.as_deref() {
            Some("EARLY_TRADING" | "CORE_TRADING" | "LATE_TRADING") => 1,
            Some("OPENING_AUCTION" | "CLOSING_AUCTION") => 2,
            Some("CLOSED" | "CLEARING") => 0,
            _ => return Err(Error::Calendar),
        };
        let interval = s.interval.ok_or(Error::Calendar)?;
        let parse = |v: Option<String>| -> Result<i64> {
            let v = DateTime::parse_from_rfc3339(v.as_deref().ok_or(Error::Calendar)?)
                .map_err(|_| Error::Calendar)?;
            if v.timestamp_subsec_nanos() != 0 {
                return Err(Error::Calendar);
            }
            Ok(v.timestamp_millis())
        };
        let start = parse(interval.start_time)?;
        let end = parse(interval.end_time)?;
        if start < 86400000
            || start >= end
            || end - start > 31 * 86400000
            || kind != 0 && day_start(start)? != day_start(end - 1)?
        {
            return Err(Error::Calendar);
        }
        windows.push((start, end, kind));
    }
    windows.sort_unstable();
    windows.dedup();
    let mut normalized: Vec<(i64, i64, u8)> = Vec::new();
    for w in windows {
        if let Some(last) = normalized.last_mut() {
            if w.0 < last.1 && w.2 != last.2 {
                return Err(Error::Calendar);
            }
            if w.0 <= last.1 && w.2 == last.2 {
                last.1 = last.1.max(w.1);
                continue;
            }
        }
        normalized.push(w);
    }
    let mut days: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
    for &(start, end, kind) in &normalized {
        if kind == 0 {
            continue;
        }
        let d = day_start(start)?;
        let labels = days.entry(d).or_default();
        let mut at = start.div_euclid(600000) * 600000;
        while at < end {
            labels.insert(at);
            at += 600000;
        }
    }
    let mut output = BTreeMap::new();
    for (day, labels) in days {
        if labels.is_empty() || labels.len() > 144 {
            return Err(Error::Calendar);
        }
        let start = *labels.first().ok_or(Error::Calendar)?;
        let end = *labels.last().ok_or(Error::Calendar)? + 600000;
        let mut cursor = start;
        for &(a, b, _) in &normalized {
            if b <= cursor {
                continue;
            }
            if a > cursor {
                break;
            }
            cursor = cursor.max(b);
            if cursor >= end {
                break;
            }
        }
        if cursor < end {
            return Err(Error::Calendar);
        }
        output.insert(day, labels.into_iter().collect());
    }
    Ok((output, normalized))
}

/// Pre-mapping diagnostic: identical parser, transport and interval rules as
/// Calendar::admit, but cannot create a usable runtime Calendar or Plan.
#[cfg(feature = "rih7-identity-capture")]
pub(crate) fn check_rih7_schedule(
    snapshot: &PrimaryScheduleSnapshotV1,
    now: i64,
) -> Result<Vec<(i64, i64, u8)>> {
    let (_, windows) = admit_windows(snapshot, "RIH7@RTSX", now)?;
    if !windows.iter().any(|&(_, end, kind)| kind == 1 && end > now) {
        return Err(Error::Calendar);
    }
    Ok(windows)
}

impl Calendar {
    pub fn fresh(&self, now: i64) -> Result<()> {
        if now < self.admitted || now - self.snapshot.received_at.timestamp_millis() > 86400000 {
            return Err(Error::Calendar);
        }
        Ok(())
    }
    pub fn permits_m1(&self, open: i64, close: i64) -> bool {
        close == open + 60000
            && self
                .windows
                .iter()
                .any(|&(a, b, kind)| kind != 0 && a < close && b > open)
    }
    pub(crate) fn phase(&self, now: i64) -> &'static str {
        match self
            .windows
            .iter()
            .find(|(a, b, _)| *a <= now && now < *b)
            .map(|w| w.2)
        {
            Some(0) => "quiet",
            Some(1) => "trading",
            Some(2) => "auction",
            _ => "unknown",
        }
    }
    pub fn plan(&self, day: i64) -> Result<Option<Plan>> {
        Ok(self.days.get(&day).map(|labels| Plan {
            schema: "finam.md.session-plan.v1".into(),
            instrument: self.instrument,
            day_start_ms: day,
            labels: labels.clone(),
            calendar: self.snapshot.clone(),
            admitted_at_ms: self.admitted,
        }))
    }
}
impl Plan {
    pub fn check_current(&self, current: &Calendar, now: i64) -> Result<()> {
        let original = self.admitted_calendar()?;
        if self.admitted_at_ms > now {
            return Err(Error::Clock);
        }
        match current.days.get(&self.day_start_ms) {
            Some(labels) if labels == &self.labels => {
                for label in labels {
                    for minute in 0..10 {
                        let open = label + minute * 60000;
                        if original.permits_m1(open, open + 60000)
                            != current.permits_m1(open, open + 60000)
                        {
                            return Err(Error::Calendar);
                        }
                    }
                }
                Ok(())
            }
            Some(_) => Err(Error::Calendar),
            None if self.close_ms() <= day_start(now)? => Ok(()),
            None => Err(Error::Calendar),
        }
    }
    pub fn fingerprint(&self) -> Result<String> {
        Ok(digest(
            &serde_json::to_vec(self).map_err(|_| Error::Calendar)?,
        ))
    }
    pub fn close_ms(&self) -> i64 {
        self.labels.last().copied().unwrap_or(0) + 600000
    }
    pub fn validate(&self) -> Result<()> {
        self.admitted_calendar().map(|_| ())
    }
    pub fn admitted_calendar(&self) -> Result<Calendar> {
        if self.schema != "finam.md.session-plan.v1"
            || day_start(self.day_start_ms)? != self.day_start_ms
        {
            return Err(Error::Calendar);
        }
        let c = Calendar::admit(self.calendar.clone(), self.instrument, self.admitted_at_ms)?;
        if c.days.get(&self.day_start_ms) != Some(&self.labels) {
            return Err(Error::Calendar);
        }
        Ok(c)
    }
}
