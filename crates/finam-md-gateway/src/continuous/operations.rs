//! Stopped, fenced operator operations. No provider, consumer, automatic job or deployment.
use super::{data, disk::Disk, maintenance, operator_pending, Attempt};
use crate::{config::Config, Error, Result};
use std::time::Duration;

pub(super) fn blocked(d: &Disk) -> Result<bool> {
    if !d.exists("rewrite.json")? {
        return Ok(false);
    }
    let r: serde_json::Value = d.read("rewrite.json")?;
    if r["schema"] != "finam.md.managed-aof-rewrite.v1" {
        return Err(Error::LifecycleHold);
    }
    Ok(r["phase"] != "terminal")
}
fn stopped(d: &Disk) -> Result<Attempt> {
    if maintenance::blocked(d)? || operator_pending(d)? {
        return Err(Error::LifecycleHold);
    }
    let a: Attempt = d.read("attempt.json")?;
    if !a.orderly || a.phase != "terminal" {
        return Err(Error::LifecycleHold);
    }
    Ok(a)
}
pub async fn rewrite(c: &Config) -> Result<serde_json::Value> {
    let d = Disk::lock(c, false)?;
    let a = stopped(&d)?;
    data::check_stopped_identity(c, &d, &a).await?;
    let audit = data::audit_for(c, false).await?;
    let cap = &c.continuous.as_ref().ok_or(Error::Config)?.capacity;
    let current = audit
        .info
        .get("aof_current_size")
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or(Error::LifecycleHold)?;
    if d.free_bytes()?
        < cap
            .min_free_disk_bytes
            .saturating_add(current.saturating_mul(2))
    {
        return Err(Error::Capacity);
    }
    let mut conn = data::connection(c).await?;
    let mut receipt = serde_json::json!({"schema":"finam.md.managed-aof-rewrite.v1","phase":"pending",
        "aof_before_bytes":current,"started_at_ms":super::now(),"automatic":false});
    d.write("rewrite.json", &receipt, true)?;
    if audit
        .info
        .get("aof_rewrite_in_progress")
        .map(String::as_str)
        != Some("1")
    {
        let _: String = tokio::time::timeout(
            Duration::from_secs(3),
            redis::cmd("BGREWRITEAOF").query_async(&mut conn),
        )
        .await
        .map_err(|_| Error::RedisUnavailable)?
        .map_err(|_| Error::LifecycleHold)?;
    }
    let result = tokio::time::timeout(Duration::from_secs(120), async {
        loop {
            let info = data::info_for(c, &mut conn, false).await?;
            if info.get("aof_rewrite_in_progress").map(String::as_str) == Some("0") {
                if info.get("aof_last_bgrewrite_status").map(String::as_str) != Some("ok") {
                    return Err(Error::LifecycleHold);
                }
                return Ok(info);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .map_err(|_| Error::LifecycleHold)??;
    let after = data::audit_for(c, false).await?;
    if serde_json::to_value(&audit.points).map_err(|_| Error::LifecycleHold)?
        != serde_json::to_value(&after.points).map_err(|_| Error::LifecycleHold)?
    {
        return Err(Error::CanonicalIntegrity);
    }
    receipt["phase"] = "terminal".into();
    receipt["completed_at_ms"] = super::now().into();
    receipt["persistence"] = serde_json::to_value(result).map_err(|_| Error::LifecycleHold)?;
    d.write("rewrite.json", &receipt, true)?;
    Ok(receipt)
}
/// Export exactly one MSK calendar day, including original public payloads/proofs.
/// State/credentials/config/Redis metadata and AOF are never exported.
pub async fn export_day(c: &Config, date: &str) -> Result<serde_json::Value> {
    let date = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|_| Error::Config)?;
    let day = date
        .and_hms_opt(0, 0, 0)
        .ok_or(Error::Config)?
        .and_utc()
        .timestamp_millis()
        - 10800000;
    if day < 86400000 || day > super::now() {
        return Err(Error::Config);
    }
    let d = Disk::lock(c, false)?;
    let a = stopped(&d)?;
    if blocked(&d)? {
        return Err(Error::LifecycleHold);
    }
    data::check_stopped_identity(c, &d, &a).await?;
    data::audit_for(c, false).await?;
    let k = c.continuous.as_ref().ok_or(Error::Config)?;
    let mut conn = data::connection(c).await?;
    let floors = data::floors(c, &mut conn).await?;
    let mut rows = std::collections::BTreeMap::new();
    let mut bytes = 0;
    for i in &c.instruments {
        for suffix in ["m1", "m10", "sessions"] {
            let key = format!(
                "{}:{}:{suffix}",
                c.prefix(),
                i.symbol().to_ascii_lowercase()
            );
            let mut cursor = format!("{day}-0");
            let mut values = Vec::new();
            loop {
                let page: redis::streams::StreamRangeReply = tokio::time::timeout(
                    Duration::from_secs(3),
                    redis::cmd("XRANGE")
                        .arg(&key)
                        .arg(&cursor)
                        .arg(format!("({}-0", day + 86400000))
                        .arg("COUNT")
                        .arg(16)
                        .query_async(&mut conn),
                )
                .await
                .map_err(|_| Error::RedisUnavailable)?
                .map_err(|_| Error::CanonicalIntegrity)?;
                if page.ids.is_empty() {
                    break;
                }
                for row in &page.ids {
                    let field = |name: &str| {
                        redis::from_redis_value::<String>(
                            row.map.get(name).ok_or(Error::CanonicalIntegrity)?,
                        )
                        .map_err(|_| Error::CanonicalIntegrity)
                    };
                    let payload = field("payload")?;
                    bytes += payload.len();
                    if bytes > 64 * 1024 * 1024
                        || values.len() >= k.capacity.max_m1_rows.max(k.capacity.max_m10_rows)
                    {
                        return Err(Error::Capacity);
                    }
                    values.push((row.id.clone(), field("values_sha256")?, payload));
                }
                cursor = format!("({}", page.ids.last().ok_or(Error::CanonicalIntegrity)?.id);
            }
            rows.insert(key, values);
        }
    }
    let name = format!("export-{date}.json");
    let out = serde_json::json!({"schema":"finam.md.day-export.v1","dataset":c.run_id,"day_start_ms":day,
        "exported_at_ms":super::now(),"rows":rows,"floors":floors,"contains_private_inputs":false,"complete_history_claim":false});
    if d.free_bytes()?
        < k.capacity
            .min_free_disk_bytes
            .saturating_add((bytes as u64).saturating_mul(4))
    {
        return Err(Error::Capacity);
    }
    // Immutable names: never overwrite an earlier incident/export.
    d.write(&name, &out, false)?;
    Ok(
        serde_json::json!({"file":name,"sha256":d.raw_hash(&name)?,"bounded_day":true,"contains_private_inputs":false}),
    )
}
