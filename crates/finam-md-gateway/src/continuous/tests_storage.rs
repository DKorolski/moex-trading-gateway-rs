//! Actual retained Store/Publisher/Redis tests, not a transcript of the algorithm.
use super::{tests::*, *};
use crate::{
    m10::{
        calendar::Calendar,
        store::{Eod, Session, Store},
        Plan, Slot,
    },
    publication::Publisher,
};
use chrono::{DateTime, Utc};
use serde_json::json;

pub(super) fn plan(i: ShadowInstrument, day: i64) -> Plan {
    plan_length(i, day, 36000000, 3)
}
pub(super) fn plan_length(i: ShadowInstrument, day: i64, offset: i64, slots: i64) -> Plan {
    let text = |at| {
        DateTime::<Utc>::from_timestamp_millis(at)
            .unwrap()
            .to_rfc3339()
    };
    let raw = json!({"symbol":i.venue_symbol(),"sessions":[{"type":"CORE_TRADING","interval":{
        "start_time":text(day+offset),"end_time":text(day+offset+slots*600000)}}]})
    .to_string();
    let n = DateTime::<Utc>::from_timestamp_millis(day + offset - 60000).unwrap();
    Calendar::admit(
        broker_finam::PrimaryScheduleSnapshotV1 {
            endpoint: format!(
                "https://api.finam.ru/v1/assets/{}/schedule",
                i.venue_symbol()
            ),
            symbol: i.venue_symbol().into(),
            requested_at: n,
            received_at: n,
            status: 200,
            transport_complete: true,
            declared_body_bytes: Some(raw.len() as u64),
            response_sha256: digest(raw.as_bytes()),
            raw_body: raw,
        },
        i,
        n.timestamp_millis(),
    )
    .unwrap()
    .plan(day)
    .unwrap()
    .unwrap()
}

#[tokio::test]
#[ignore = "requires disposable local Redis; local capacity measurement, not production sizing"]
async fn continuous_capacity_7_days_m1_32_days_m10_three_instruments_and_aof_rewrite() {
    let (_root, mut c) = fixture().await;
    c.continuous
        .as_mut()
        .unwrap()
        .capacity
        .redis_maxmemory_bytes = 512 * 1024 * 1024;
    prepare_redis(&c).await;
    let day = crate::m10::calendar::day_start(now()).unwrap();
    let began = std::time::Instant::now();
    let mut payload_bytes = 0u64;
    for i in &c.instruments {
        let source = Publisher::connect(&c.redis_url, &c.prefix(), *i)
            .await
            .unwrap();
        let store = Store::new(source.clone(), &c.prefix(), *i);
        for age in (1..=32).rev() {
            let p = plan_length(*i, day - age * 86400000, 25200000, 102);
            store
                .append_session(&Session::Plan(p.clone()))
                .await
                .unwrap();
            for label in &p.labels {
                let s = Slot::historical_fixture(
                    &p,
                    *label,
                    crate::m10::tests::raw(&p, *label, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]),
                );
                if age <= 7 {
                    for row in &s.m1 {
                        source.publish(row).await.unwrap();
                        payload_bytes += serde_json::to_vec(row).unwrap().len() as u64;
                    }
                }
                payload_bytes += serde_json::to_vec(&s).unwrap().len() as u64;
                store.append_slot(&s, &p).await.unwrap();
            }
            let e = Eod::build(p.clone(), store.day_slots(&p).await.unwrap(), now()).unwrap();
            store.append_session(&Session::Eod(e)).await.unwrap();
        }
    }
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    r.finish(true, false).await.unwrap();
    drop(r);
    let checked = data::audit(&c).await.unwrap();
    for lane in ["imoexf", "usdrubf", "riz6"] {
        assert_eq!(checked.counts[lane], [7140, 3264, 64]);
    }
    let result = rewrite(&c).await.unwrap();
    println!(
        "CAPACITY_MEASUREMENT {}",
        json!({"scope":"LOCAL_SYNTHETIC_NOT_NATIVE_DEPLOYMENT_LIMITS","instruments":3,
        "m1_days":7,"m10_days":32,"archive_days_parameter":90,"labels_per_day_per_instrument":102,
        "m1_rows":21420,"m10_rows":9792,"session_rows":192,"serialized_bar_payload_bytes":payload_bytes,
        "redis_before":checked.info,"rewrite":result,"elapsed_seconds":began.elapsed().as_secs_f64(),
        "production_limits_final":false,"archive_90_days_not_claimed_as_hot_redis":true})
    );
}
pub(super) async fn seed(c: &Config, days: &[(i64, bool)]) {
    for i in &c.instruments {
        let source = Publisher::connect(&c.redis_url, &c.prefix(), *i)
            .await
            .unwrap();
        let store = Store::new(source.clone(), &c.prefix(), *i);
        for (day, closed) in days {
            let p = plan(*i, *day);
            store
                .append_session(&Session::Plan(p.clone()))
                .await
                .unwrap();
            let labels = if *closed { p.labels.len() } else { 1 };
            for label in p.labels.iter().take(labels) {
                let s = Slot::historical_fixture(
                    &p,
                    *label,
                    crate::m10::tests::raw(&p, *label, &[1, 8]),
                );
                for row in &s.m1 {
                    source.publish(row).await.unwrap();
                }
                store.append_slot(&s, &p).await.unwrap();
            }
            if *closed {
                let e = Eod::build(p.clone(), store.day_slots(&p).await.unwrap(), now()).unwrap();
                store.append_session(&Session::Eod(e)).await.unwrap();
            }
        }
    }
}
pub(super) async fn fixture() -> (Directory, Config) {
    let root = Directory::new();
    let c = config(&root, std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap());
    policy(&c, json!([]));
    prepare_redis(&c).await;
    initialize(&c).await.unwrap();
    (root, c)
}
#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn continuous_retention_7_32_90_preserves_eod_reopen_and_open_plan() {
    let (_root, c) = fixture().await;
    let day = crate::m10::calendar::day_start(now()).unwrap();
    seed(
        &c,
        &[
            (day - 40 * 86400000, true),
            (day - 20 * 86400000, true),
            (day - 2 * 86400000, true),
            (day - 86400000, false),
        ],
    )
    .await;
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    assert!(maintain(&c).await.is_err(), "same writer lock");
    r.finish(true, false).await.unwrap();
    drop(r);
    let before = data::audit(&c).await.unwrap();
    let result = maintain(&c).await.unwrap();
    assert_eq!(result["status"], "MANAGED_RETENTION_VERIFIED");
    let after = data::audit(&c).await.unwrap();
    for lane in ["imoexf", "usdrubf", "riz6"] {
        assert_eq!(before.counts[lane], [20, 10, 7]);
        assert_eq!(after.counts[lane], [14, 7, 5]);
        assert_eq!(before.points[lane].m1, after.points[lane].m1);
        assert_eq!(before.points[lane].m10, after.points[lane].m10);
        assert_eq!(before.points[lane].sessions, after.points[lane].sessions);
    }
    // M1 can expire sooner than M10: old M10 embeds admitted evidence and EOD
    // validation must remain strict, not demand the retired hot M1 a second time.
    maintain(&c).await.unwrap();
    let after = data::audit(&c).await.unwrap();
    assert_eq!(after.counts["imoexf"], [8, 7, 5]);
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    r.finish(true, false).await.unwrap();
    println!("RETENTION_PASS 7_32_90=true shorter_m1=true last_eod_open_plan_tail_preserved=true strict_reopen=true");
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn continuous_missing_marker_corruption_and_quota_never_reinitialize() {
    let (_root, mut c) = fixture().await;
    let day = crate::m10::calendar::day_start(now()).unwrap();
    seed(&c, &[(day - 40 * 86400000, true), (day - 86400000, true)]).await;
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    r.finish(true, false).await.unwrap();
    drop(r);
    let before = data::audit(&c).await.unwrap();
    c.continuous.as_mut().unwrap().capacity.archive_max_bytes = 1048576;
    // Explicit resource failure must not trim retained source data.
    c.continuous.as_mut().unwrap().capacity.min_free_disk_bytes = u64::MAX;
    assert!(maintain(&c).await.is_err());
    assert_eq!(before.counts, data::audit(&c).await.unwrap().counts);
    c.continuous.as_mut().unwrap().capacity.min_free_disk_bytes = 1048576;
    let mut conn = data::connection(&c).await.unwrap();
    let key = format!("{}:dataset", c.prefix());
    let old = data::get(&mut conn, &key).await.unwrap().unwrap();
    let _: usize = redis::cmd("DEL")
        .arg(&key)
        .query_async(&mut conn)
        .await
        .unwrap();
    assert!(Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .is_err());
    assert!(initialize(&c).await.is_err());
    let _: String = redis::cmd("SET")
        .arg(&key)
        .arg(old)
        .query_async(&mut conn)
        .await
        .unwrap();
    approve(&c, vec![]);
    acknowledge(&c).await.unwrap();
    let _: usize = redis::cmd("XDEL")
        .arg(format!("{}:imoexf:m10", c.prefix()))
        .arg(format!("{}-0", day - 40 * 86400000 + 36000000))
        .query_async(&mut conn)
        .await
        .unwrap();
    assert_eq!(data::audit(&c).await.err(), Some(Error::CanonicalIntegrity));
    assert!(Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .is_err());
    approve(&c, vec![]);
    assert!(
        acknowledge(&c).await.is_err(),
        "approval cannot repair corruption"
    );
}

#[test]
fn calendar_revision_is_durable_and_same_revision_cannot_change_content() {
    let root = Directory::new();
    let c = config(&root, "redis://127.0.0.1:6379/15".into());
    policy(&c, json!([]));
    let p = veto::Policy::load(&c, now()).unwrap();
    {
        let d = disk::Disk::lock(&c, false).unwrap();
        accept_policy(&d, &p).unwrap();
    }
    let d = disk::Disk::lock(&c, false).unwrap();
    let mut changed = veto::Policy::load(&c, now()).unwrap();
    changed.valid_until_ms += 1;
    assert_eq!(accept_policy(&d, &changed), Err(Error::Calendar));
    changed.revision += 1;
    accept_policy(&d, &changed).unwrap();
    assert_eq!(accept_policy(&d, &p), Err(Error::Calendar));
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn continuous_retention_interruption_replays_exact_archive_and_floor() {
    for stage in [1, 2, 3] {
        let (_root, c) = fixture().await;
        let day = crate::m10::calendar::day_start(now()).unwrap();
        seed(&c, &[(day - 40 * 86400000, true), (day - 86400000, true)]).await;
        let r = Runtime::open(&c, instance_token(&c).unwrap())
            .await
            .unwrap();
        r.finish(true, false).await.unwrap();
        drop(r);
        maintenance::FAULT.store(stage, std::sync::atomic::Ordering::SeqCst);
        let outcome = maintain(&c).await;
        maintenance::FAULT.store(0, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(outcome.err(), Some(Error::Stopped));
        assert!(Runtime::open(&c, instance_token(&c).unwrap())
            .await
            .is_err());
        let result = maintain(&c).await.unwrap();
        assert_eq!(result["status"], "MANAGED_RETENTION_VERIFIED");
        assert_eq!(data::audit(&c).await.unwrap().counts["imoexf"], [6, 3, 2]);
        let r = Runtime::open(&c, instance_token(&c).unwrap())
            .await
            .unwrap();
        r.finish(true, false).await.unwrap();
    }
    println!("RETENTION_INTERRUPTION_PASS after_archive=true after_redis_commit=true after_floor_readback=true blocked_until_verified=true");
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn continuous_manual_rewrite_and_bounded_public_export_preserve_dataset() {
    let (_root, c) = fixture().await;
    let day = crate::m10::calendar::day_start(now()).unwrap() - 86400000;
    seed(&c, &[(day, true)]).await;
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    assert!(rewrite(&c).await.is_err());
    r.finish(true, false).await.unwrap();
    drop(r);
    let before = data::audit(&c).await.unwrap();
    let result = rewrite(&c).await.unwrap();
    assert_eq!(result["phase"], "terminal");
    assert_eq!(result["persistence"]["aof_last_bgrewrite_status"], "ok");
    assert_eq!(before.counts, data::audit(&c).await.unwrap().counts);
    let date = DateTime::<Utc>::from_timestamp_millis(day + 10800000)
        .unwrap()
        .format("%Y-%m-%d")
        .to_string();
    let exported = export_day(&c, &date).await.unwrap();
    assert_eq!(exported["contains_private_inputs"], false);
    assert!(
        export_day(&c, &date).await.is_err(),
        "immutable export name"
    );
    let d = disk::Disk::reader(&c).unwrap();
    let body: serde_json::Value = d.read(exported["file"].as_str().unwrap()).unwrap();
    let raw = body.to_string();
    for banned in [
        "account_id",
        "redis_url",
        "secret_file",
        "dummy-access",
        "password",
    ] {
        assert!(!raw.contains(banned));
    }
    assert_eq!(body["complete_history_claim"], false);
    assert_eq!(body["rows"].as_object().unwrap().len(), 9);
    println!("MANAGED_REWRITE_PASS actual_aof_rewrite=true strict_after_audit=true export_one_day=true immutable=true no_private_inputs=true");
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn continuous_partial_trim_acl_and_security_holds_are_not_false_success() {
    let (_root, c) = fixture().await;
    let day = crate::m10::calendar::day_start(now()).unwrap();
    seed(&c, &[(day - 40 * 86400000, true), (day - 86400000, true)]).await;
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    r.finish(true, false).await.unwrap();
    drop(r);
    let mut conn = data::connection(&c).await.unwrap();
    let user = format!("maintenance_fixture_{}", std::process::id());
    let _: String = redis::cmd("ACL")
        .arg("SETUSER")
        .arg(&user)
        .arg("reset")
        .arg("on")
        .arg(">dummy-local-only")
        .arg(format!("~{}:*", c.prefix()))
        .arg("+@all")
        .arg("-xtrim")
        .query_async(&mut conn)
        .await
        .unwrap();
    let mut restricted = c.clone();
    let uri = c.redis_url.strip_prefix("redis://").unwrap();
    restricted.redis_url = format!("redis://{user}:dummy-local-only@{uri}");
    assert!(maintain(&restricted).await.is_err());
    assert!(data::get(&mut conn, &format!("{}:retention", c.prefix()))
        .await
        .unwrap()
        .is_none());
    assert_eq!(data::audit(&c).await.unwrap().counts["imoexf"], [12, 6, 4]);
    // Simulate a lost process after a non-rollback script changed metadata and
    // one stream only. The pinned archive, not a general integrity waiver,
    // authorizes an explicit completion of just these expired ranges.
    let d = disk::Disk::lock(&c, false).unwrap();
    let intent: serde_json::Value = d.read("maintenance.json").unwrap();
    let archive: serde_json::Value = d.read(intent["archive"].as_str().unwrap()).unwrap();
    let after = archive["after"].as_str().unwrap();
    let floors: serde_json::Value = serde_json::from_str(after).unwrap();
    let _: String = redis::cmd("SET")
        .arg(format!("{}:retention", c.prefix()))
        .arg(after)
        .query_async(&mut conn)
        .await
        .unwrap();
    let _: usize = redis::cmd("XTRIM")
        .arg(format!("{}:imoexf:m10", c.prefix()))
        .arg("MINID")
        .arg("=")
        .arg(format!("{}-0", floors["imoexf"]["m10"].as_i64().unwrap()))
        .query_async(&mut conn)
        .await
        .unwrap();
    drop(d);
    assert!(Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .is_err());
    maintain(&c).await.unwrap();
    let _: usize = redis::cmd("ACL")
        .arg("DELUSER")
        .arg(&user)
        .query_async(&mut conn)
        .await
        .unwrap();
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    r.latch(ShadowInstrument::Riz6, 60, Error::AuthBinding)
        .unwrap();
    assert!(r.held(ShadowInstrument::Usdrubf, 600));
    r.finish(true, true).await.unwrap();
    drop(r);
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    assert!(r.held(ShadowInstrument::Imoexf, 60));
    r.finish(true, true).await.unwrap();
    println!("PARTIAL_MAINTENANCE_PASS acl_precheck_no_trim=true partial_script_replay=true no_run_during_pending=true security_latch_global_sticky=true");
}

#[tokio::test]
#[ignore = "starts and removes its own additional loopback Redis only"]
async fn continuous_aof_sigkill_restart_exact_resume_and_unexpected_empty_hold() {
    use std::process::{Child, Command, Stdio};
    struct Owned(Child);
    impl Drop for Owned {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let state = Directory::new();
    let redis_dir = Directory::new();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let c = config(&state, format!("redis://127.0.0.1:{port}/15"));
    policy(&c, json!([]));
    let start = || {
        Owned(
            Command::new("redis-server")
                .args([
                    "--bind",
                    "127.0.0.1",
                    "--port",
                    &port.to_string(),
                    "--save",
                    "",
                    "--appendonly",
                    "yes",
                    "--appendfsync",
                    "always",
                    "--auto-aof-rewrite-percentage",
                    "0",
                    "--maxmemory",
                    "128mb",
                    "--maxmemory-policy",
                    "noeviction",
                    "--dir",
                ])
                .arg(&redis_dir.0)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        )
    };
    let mut server = start();
    prepare_redis(&c).await;
    initialize(&c).await.unwrap();
    let day = crate::m10::calendar::day_start(now()).unwrap();
    seed(&c, &[(day - 2 * 86400000, true), (day - 86400000, false)]).await;
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    r.finish(true, false).await.unwrap();
    drop(r);
    let before = data::audit(&c).await.unwrap();
    server.0.kill().unwrap();
    server.0.wait().unwrap();
    drop(server);
    let _server = start();
    // Reconnect does not initialize, delete a latch or reset the stable descriptor.
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    r.finish(true, false).await.unwrap();
    drop(r);
    let after = data::audit(&c).await.unwrap();
    assert_eq!(before.counts, after.counts);
    assert_eq!(
        serde_json::to_value(before.points).unwrap(),
        serde_json::to_value(after.points).unwrap()
    );
    let mut conn = data::connection(&c).await.unwrap();
    for i in &c.instruments {
        for suffix in ["m1", "m10", "sessions", "m10-frontier"] {
            let _: usize = redis::cmd("DEL")
                .arg(format!(
                    "{}:{}:{suffix}",
                    c.prefix(),
                    i.symbol().to_ascii_lowercase()
                ))
                .query_async(&mut conn)
                .await
                .unwrap();
        }
    }
    assert!(Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .is_err());
    println!("AOF_PROCESS_RESTART_PASS redis_sigkill=true identical_m1_m10_plan_frontier_tail=true open_plan=true empty_not_bootstrap=true");
}
