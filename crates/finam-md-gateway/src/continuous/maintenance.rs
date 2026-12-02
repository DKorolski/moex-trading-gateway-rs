//! Explicit, single-writer manual retention. No automatic trim or consumer.
//! Redis scripts are atomic wrt other commands, NOT rollback transactions.
//! A durable pending intent blocks run until all postconditions are reread.
use super::{data, disk::Disk, Attempt, Hold};
use crate::{config::Config, digest, Error, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::Duration};
const DAY: i64 = 86400000;
#[cfg(test)]
pub(super) static FAULT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
fn boundary(_stage: u8) -> Result<()> {
    #[cfg(test)]
    if FAULT.load(std::sync::atomic::Ordering::SeqCst) == _stage {
        return Err(Error::Stopped);
    }
    Ok(())
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    schema: String,
    binding: String,
    day: i64,
    before: Option<String>,
    after: String,
    old_archive: Option<String>,
    rows: BTreeMap<String, Vec<data::Token>>,
    frontiers: BTreeMap<String, Option<String>>,
    closed_m1: BTreeMap<String, Vec<(crate::m10::store::Eod, Vec<crate::m10::Slot>)>>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    schema: String,
    phase: String,
    archive: String,
    archive_hash: String,
}

pub(super) fn blocked(disk: &Disk) -> Result<bool> {
    if !disk.exists("maintenance.json")? {
        return Ok(false);
    }
    let i: Intent = disk.read("maintenance.json")?;
    if i.schema != "finam.md.manual-maintenance.v1"
        || !["pending", "terminal"].contains(&i.phase.as_str())
    {
        return Err(Error::LifecycleHold);
    }
    Ok(i.phase != "terminal")
}
fn serialized<T: Serialize>(v: &T) -> Result<String> {
    serde_json::to_string(v).map_err(|_| Error::LifecycleHold)
}
async fn range(
    conn: &mut redis::aio::ConnectionManager,
    key: &str,
    floor: i64,
    cap: usize,
) -> Result<Vec<data::Token>> {
    if floor == 0 {
        return Ok(Vec::new());
    } // no Redis stream ID exists below 0-0
    let mut out = Vec::new();
    let mut cursor = "-".to_owned();
    let mut bytes = 0usize;
    loop {
        let page: redis::streams::StreamRangeReply = tokio::time::timeout(
            Duration::from_secs(3),
            redis::cmd("XRANGE")
                .arg(key)
                .arg(&cursor)
                .arg(format!("({floor}-0"))
                .arg("COUNT")
                .arg(16)
                .query_async(conn),
        )
        .await
        .map_err(|_| Error::RedisUnavailable)?
        .map_err(|_| Error::CanonicalIntegrity)?;
        if page.ids.is_empty() {
            break;
        }
        for row in &page.ids {
            if row.map.len() != 2 {
                return Err(Error::CanonicalIntegrity);
            }
            let get = |n: &str| {
                redis::from_redis_value::<String>(row.map.get(n).ok_or(Error::CanonicalIntegrity)?)
                    .map_err(|_| Error::CanonicalIntegrity)
            };
            let h = get("values_sha256")?;
            let payload = get("payload")?;
            bytes += payload.len();
            if bytes > 64 * 1024 * 1024 || out.len() >= cap {
                return Err(Error::Capacity);
            }
            out.push((row.id.clone(), h, payload));
        }
        cursor = format!("({}", page.ids.last().ok_or(Error::CanonicalIntegrity)?.id);
    }
    Ok(out)
}
fn next_floor(target: i64, protected: i64, first: Option<i64>, old: i64) -> i64 {
    let cutoff = target.min(protected);
    first.map_or(old, |at| {
        cutoff
            .min((at + 10800000).div_euclid(DAY) * DAY - 10800000 + DAY)
            .max(old)
    })
}
async fn first(conn: &mut redis::aio::ConnectionManager, key: &str) -> Result<Option<i64>> {
    let page: redis::streams::StreamRangeReply = tokio::time::timeout(
        Duration::from_secs(3),
        redis::cmd("XRANGE")
            .arg(key)
            .arg("-")
            .arg("+")
            .arg("COUNT")
            .arg(1)
            .query_async(conn),
    )
    .await
    .map_err(|_| Error::RedisUnavailable)?
    .map_err(|_| Error::CanonicalIntegrity)?;
    page.ids
        .first()
        .map(|r| {
            r.id.split_once('-')
                .ok_or(Error::CanonicalIntegrity)?
                .0
                .parse::<i64>()
                .map_err(|_| Error::CanonicalIntegrity)
        })
        .transpose()
}
fn disk_usage(disk: &Disk) -> Result<u64> {
    let mut total = 0u64;
    let mut count = 0;
    for entry in std::fs::read_dir(&disk.root).map_err(|_| Error::InputFile)? {
        let entry = entry.map_err(|_| Error::InputFile)?;
        count += 1;
        if count > 4096 {
            return Err(Error::Capacity);
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("archive-") && name.ends_with(".json") {
            disk.raw_hash(&name)?;
            total = total
                .checked_add(entry.metadata().map_err(|_| Error::InputFile)?.len())
                .ok_or(Error::Capacity)?;
        }
    }
    Ok(total)
}
pub(super) async fn run(c: &Config) -> Result<serde_json::Value> {
    c.validate()?;
    let k = c.continuous.as_ref().ok_or(Error::Config)?;
    let disk = Disk::lock(c, false)?;
    if super::operator_pending(&disk)? || super::operations::blocked(&disk)? {
        return Err(Error::LifecycleHold);
    }
    if !disk.exists("attempt.json")? {
        return Err(Error::LifecycleHold);
    }
    let attempt: Attempt = disk.read("attempt.json")?;
    if attempt.phase != "terminal" || !attempt.orderly {
        return Err(Error::LifecycleHold);
    }
    data::check_stopped_identity(c, &disk, &attempt).await?;
    let holds: BTreeMap<String, Hold> = if disk.exists("holds.json")? {
        disk.read("holds.json")?
    } else {
        BTreeMap::new()
    };
    if holds.values().any(|h| h.reason != Error::Capacity) {
        return Err(Error::LifecycleHold);
    }
    let pending = blocked(&disk)?;
    // check_stopped_identity already verified the durable stop anchors.
    let checked = if pending {
        None
    } else {
        Some(data::audit_for(c, false).await?)
    };
    let mut conn = data::connection(c).await?;
    let info = data::info_for(c, &mut conn, false).await?;
    if info.get("aof_rewrite_in_progress").map(String::as_str) != Some("0") {
        return Err(Error::LifecycleHold);
    }
    let intent = if blocked(&disk)? {
        disk.read::<Intent>("maintenance.json")?
    } else {
        let checked = checked.as_ref().ok_or(Error::LifecycleHold)?;
        let now = chrono::Utc::now().timestamp_millis();
        let day = crate::m10::calendar::day_start(now)?;
        let mut floors = data::floors(c, &mut conn).await?;
        for i in &c.instruments {
            let lane = i.symbol().to_ascii_lowercase();
            let old = floors.get(&lane).cloned().unwrap_or_default();
            let plans = checked.plans.get(&lane).ok_or(Error::CanonicalIntegrity)?;
            let open = plans
                .iter()
                .filter(|(_, done)| !*done)
                .map(|(p, _)| p.day_start_ms)
                .min()
                .unwrap_or(day);
            let latest_eod = plans
                .iter()
                .filter(|(_, done)| *done)
                .map(|(p, _)| p.day_start_ms)
                .max()
                .unwrap_or(day);
            let tail = checked
                .points
                .get(&lane)
                .and_then(|p| p.m1.as_ref())
                .map(|t| {
                    t.0.split_once('-')
                        .ok_or(Error::CanonicalIntegrity)?
                        .0
                        .parse::<i64>()
                        .map_err(|_| Error::CanonicalIntegrity)
                })
                .transpose()?;
            let tail_day = tail
                .map(crate::m10::calendar::day_start)
                .transpose()?
                .unwrap_or(day);
            let base = format!("{}:{lane}", c.prefix());
            let mut m1 = next_floor(
                day - i64::from(k.retention.m1_days) * DAY,
                open.min(tail_day),
                first(&mut conn, &format!("{base}:m1")).await?,
                old.m1,
            );
            for (id, _, _) in
                range(&mut conn, &format!("{base}:m1"), m1, k.capacity.max_m1_rows).await?
            {
                let at = id
                    .split_once('-')
                    .ok_or(Error::CanonicalIntegrity)?
                    .0
                    .parse::<i64>()
                    .map_err(|_| Error::CanonicalIntegrity)?;
                let row_day = crate::m10::calendar::day_start(at)?;
                let covered = if let Some((p, _)) = plans
                    .iter()
                    .find(|(p, done)| *done && p.day_start_ms == row_day)
                {
                    p.admitted_calendar()?.permits_m1(at, at + 60000)
                } else {
                    false
                };
                if !covered {
                    m1 = m1.min(row_day);
                }
            }
            if m1 < old.m1 {
                return Err(Error::LifecycleHold);
            }
            let m10 = next_floor(
                day - i64::from(k.retention.m10_days) * DAY,
                open.min(latest_eod),
                first(&mut conn, &format!("{base}:m10")).await?,
                old.m10,
            );
            floors.insert(lane, data::Floors { m1, m10 });
        }
        let before = data::get(&mut conn, &format!("{}:retention", c.prefix())).await?;
        let after = serialized(&floors)?;
        if before.as_deref() == Some(after.as_str()) {
            return Ok(serde_json::json!({"status":"NO_RETIREMENT_DUE","automatic_trim":false}));
        }
        let mut archive = Archive {
            schema: "finam.md.closed-session-archive.v2".into(),
            binding: disk.binding.clone(),
            day,
            before,
            after,
            old_archive: data::get(&mut conn, &format!("{}:retention-archive", c.prefix())).await?,
            rows: BTreeMap::new(),
            frontiers: BTreeMap::new(),
            closed_m1: BTreeMap::new(),
        };
        for (lane, f) in &floors {
            for (suffix, floor, cap) in [
                ("m1", f.m1, k.capacity.max_m1_rows),
                ("m10", f.m10, k.capacity.max_m10_rows),
                ("sessions", f.m10, k.capacity.max_session_rows),
            ] {
                let key = format!("{}:{lane}:{suffix}", c.prefix());
                archive
                    .rows
                    .insert(key.clone(), range(&mut conn, &key, floor, cap).await?);
            }
            let days: std::collections::BTreeSet<_> = archive.rows
                [&format!("{}:{lane}:m1", c.prefix())]
                .iter()
                .map(|(id, _, _)| {
                    id.split_once('-')
                        .ok_or(Error::CanonicalIntegrity)?
                        .0
                        .parse::<i64>()
                        .map_err(|_| Error::CanonicalIntegrity)
                        .and_then(crate::m10::calendar::day_start)
                })
                .collect::<Result<_>>()?;
            let instrument = *c
                .instruments
                .iter()
                .find(|i| i.symbol().to_ascii_lowercase() == *lane)
                .ok_or(Error::CanonicalIntegrity)?;
            let store = crate::m10::store::Store::new(
                crate::publication::Publisher::connect(&c.redis_url, &c.prefix(), instrument)
                    .await?,
                &c.prefix(),
                instrument,
            );
            let mut proofs = Vec::new();
            for day in days {
                let (plan, _) = checked.plans[lane]
                    .iter()
                    .find(|(p, done)| p.day_start_ms == day && *done)
                    .ok_or(Error::LifecycleHold)?;
                proofs.push(store.verified_closed_day(plan).await?);
            }
            archive.closed_m1.insert(lane.clone(), proofs);
            let key = format!("{}:{lane}:m10-frontier", c.prefix());
            archive
                .frontiers
                .insert(key.clone(), data::get(&mut conn, &key).await?);
        }
        let raw = serialized(&archive)?;
        if raw.len() > 64 * 1024 * 1024 {
            return Err(Error::Capacity);
        }
        let aof = checked
            .info
            .get("aof_current_size")
            .and_then(|x| x.parse::<u64>().ok())
            .ok_or(Error::LifecycleHold)?;
        let need = (raw.len() as u64)
            .saturating_mul(2)
            .max(aof.saturating_mul(2));
        if disk_usage(&disk)?.saturating_add(raw.len() as u64 * 2) > k.capacity.archive_max_bytes
            || disk.free_bytes()? < k.capacity.min_free_disk_bytes.saturating_add(need)
        {
            return Err(Error::Capacity);
        }
        let name = format!("archive-{}.json", digest(raw.as_bytes()));
        if !disk.exists(&name)? {
            disk.write(&name, &archive, false)?;
        }
        let reread: Archive = disk.read(&name)?;
        if serialized(&reread)? != raw {
            return Err(Error::CanonicalIntegrity);
        }
        let intent = Intent {
            schema: "finam.md.manual-maintenance.v1".into(),
            phase: "pending".into(),
            archive_hash: disk.raw_hash(&name)?,
            archive: name,
        };
        disk.write("maintenance.json", &intent, true)?;
        boundary(1)?;
        intent
    };
    if disk.raw_hash(&intent.archive)? != intent.archive_hash {
        return Err(Error::CanonicalIntegrity);
    }
    let archive: Archive = disk.read(&intent.archive)?;
    if archive.binding != disk.binding || archive.schema != "finam.md.closed-session-archive.v2" {
        return Err(Error::CanonicalIntegrity);
    }
    let floors: BTreeMap<String, data::Floors> =
        serde_json::from_str(&archive.after).map_err(|_| Error::CanonicalIntegrity)?;
    // A Redis script is not rollback-safe. On an explicit pending replay some
    // expired rows may already have gone. Every remaining retired row must still
    // be literally present in the sealed archive before any further deletion.
    for (lane, f) in &floors {
        let proofs = archive.closed_m1.get(lane).ok_or(Error::LifecycleHold)?;
        for (e, slots) in proofs {
            if e.plan.instrument.symbol().to_ascii_lowercase() != *lane
                || crate::m10::store::Eod::build(e.plan.clone(), slots.clone(), e.completed_at_ms)?
                    != *e
            {
                return Err(Error::CanonicalIntegrity);
            }
        }
        for (id, _, _) in archive
            .rows
            .get(&format!("{}:{lane}:m1", c.prefix()))
            .ok_or(Error::LifecycleHold)?
        {
            let at = id
                .split_once('-')
                .ok_or(Error::CanonicalIntegrity)?
                .0
                .parse::<i64>()
                .map_err(|_| Error::CanonicalIntegrity)?;
            let day = crate::m10::calendar::day_start(at)?;
            let covered =
                if let Some((e, _)) = proofs.iter().find(|(e, _)| e.plan.day_start_ms == day) {
                    e.plan.admitted_calendar()?.permits_m1(at, at + 60000)
                } else {
                    false
                };
            if !covered {
                return Err(Error::LifecycleHold);
            }
        }
        for (suffix, at, cap) in [
            ("m1", f.m1, k.capacity.max_m1_rows),
            ("m10", f.m10, k.capacity.max_m10_rows),
            ("sessions", f.m10, k.capacity.max_session_rows),
        ] {
            let key = format!("{}:{lane}:{suffix}", c.prefix());
            let saved = archive.rows.get(&key).ok_or(Error::CanonicalIntegrity)?;
            let retained = range(&mut conn, &key, at, cap).await?;
            if retained.iter().any(|row| !saved.contains(row)) {
                return Err(Error::CanonicalIntegrity);
            }
        }
    }
    let script = redis::Script::new(
        r#"
local old=redis.call('GET',KEYS[1]) or ''
local ref=redis.call('GET',KEYS[2]) or ''
if (old~=ARGV[1] and old~=ARGV[2]) or (ref~=ARGV[3] and ref~=ARGV[4]) then return 'FOREIGN' end
local meta=cjson.decode(ARGV[5])
for n=3,#KEYS do
 local kind=redis.call('TYPE',KEYS[n]).ok
 if meta[n-2].frontier then
  if kind~='none' and kind~='string' then return 'CORRUPT' end
  if (redis.call('GET',KEYS[n]) or '')~=meta[n-2].expected then return 'FRONTIER_CHANGED' end
 else
  if kind~='none' and kind~='stream' then return 'CORRUPT' end
  if not redis.acl_check_cmd('XTRIM',KEYS[n],'MINID','=',meta[n-2].floor) then return 'ACL' end
 end
end
if not redis.acl_check_cmd('SET',KEYS[1],ARGV[2]) or not redis.acl_check_cmd('SET',KEYS[2],ARGV[4]) then return 'ACL' end
redis.call('SET',KEYS[1],ARGV[2]);redis.call('SET',KEYS[2],ARGV[4])
for n=3,#KEYS do if not meta[n-2].frontier then redis.call('XTRIM',KEYS[n],'MINID','=',meta[n-2].floor) end end
return 'APPLIED'
"#,
    );
    let mut q = script.prepare_invoke();
    q.key(format!("{}:retention", c.prefix()))
        .key(format!("{}:retention-archive", c.prefix()));
    let mut metadata = Vec::new();
    for (lane, f) in &floors {
        for (suffix, at) in [("m1", f.m1), ("m10", f.m10), ("sessions", f.m10)] {
            q.key(format!("{}:{lane}:{suffix}", c.prefix()));
            metadata.push(serde_json::json!({"frontier":false,"floor":format!("{at}-0")}));
        }
        let key = format!("{}:{lane}:m10-frontier", c.prefix());
        q.key(&key);
        metadata.push(serde_json::json!({"frontier":true,"expected":archive.frontiers.get(&key).ok_or(Error::CanonicalIntegrity)?.clone().unwrap_or_default()}));
    }
    q.arg(archive.before.as_deref().unwrap_or(""))
        .arg(&archive.after)
        .arg(archive.old_archive.as_deref().unwrap_or(""))
        .arg(&intent.archive_hash)
        .arg(serialized(&metadata)?);
    let reply: redis::RedisResult<String> =
        tokio::time::timeout(Duration::from_secs(3), q.invoke_async(&mut conn))
            .await
            .map_err(|_| Error::RedisUnavailable)?;
    if reply.as_ref().is_ok_and(|v| v != "APPLIED") {
        return Err(Error::LifecycleHold);
    }
    if data::get(&mut conn, &format!("{}:retention", c.prefix()))
        .await?
        .as_deref()
        != Some(archive.after.as_str())
        || data::get(&mut conn, &format!("{}:retention-archive", c.prefix()))
            .await?
            .as_deref()
            != Some(intent.archive_hash.as_str())
    {
        return Err(Error::LifecycleHold);
    }
    boundary(2)?;
    let after = data::audit_for(c, false).await?;
    for (lane, f) in &floors {
        for (suffix, at) in [("m1", f.m1), ("m10", f.m10), ("sessions", f.m10)] {
            if first(&mut conn, &format!("{}:{lane}:{suffix}", c.prefix()))
                .await?
                .is_some_and(|v| v < at)
            {
                return Err(Error::CanonicalIntegrity);
            }
        }
    }
    disk.write("retention.json", &archive.after, true)?;
    boundary(3)?;
    disk.write(
        "attempt.json",
        &Attempt {
            points: after.points,
            ..attempt
        },
        true,
    )?;
    let archive_hash = intent.archive_hash.clone();
    disk.write(
        "maintenance.json",
        &Intent {
            phase: "terminal".into(),
            ..intent
        },
        true,
    )?;
    Ok(
        serde_json::json!({"status":"MANAGED_RETENTION_VERIFIED","automatic_trim":false,"archive_sha256":archive_hash,
        "retained_counts":after.counts,"floors":floors,"archive_expiry_days":k.retention.archive_days,
        "archive_expiry_action":"OPERATOR_OFFLOAD_OR_PRUNE_REQUIRED_QUOTA_FAILS_CLOSED"}),
    )
}
