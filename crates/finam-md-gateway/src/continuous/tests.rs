use super::*;
use std::{os::unix::fs::PermissionsExt, path::PathBuf};

pub(crate) struct Directory(pub PathBuf);
impl Directory {
    pub fn new() -> Self {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            ".lifecycle-fixture-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        std::fs::create_dir(&p).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700)).unwrap();
        Self(p)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
pub(crate) fn config(root: &Directory, url: String) -> Config {
    Config::parse(&serde_json::to_vec(&serde_json::json!({
        "schema_version":2,"run_id":format!("continuous-fixture-{}-{}",std::process::id(),&digest(root.0.to_string_lossy().as_bytes())[..12]),
        "account_id":"fixture-selected","secret_file":"/fixture/secret","redis_url":url,
        "instruments":["imoexf","usdrubf","riz6"],"bootstrap_minutes":30,"m10":true,
        "continuous":{"mode":"continuous","state_dir":root.0,"calendar_policy_file":root.0.join("calendar.json"),
            "retention":{"m1_days":7,"m10_days":32,"archive_days":90},
            "capacity":{"redis_maxmemory_bytes":134217728,"min_free_disk_bytes":1048576,
                "archive_max_bytes":67108864,"max_m1_rows":20000,"max_m10_rows":10000,"max_session_rows":256}}
    })).unwrap()).unwrap()
}
pub(crate) fn policy(c: &Config, windows: serde_json::Value) {
    let mut windows = windows;
    let n = now();
    let path = &c.continuous.as_ref().unwrap().calendar_policy_file;
    if let Ok(raw) = std::fs::read(path) {
        if let Ok(old) = serde_json::from_slice::<serde_json::Value>(&raw) {
            if let Some(prior) = old["windows"].as_array() {
                for w in prior {
                    if !windows.as_array().unwrap().contains(w) {
                        windows.as_array_mut().unwrap().push(w.clone());
                    }
                }
            }
        }
    }
    let revision = std::fs::read(path)
        .ok()
        .and_then(|v| serde_json::from_slice::<serde_json::Value>(&v).ok())
        .and_then(|v| v["revision"].as_u64())
        .unwrap_or(0)
        + 1;
    let temp = path.with_extension("new");
    std::fs::write(&temp,serde_json::to_vec(&serde_json::json!({"schema":"finam.md.continuous-calendar-veto.v1",
        "dataset_id":c.run_id,"revision":revision,"valid_from_ms":n-86400000,"valid_until_ms":n+86400000,"windows":windows})).unwrap()).unwrap();
    std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::rename(temp, path).unwrap();
}
pub(crate) async fn prepare_redis(c: &Config) {
    let mut conn = data::connection(c).await.unwrap();
    for (key, val) in [
        (
            "maxmemory",
            c.continuous
                .as_ref()
                .unwrap()
                .capacity
                .redis_maxmemory_bytes
                .to_string(),
        ),
        ("maxmemory-policy", "noeviction".into()),
        ("appendfsync", "always".into()),
        ("appendonly", "yes".into()),
        ("auto-aof-rewrite-percentage", "0".into()),
    ] {
        let _: String = redis::cmd("CONFIG")
            .arg("SET")
            .arg(key)
            .arg(val)
            .query_async(&mut conn)
            .await
            .unwrap();
    }
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let info = data::info(c, &mut conn).await.unwrap();
            if info.get("aof_rewrite_in_progress").map(String::as_str) == Some("0") {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
}
pub(crate) fn approve(c: &Config, clear: Vec<String>) {
    let d = disk::Disk::lock(c, false).unwrap();
    let h: BTreeMap<String, Hold> = if d.exists("holds.json").unwrap() {
        d.read("holds.json").unwrap()
    } else {
        BTreeMap::new()
    };
    d.write("operator-approval.json",&serde_json::json!({"schema":"finam.md.operator-approval.v1","dataset":c.run_id,
        "attempt_sha256":d.raw_hash("attempt.json").unwrap(),"holds_sha256":hash(&h).unwrap(),
        "reason_code":"FIXTURE_EXPLICIT_INSPECTION","approval_id":instance_token(c).unwrap(),"clear_holds":clear}),true).unwrap();
}
#[tokio::test(start_paused = true)]
async fn actual_lifetime_branch_continuous_survives_24h_bounded_expires() {
    let bounded = tokio::spawn(crate::service::lifetime(Some(30)));
    let continuous = tokio::spawn(crate::service::lifetime(None));
    tokio::task::yield_now().await;
    tokio::time::advance(std::time::Duration::from_secs(29)).await;
    assert!(!bounded.is_finished());
    tokio::time::advance(std::time::Duration::from_secs(90000)).await;
    bounded.await.unwrap();
    assert!(!continuous.is_finished());
    continuous.abort();
}
#[test]
fn explicit_continuous_never_means_missing_or_zero_bounded_duration() {
    let root = Directory::new();
    let c = config(&root, "redis://127.0.0.1:6379/15".into());
    assert!(c.run_for_seconds.is_none());
    assert!(c.continuous.is_some());
    for edit in [
        serde_json::json!({"schema_version":1}),
        serde_json::json!({"run_for_seconds":0}),
        serde_json::json!({"run_for_seconds":60}),
        serde_json::json!({"continuous":null}),
        serde_json::json!({"m10":false}),
        serde_json::json!({"redis_url":"redis://127.0.0.1/0"}),
    ] {
        let mut v = serde_json::to_value(&c).unwrap();
        for (k, val) in edit.as_object().unwrap() {
            v[k] = val.clone()
        }
        assert!(
            Config::parse(&serde_json::to_vec(&v).unwrap()).is_err(),
            "{edit}"
        );
    }
}
#[test]
fn writer_lock_covers_restarts_readers_and_maintenance() {
    let root = Directory::new();
    let c = config(&root, "redis://127.0.0.1:6379/15".into());
    let a = disk::Disk::lock(&c, false).unwrap();
    assert!(disk::Disk::lock(&c, false).is_err());
    a.write("status.json", &serde_json::json!({"fixture":true}), false)
        .unwrap();
    let reader = disk::Disk::reader(&c).unwrap();
    assert_eq!(
        reader.read::<serde_json::Value>("status.json").unwrap()["fixture"],
        true
    );
    assert!(reader
        .write("status.json", &serde_json::json!({}), true)
        .is_err());
    drop(a);
    assert!(disk::Disk::lock(&c, false).is_ok());
}
#[test]
fn atomic_files_detect_corruption_binding_symlink_and_replay() {
    let root = Directory::new();
    let mut c = config(&root, "redis://127.0.0.1:6379/15".into());
    let d = disk::Disk::lock(&c, false).unwrap();
    d.write(
        "attempt.json",
        &serde_json::json!({"phase":"running"}),
        false,
    )
    .unwrap();
    assert!(d
        .write("attempt.json", &serde_json::json!({}), false)
        .is_err());
    c.run_id.push_str("-other");
    assert!(disk::Disk::reader(&c)
        .unwrap()
        .read::<serde_json::Value>("attempt.json")
        .is_err());
    let p = root.0.join("attempt.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    v["body"]["phase"] = "terminal".into();
    std::fs::write(&p, serde_json::to_vec(&v).unwrap()).unwrap();
    assert!(d.read::<serde_json::Value>("attempt.json").is_err());
    std::os::unix::fs::symlink(&p, root.0.join("link.json")).unwrap();
    assert!(d.read::<serde_json::Value>("link.json").is_err());
}
#[test]
fn exceptional_veto_is_not_weekend_quiet_and_disconnect_is_distinct() {
    let root = Directory::new();
    let c = config(&root, "redis://127.0.0.1:6379/15".into());
    let n = now();
    policy(&c, serde_json::json!([]));
    let p = veto::Policy::load(&c, n).unwrap();
    assert!(p.permits(n, n + 60000));
    assert!(!p.disconnect(n));
    policy(
        &c,
        serde_json::json!([{"from_ms":n-1000,"to_ms":n+60000,"action":"publication_veto","official_url":"https://www.moex.com/fixture"}]),
    );
    let p = veto::Policy::load(&c, n).unwrap();
    assert!(!p.permits(n, n + 60000));
    assert!(!p.disconnect(n));
    policy(
        &c,
        serde_json::json!([{"from_ms":n-1000,"to_ms":n+60000,"action":"disconnect","official_url":"https://www.moex.com/fixture"}]),
    );
    let p = veto::Policy::load(&c, n).unwrap();
    assert!(p.disconnect(n));
    assert!(p.validate("foreign", n).is_err());
    assert!(p.validate(&c.run_id, n + 2 * 86400000).is_err());
}

#[test]
fn status_never_promotes_stale_stopped_or_hold_to_readiness() {
    let root = Directory::new();
    let c = config(&root, "redis://127.0.0.1:6379/15".into());
    policy(&c, serde_json::json!([]));
    let d = disk::Disk::lock(&c, false).unwrap();
    let mut s = Status {
        schema: "finam.md.continuous-status.v1".into(),
        dataset: c.run_id.clone(),
        instance: "a".repeat(64),
        pid: std::process::id(),
        os_start: os_start(std::process::id()),
        at_ms: now() - 20000,
        started_at_ms: now() - 300000,
        process: "RUNNING".into(),
        lines: BTreeMap::from([(
            "imoexf:60".into(),
            Line {
                phase: "READY".into(),
                auth_expires_at_ms: Some(now() + 60000),
                last_ws_open_ms: Some(now() - 120000),
                ..Default::default()
            },
        )]),
        schedule: BTreeMap::from([("imoexf".into(), ("quiet".into(), now()))]),
        redis: BTreeMap::from([("monitor_status".into(), "HEALTHY".into())]),
        free_disk_bytes: None,
        holds: BTreeMap::new(),
        reason: None,
        exchange_disconnect: false,
        model_readiness: false,
        orders: false,
    };
    d.write(
        "attempt.json",
        &Attempt {
            schema: "finam.md.continuous-attempt.v1".into(),
            instance: s.instance.clone(),
            phase: "running".into(),
            orderly: false,
            points: BTreeMap::new(),
            holds_hash: hash(&BTreeMap::<String, Hold>::new()).unwrap(),
            reason: None,
            epoch: None,
        },
        true,
    )
    .unwrap();
    d.write("status.json", &s, true).unwrap();
    let v = inspect(&c).unwrap();
    assert_eq!(v["status_fresh"], false);
    assert_eq!(v["lines"]["imoexf:60"]["transport_ready"], false);
    assert_eq!(v["schedule"]["imoexf"][0], "quiet");
    assert_eq!(v["exceptional_publication_veto"], false);
    s.at_ms = now();
    s.process = "STOPPED".into();
    d.write("status.json", &s, true).unwrap();
    let v = inspect(&c).unwrap();
    assert_eq!(v["lines"]["imoexf:60"]["fresh_ws_data"], false);
    assert_eq!(v["model_readiness"], false);
    assert_eq!(v["server_validation"], "NOT_RUN_FILE_ONLY");
    s.process = "RUNNING".into();
    s.at_ms = now();
    let line = s.lines.get_mut("imoexf:60").unwrap();
    line.phase = "CONNECTING".into();
    line.generation = 2;
    line.last_ws_generation = Some(1);
    line.plan_day_ms = Some(crate::m10::calendar::day_start(now()).unwrap() - 86400000);
    line.accounted_slots = Some(102);
    line.next_due_at_ms = None;
    s.schedule
        .insert("imoexf".into(), ("unknown".into(), now()));
    d.write("status.json", &s, true).unwrap();
    let v = inspect(&c).unwrap();
    assert_eq!(v["lines"]["imoexf:60"]["recent_ws_data"], true);
    assert_eq!(v["lines"]["imoexf:60"]["fresh_ws_data"], false);
    assert_eq!(
        v["lines"]["imoexf:60"]["canonical_accounting_current"],
        false
    );
    assert_eq!(v["lines"]["imoexf:60"]["accounting_status"], "UNKNOWN");
    s.process = "RUNNING".into();
    s.at_ms = now();
    let line = s.lines.get_mut("imoexf:60").unwrap();
    line.phase = "CONNECTING".into();
    line.generation = 2;
    line.last_ws_generation = Some(1);
    line.plan_day_ms = Some(crate::m10::calendar::day_start(now()).unwrap() - 86400000);
    line.accounted_slots = Some(102);
    line.next_due_at_ms = None;
    s.schedule
        .insert("imoexf".into(), ("unknown".into(), now()));
    d.write("status.json", &s, true).unwrap();
    let v = inspect(&c).unwrap();
    assert_eq!(v["lines"]["imoexf:60"]["recent_ws_data"], true);
    assert_eq!(v["lines"]["imoexf:60"]["fresh_ws_data"], false);
    assert_eq!(
        v["lines"]["imoexf:60"]["canonical_accounting_current"],
        false
    );
    assert_eq!(v["lines"]["imoexf:60"]["accounting_status"], "UNKNOWN");
}

#[test]
fn failed_or_unknown_persistence_and_pressure_are_not_healthy() {
    let root = Directory::new();
    let c = config(&root, "redis://127.0.0.1:6379/15".into());
    let all = BTreeMap::from([
        ("aof_enabled".into(), "1".into()),
        ("aof_last_write_status".into(), "ok".into()),
        ("aof_last_bgrewrite_status".into(), "ok".into()),
        ("maxmemory_policy".into(), "noeviction".into()),
        ("maxmemory".into(), "134217728".into()),
        ("used_memory".into(), "1000000".into()),
    ]);
    data::validate_info(&c, &all, true).unwrap();
    for (key, value) in [
        ("aof_enabled", "0"),
        ("aof_last_write_status", "err"),
        ("aof_last_bgrewrite_status", "err"),
        ("maxmemory_policy", "allkeys-lru"),
        ("maxmemory", "0"),
        ("used_memory", "UNKNOWN"),
    ] {
        let mut bad = all.clone();
        bad.insert(key.into(), value.into());
        assert!(data::validate_info(&c, &bad, true).is_err());
    }
    for key in all.keys() {
        let mut bad = all.clone();
        bad.remove(key);
        assert!(data::validate_info(&c, &bad, true).is_err());
    }
    let mut pressure = all.clone();
    pressure.insert("used_memory".into(), "134217728".into());
    assert_eq!(
        data::validate_info(&c, &pressure, true),
        Err(Error::Capacity)
    );
    data::validate_info(&c, &pressure, false).unwrap(); // explicit stopped maintenance may free capacity
    for e in [
        Error::CanonicalIntegrity,
        Error::Protocol,
        Error::AuthBinding,
        Error::CalendarVeto,
        Error::Capacity,
        Error::LifecycleHold,
    ] {
        assert!(!e.retryable());
    }
}
