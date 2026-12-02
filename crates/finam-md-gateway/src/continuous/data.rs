use super::disk::Disk;
use crate::{config::Config, digest, m10::store::Store, publication::Publisher, Error, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::Duration};

pub(crate) type Token = (String, String, String);
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Descriptor {
    pub schema: String,
    pub dataset: String,
    pub binding: String,
    pub nonce: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Point {
    pub m1: Option<Token>,
    pub m10: Option<Token>,
    pub sessions: Option<Token>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Floors {
    pub m1: i64,
    pub m10: i64,
}
pub(crate) struct Audited {
    pub points: BTreeMap<String, Point>,
    pub plans: BTreeMap<String, Vec<(crate::m10::Plan, bool)>>,
    pub counts: BTreeMap<String, [usize; 3]>,
    pub info: BTreeMap<String, String>,
}
pub(crate) async fn connection(c: &Config) -> Result<redis::aio::ConnectionManager> {
    tokio::time::timeout(
        Duration::from_secs(3),
        redis::Client::open(c.redis_url.as_str())
            .map_err(|_| Error::Config)?
            .get_connection_manager(),
    )
    .await
    .map_err(|_| Error::RedisUnavailable)?
    .map_err(|_| Error::RedisUnavailable)
}
pub(crate) async fn get(
    conn: &mut redis::aio::ConnectionManager,
    key: &str,
) -> Result<Option<String>> {
    tokio::time::timeout(
        Duration::from_secs(3),
        redis::cmd("GET").arg(key).query_async(conn),
    )
    .await
    .map_err(|_| Error::RedisUnavailable)?
    .map_err(|_| Error::CanonicalIntegrity)
}
pub(crate) async fn info(
    c: &Config,
    conn: &mut redis::aio::ConnectionManager,
) -> Result<BTreeMap<String, String>> {
    info_for(c, conn, true).await
}
pub(crate) async fn info_for(
    c: &Config,
    conn: &mut redis::aio::ConnectionManager,
    pressure: bool,
) -> Result<BTreeMap<String, String>> {
    let mut all = BTreeMap::new();
    for section in ["persistence", "memory"] {
        let raw: String = tokio::time::timeout(
            Duration::from_secs(3),
            redis::cmd("INFO").arg(section).query_async(conn),
        )
        .await
        .map_err(|_| Error::RedisUnavailable)?
        .map_err(|_| Error::RedisUnavailable)?;
        if raw.len() > 65536 {
            return Err(Error::Capacity);
        }
        for line in raw.lines() {
            if let Some((k, v)) = line.split_once(':') {
                all.insert(k.to_owned(), v.to_owned());
            }
        }
    }
    let durability: BTreeMap<String, String> = tokio::time::timeout(
        Duration::from_secs(3),
        redis::cmd("CONFIG")
            .arg("GET")
            .arg("appendfsync")
            .arg("appendonly")
            .arg("auto-aof-rewrite-percentage")
            .arg("dir")
            .query_async(conn),
    )
    .await
    .map_err(|_| Error::RedisUnavailable)?
    .map_err(|_| Error::LifecycleHold)?;
    if durability.get("appendfsync").map(String::as_str) != Some("always")
        || durability.get("appendonly").map(String::as_str) != Some("yes")
        || durability
            .get("auto-aof-rewrite-percentage")
            .map(String::as_str)
            != Some("0")
    {
        return Err(Error::LifecycleHold);
    }
    // State-dir disk headroom covers AOF only on the same filesystem.
    use std::os::unix::fs::MetadataExt;
    let redis_dir = std::path::Path::new(durability.get("dir").ok_or(Error::LifecycleHold)?);
    let state = &c.continuous.as_ref().ok_or(Error::Config)?.state_dir;
    let a = std::fs::metadata(redis_dir).map_err(|_| Error::LifecycleHold)?;
    let b = std::fs::metadata(state).map_err(|_| Error::LifecycleHold)?;
    if !redis_dir.is_absolute() || !a.is_dir() || a.dev() != b.dev() {
        return Err(Error::LifecycleHold);
    }
    all.extend(durability.into_iter().filter(|(k, _)| k != "dir"));
    validate_info(c, &all, pressure)?;
    Ok(all)
}
pub(super) fn validate_info(
    c: &Config,
    all: &BTreeMap<String, String>,
    pressure: bool,
) -> Result<()> {
    let cap = &c.continuous.as_ref().ok_or(Error::Config)?.capacity;
    if all.get("aof_enabled").map(String::as_str) != Some("1")
        || all.get("aof_last_write_status").map(String::as_str) != Some("ok")
        || pressure && all.get("aof_last_bgrewrite_status").map(String::as_str) != Some("ok")
        || all.get("maxmemory_policy").map(String::as_str) != Some("noeviction")
        || all.get("maxmemory").and_then(|x| x.parse::<u64>().ok())
            != Some(cap.redis_maxmemory_bytes)
    {
        return Err(Error::LifecycleHold);
    }
    let used = all
        .get("used_memory")
        .and_then(|x| x.parse::<u64>().ok())
        .ok_or(Error::LifecycleHold)?;
    if pressure && used >= cap.redis_maxmemory_bytes.saturating_mul(9) / 10 {
        return Err(Error::Capacity);
    }
    Ok(())
}
pub(crate) async fn check_descriptor(c: &Config, disk: &Disk) -> Result<Descriptor> {
    check_descriptor_for(c, disk, true).await
}
pub(super) async fn check_stopped_identity(
    c: &Config,
    disk: &Disk,
    a: &super::Attempt,
) -> Result<()> {
    let d = check_descriptor_for(c, disk, false).await?;
    let mut conn = connection(c).await?;
    if get(&mut conn, &format!("{}:started", c.prefix()))
        .await?
        .as_deref()
        != Some(d.nonce.as_str())
        || a.epoch.is_none()
        || get(&mut conn, &format!("{}:write-epoch", c.prefix())).await? != a.epoch
    {
        return Err(Error::LifecycleHold);
    }
    if !super::maintenance::blocked(disk)? {
        let floor = if disk.exists("retention.json")? {
            Some(disk.read::<String>("retention.json")?)
        } else {
            None
        };
        let reference = if disk.exists("maintenance.json")? {
            let m: serde_json::Value = disk.read("maintenance.json")?;
            Some(
                m["archive_hash"]
                    .as_str()
                    .ok_or(Error::LifecycleHold)?
                    .to_owned(),
            )
        } else {
            None
        };
        if get(&mut conn, &format!("{}:retention", c.prefix())).await? != floor
            || get(&mut conn, &format!("{}:retention-archive", c.prefix())).await? != reference
        {
            return Err(Error::LifecycleHold);
        }
    }
    validate_prior(c, &a.points).await
}
pub(crate) async fn check_descriptor_for(
    c: &Config,
    disk: &Disk,
    pressure: bool,
) -> Result<Descriptor> {
    let d = read_descriptor(c, disk)?;
    let mut conn = connection(c).await?;
    info_for(c, &mut conn, pressure).await?;
    let marker = get(&mut conn, &format!("{}:dataset", c.prefix()))
        .await?
        .ok_or(Error::LifecycleHold)?;
    if marker != serde_json::to_string(&d).map_err(|_| Error::LifecycleHold)? {
        return Err(Error::LifecycleHold);
    }
    Ok(d)
}
pub(crate) fn read_descriptor(c: &Config, disk: &Disk) -> Result<Descriptor> {
    let d: Descriptor = disk.read("dataset.json")?;
    if d.schema != "finam.md.dataset.v1" || d.dataset != c.run_id || d.binding != disk.binding {
        return Err(Error::LifecycleHold);
    }
    Ok(d)
}
pub(crate) async fn floors(
    c: &Config,
    conn: &mut redis::aio::ConnectionManager,
) -> Result<BTreeMap<String, Floors>> {
    match get(conn, &format!("{}:retention", c.prefix())).await? {
        None => Ok(BTreeMap::new()),
        Some(raw) => {
            let v: BTreeMap<String, Floors> = serde_json::from_value(
                crate::protocol::strict::parse(&raw).map_err(|_| Error::CanonicalIntegrity)?,
            )
            .map_err(|_| Error::CanonicalIntegrity)?;
            if v.len() > 3
                || v.iter().any(|(key, f)| {
                    !c.instruments
                        .iter()
                        .any(|i| i.symbol().to_ascii_lowercase() == *key)
                        || f.m1 < 0
                        || f.m10 < 0
                        || f.m1 > chrono::Utc::now().timestamp_millis()
                        || f.m10 > chrono::Utc::now().timestamp_millis()
                        || f.m1 % 60000 != 0
                        || f.m10 % 60000 != 0
                })
            {
                return Err(Error::CanonicalIntegrity);
            }
            Ok(v)
        }
    }
}
pub(crate) async fn audit(c: &Config) -> Result<Audited> {
    audit_for(c, true).await
}
pub(crate) async fn audit_for(c: &Config, pressure: bool) -> Result<Audited> {
    let k = c.continuous.as_ref().ok_or(Error::Config)?;
    let mut out = Audited {
        points: BTreeMap::new(),
        plans: BTreeMap::new(),
        counts: BTreeMap::new(),
        info: BTreeMap::new(),
    };
    let mut conn = connection(c).await?;
    out.info = info_for(c, &mut conn, pressure).await?;
    let floor = floors(c, &mut conn).await?;
    for i in &c.instruments {
        let lane = i.symbol().to_ascii_lowercase();
        let publisher = Publisher::connect(&c.redis_url, &c.prefix(), *i).await?;
        let (m1_count, m1) = publisher.audit_retained(k.capacity.max_m1_rows).await?;
        let store = Store::new(publisher, &c.prefix(), *i);
        let checked = store
            .audit_retained(k.capacity.max_m10_rows, k.capacity.max_session_rows)
            .await?;
        let f = floor.get(&lane).cloned().unwrap_or_default();
        if checked.plans.iter().any(|(p, _)| p.day_start_ms < f.m10) {
            return Err(Error::CanonicalIntegrity);
        }
        out.counts.insert(
            lane.clone(),
            [m1_count, checked.m10_rows, checked.session_rows],
        );
        out.plans.insert(lane.clone(), checked.plans);
        out.points.insert(
            lane,
            Point {
                m1,
                m10: checked.m10_tail,
                sessions: checked.session_tail,
            },
        );
    }
    Ok(out)
}
pub(crate) async fn validate_prior(c: &Config, points: &BTreeMap<String, Point>) -> Result<()> {
    let mut conn = connection(c).await?;
    for (lane, point) in points {
        if !c
            .instruments
            .iter()
            .any(|i| i.symbol().to_ascii_lowercase() == *lane)
        {
            return Err(Error::LifecycleHold);
        }
        for (suffix, token) in [
            ("m1", &point.m1),
            ("m10", &point.m10),
            ("sessions", &point.sessions),
        ] {
            if let Some((id, h, payload)) = token {
                let raw: redis::streams::StreamRangeReply = tokio::time::timeout(
                    Duration::from_secs(3),
                    redis::cmd("XRANGE")
                        .arg(format!("{}:{lane}:{suffix}", c.prefix()))
                        .arg(id)
                        .arg(id)
                        .arg("COUNT")
                        .arg(1)
                        .query_async(&mut conn),
                )
                .await
                .map_err(|_| Error::RedisUnavailable)?
                .map_err(|_| Error::CanonicalIntegrity)?;
                let row = raw.ids.first().ok_or(Error::CanonicalIntegrity)?;
                let field = |name: &str| {
                    redis::from_redis_value::<String>(
                        row.map.get(name).ok_or(Error::CanonicalIntegrity)?,
                    )
                    .map_err(|_| Error::CanonicalIntegrity)
                };
                if row.map.len() != 2
                    || field("values_sha256")? != *h
                    || field("payload")? != *payload
                {
                    return Err(Error::CanonicalIntegrity);
                }
            }
        }
    }
    Ok(())
}
/// After worker join, capture fixed tails in ONE bounded Redis transaction.
/// This is a stop checkpoint, not a substitute for full validation on reopen.
pub(crate) async fn capture_points(c: &Config) -> Result<BTreeMap<String, Point>> {
    let work = async {
        let mut conn = connection(c).await?;
        let mut q = redis::pipe();
        q.atomic();
        for i in &c.instruments {
            for suffix in ["m1", "m10", "sessions"] {
                q.cmd("XREVRANGE")
                    .arg(format!(
                        "{}:{}:{suffix}",
                        c.prefix(),
                        i.symbol().to_ascii_lowercase()
                    ))
                    .arg("+")
                    .arg("-")
                    .arg("COUNT")
                    .arg(1);
            }
        }
        let rows: Vec<redis::streams::StreamRangeReply> = q
            .query_async(&mut conn)
            .await
            .map_err(|_| Error::RedisUnavailable)?;
        if rows.len() != c.instruments.len() * 3 {
            return Err(Error::CanonicalIntegrity);
        }
        let mut out = BTreeMap::new();
        for (i, group) in c.instruments.iter().zip(rows.chunks_exact(3)) {
            let mut tokens = Vec::new();
            for page in group {
                let token = if let Some(row) = page.ids.first() {
                    if row.map.len() != 2 {
                        return Err(Error::CanonicalIntegrity);
                    }
                    let get = |name: &str| {
                        redis::from_redis_value::<String>(
                            row.map.get(name).ok_or(Error::CanonicalIntegrity)?,
                        )
                        .map_err(|_| Error::CanonicalIntegrity)
                    };
                    Some((row.id.clone(), get("values_sha256")?, get("payload")?))
                } else {
                    None
                };
                tokens.push(token);
            }
            out.insert(
                i.symbol().to_ascii_lowercase(),
                Point {
                    m1: tokens.remove(0),
                    m10: tokens.remove(0),
                    sessions: tokens.remove(0),
                },
            );
        }
        Ok(out)
    };
    tokio::time::timeout(Duration::from_secs(3), work)
        .await
        .map_err(|_| Error::RedisUnavailable)?
}
pub async fn initialize(c: &Config) -> Result<()> {
    c.validate()?;
    let disk = Disk::lock(c, true)?;
    if disk.exists("dataset.json")? {
        return Err(Error::LifecycleHold);
    }
    let d: Descriptor = if disk.exists("initializing.json")? {
        disk.read("initializing.json")?
    } else {
        let d = Descriptor {
            schema: "finam.md.dataset.v1".into(),
            dataset: c.run_id.clone(),
            binding: disk.binding.clone(),
            nonce: digest(
                format!(
                    "{}:{}:{}",
                    disk.binding,
                    std::process::id(),
                    chrono::Utc::now()
                        .timestamp_nanos_opt()
                        .ok_or(Error::Clock)?
                )
                .as_bytes(),
            ),
        };
        disk.write("initializing.json", &d, false)?;
        d
    };
    let raw = serde_json::to_string(&d).map_err(|_| Error::Config)?;
    let mut conn = connection(c).await?;
    info(c, &mut conn).await?;
    let script = redis::Script::new(
        r#"
local old=redis.call('GET',KEYS[1])
if old and old~=ARGV[1] then return 'FOREIGN' end
local epoch=redis.call('GET',KEYS[2])
if epoch and (not old or epoch~=ARGV[2]) then return 'FOREIGN' end
for n=3,#KEYS do if redis.call('TYPE',KEYS[n]).ok~='none' then return 'NOT_EMPTY' end end
if old then if not epoch then return 'FOREIGN' end return 'EXACT' end
redis.call('SET',KEYS[1],ARGV[1]);redis.call('SET',KEYS[2],ARGV[2]);return 'CREATED'
"#,
    );
    let mut q = script.prepare_invoke();
    q.key(format!("{}:dataset", c.prefix()))
        .key(format!("{}:write-epoch", c.prefix()))
        .key(format!("{}:retention", c.prefix()))
        .key(format!("{}:retention-archive", c.prefix()))
        .key(format!("{}:started", c.prefix()));
    for i in &c.instruments {
        for suffix in ["m1", "m10", "sessions", "m10-frontier"] {
            q.key(format!(
                "{}:{}:{suffix}",
                c.prefix(),
                i.symbol().to_ascii_lowercase()
            ));
        }
    }
    q.arg(&raw).arg(format!("{}:init", d.nonce));
    let reply: redis::RedisResult<String> =
        tokio::time::timeout(Duration::from_secs(3), q.invoke_async(&mut conn))
            .await
            .map_err(|_| Error::RedisUnavailable)?;
    if reply.as_ref().is_ok_and(|x| x != "EXACT" && x != "CREATED") {
        return Err(Error::LifecycleHold);
    }
    if get(&mut conn, &format!("{}:dataset", c.prefix()))
        .await?
        .as_deref()
        != Some(raw.as_str())
    {
        return Err(Error::LifecycleHold);
    }
    disk.write("dataset.json", &d, false)?;
    Ok(())
}
