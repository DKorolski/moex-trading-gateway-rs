//! Actual source Store/CAS/Runtime with a disposable Redis, never the VPS/dataset.
use super::{tests::*, tests_storage, *};
use crate::{
    m10::{
        store::{
            receipts::{Failure, Provenance},
            Eod, Session, Store,
        },
        Plan, Slot,
    },
    publication::Publisher,
};
use broker_finam::ShadowInstrument;
use serde_json::json;
use std::time::Duration;

pub(super) async fn setup() -> (Directory, Config, Arc<Runtime>, Store, Plan) {
    let root = Directory::new();
    let mut c = config(&root, std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap());
    c.m10_receipts = true;
    c.validate().unwrap();
    policy(&c, json!([]));
    prepare_redis(&c).await;
    initialize(&c).await.unwrap();
    let p = tests_storage::plan(
        ShadowInstrument::Imoexf,
        crate::m10::calendar::day_start(now()).unwrap() - 86400000,
    );
    let src = Publisher::connect(&c.redis_url, &c.prefix(), p.instrument)
        .await
        .unwrap();
    let store = Store::new(src.clone(), &c.prefix(), p.instrument);
    store
        .append_session(&Session::Plan(p.clone()))
        .await
        .unwrap();
    for (n, label) in p.labels.iter().enumerate() {
        let minutes = if n == 1 { vec![] } else { vec![1, 8] };
        let s = Slot::historical_fixture(&p, *label, crate::m10::tests::raw(&p, *label, &minutes));
        for row in &s.m1 {
            src.publish(row).await.unwrap();
        }
        store.append_slot(&s, &p).await.unwrap();
    }
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    let source = Publisher::connect(&c.redis_url, &c.prefix(), p.instrument)
        .await
        .unwrap()
        .with_runtime(Some(r.clone()));
    (
        root,
        c.clone(),
        r,
        Store::new(source, &c.prefix(), p.instrument),
        p,
    )
}
pub(super) async fn canonical(c: &Config) -> serde_json::Value {
    let mut conn = data::connection(c).await.unwrap();
    let mut all = serde_json::Map::new();
    for i in &c.instruments {
        let root = format!("{}:{}", c.prefix(), i.symbol().to_ascii_lowercase());
        for suffix in ["m1", "m10", "sessions"] {
            let v: Vec<(String, Vec<String>)> = redis::cmd("XRANGE")
                .arg(format!("{root}:{suffix}"))
                .arg("-")
                .arg("+")
                .query_async(&mut conn)
                .await
                .unwrap();
            all.insert(format!("{root}:{suffix}"), json!(v));
        }
        let v: Option<String> = redis::cmd("GET")
            .arg(format!("{root}:m10-frontier"))
            .query_async(&mut conn)
            .await
            .unwrap();
        all.insert(root, json!(v));
    }
    for suffix in ["dataset", "started", "retention", "retention-archive"] {
        let v: Option<String> = redis::cmd("GET")
            .arg(format!("{}:{suffix}", c.prefix()))
            .query_async(&mut conn)
            .await
            .unwrap();
        all.insert(suffix.into(), json!(v));
    }
    json!(all)
}
pub(super) fn key(c: &Config, suffix: &str) -> String {
    format!("{}:imoexf:{suffix}", c.prefix())
}

#[test]
fn receipt_opt_in_preserves_legacy_config_and_binding() {
    let root = Directory::new();
    let c = config(&root, "redis://127.0.0.1:6379/15".into());
    assert!(!c.m10_receipts);
    let before = c.dataset_binding().unwrap();
    let mut enabled = c.clone();
    enabled.m10_receipts = true;
    enabled.validate().unwrap();
    assert_eq!(before, enabled.dataset_binding().unwrap());
    let raw = serde_json::to_value(&c).unwrap();
    assert!(raw.get("m10_receipts").is_none());
    let mut bad = enabled;
    bad.continuous = None;
    bad.schema_version = 1;
    bad.run_for_seconds = Some(30);
    assert!(bad.validate().is_err());
}

#[tokio::test]
#[ignore = "disposable local Redis only"]
async fn receipt_actual_cas_readback_empty_terminal_and_arrival_order() {
    let (_root, c, r, store, p) = setup().await;
    let before = canonical(&c).await;
    // Newer arrival first; older recovered identity MUST still be publishable.
    let newer = store
        .publication_receipt(&p, p.labels[2], &r, Provenance::ObservedPublication, 10)
        .await
        .unwrap();
    let older = store
        .publication_receipt(&p, p.labels[0], &r, Provenance::RecoveredContextOnly, 10)
        .await
        .unwrap();
    let empty = store
        .publication_receipt(&p, p.labels[1], &r, Provenance::ObservedPublication, 10)
        .await
        .unwrap();
    assert!(newer.receipt.terminal_slot && !newer.receipt.confirmed_empty);
    assert!(empty.receipt.confirmed_empty && !empty.receipt.terminal_slot);
    assert_eq!(older.receipt.provenance, Provenance::RecoveredContextOnly);
    assert!(newer.persistence_acknowledged_at_ms >= newer.receipt.receipt_prepared_at_ms);
    let id = |v: &str| {
        let (a, b) = v.split_once('-').unwrap();
        (a.parse::<u64>().unwrap(), b.parse::<u64>().unwrap())
    };
    assert!(id(&older.receipt_id) > id(&newer.receipt_id));
    let duplicate = store
        .publication_receipt(&p, p.labels[2], &r, Provenance::RecoveredContextOnly, 10)
        .await
        .unwrap();
    assert!(duplicate.reused_existing);
    assert_eq!(duplicate.receipt, newer.receipt);
    assert_eq!(duplicate.receipt_id, newer.receipt_id);
    assert_eq!(before, canonical(&c).await);
    println!(
        "RUST_WIRE_RECEIPT {}",
        json!({"canonical": before, "plan_payload": serde_json::to_string(&p).unwrap(),
            "ack": older, "receipt_payload": serde_json::to_string(&older.receipt).unwrap()})
    );
    // Terminal slot receipt is not an EOD receipt; existing EOD validation remains.
    assert!(matches!(
        store.session().await.unwrap(),
        Some(Session::Plan(_))
    ));
    let e = Eod::build(p.clone(), store.day_slots(&p).await.unwrap(), now()).unwrap();
    assert!(!e.complete_bars);
    store
        .append_session(&Session::Eod(e.clone()))
        .await
        .unwrap();
    store.verified_closed_day(&p).await.unwrap();
    r.finish(true, false).await.unwrap();
}

#[tokio::test]
#[ignore = "disposable local Redis only"]
async fn receipt_reply_loss_restart_no_minted_historical_live_time() {
    let (_root, c, r, store, p) = setup().await;
    let before = canonical(&c).await;
    assert!(matches!(
        store
            .fixture_discard_receipt_reply(&p, p.labels[0], &r, 10)
            .await,
        Err(Failure::Unavailable)
    ));
    let resolved = store
        .publication_receipt(&p, p.labels[0], &r, Provenance::RecoveredContextOnly, 10)
        .await
        .unwrap();
    assert!(resolved.reused_existing);
    let old = resolved.receipt.clone();
    r.finish(true, false).await.unwrap();
    drop(store);
    drop(r);
    let reopened = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    let src = Publisher::connect(&c.redis_url, &c.prefix(), p.instrument)
        .await
        .unwrap()
        .with_runtime(Some(reopened.clone()));
    let store = Store::new(src, &c.prefix(), p.instrument);
    let retained = store
        .publication_receipt(
            &p,
            p.labels[0],
            &reopened,
            Provenance::RecoveredContextOnly,
            10,
        )
        .await
        .unwrap();
    assert_eq!(retained.receipt, old);
    let missing = store
        .publication_receipt(
            &p,
            p.labels[1],
            &reopened,
            Provenance::RecoveredContextOnly,
            10,
        )
        .await
        .unwrap();
    assert_eq!(missing.receipt.provenance, Provenance::RecoveredContextOnly);
    assert!(missing.receipt.canonical_post_readback_at_ms > missing.receipt.close_ms + 2000);
    assert_eq!(before, canonical(&c).await);
    reopened.finish(true, false).await.unwrap();
}

#[tokio::test]
#[ignore = "harness kills and restarts only its owned local Redis7"]
async fn receipt_ack_survives_owned_redis_sigkill_aof_restart() {
    let sync = std::path::PathBuf::from(std::env::var("FINAM_MD_RECEIPT_RESTART_SYNC").unwrap());
    let (_root, c, r, store, p) = setup().await;
    let before = canonical(&c).await;
    let ack = store
        .publication_receipt(&p, p.labels[0], &r, Provenance::ObservedPublication, 10)
        .await
        .unwrap();
    r.finish(true, false).await.unwrap();
    drop(store);
    drop(r);
    std::fs::write(sync.join("ready"), b"acknowledged_under_aof_always").unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while !sync.join("resumed").exists() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "owned Redis restart harness timeout"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let reopened = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    let source = Publisher::connect(&c.redis_url, &c.prefix(), p.instrument)
        .await
        .unwrap()
        .with_runtime(Some(reopened.clone()));
    let store = Store::new(source, &c.prefix(), p.instrument);
    let restored = store
        .publication_receipt(
            &p,
            p.labels[0],
            &reopened,
            Provenance::RecoveredContextOnly,
            10,
        )
        .await
        .unwrap();
    assert!(restored.reused_existing);
    assert_eq!(restored.receipt, ack.receipt);
    assert_eq!(restored.receipt_id, ack.receipt_id);
    assert_eq!(restored.receipt_sha256, ack.receipt_sha256);
    assert_eq!(canonical(&c).await, before);
    reopened.finish(true, false).await.unwrap();
}

#[tokio::test]
#[ignore = "disposable local Redis only"]
async fn receipt_conflict_partial_index_capacity_never_rewrites_canonical() {
    let (_root, c, r, store, p) = setup().await;
    let before = canonical(&c).await;
    store
        .publication_receipt(&p, p.labels[0], &r, Provenance::ObservedPublication, 1)
        .await
        .unwrap();
    assert!(matches!(
        store
            .publication_receipt(&p, p.labels[1], &r, Provenance::ObservedPublication, 1)
            .await,
        Err(Failure::Unavailable)
    ));
    let mut conn = data::connection(&c).await.unwrap();
    let _: i64 = redis::cmd("HDEL")
        .arg(key(&c, "m10-receipt-index"))
        .arg(format!("{}-0", p.labels[0]))
        .query_async(&mut conn)
        .await
        .unwrap();
    assert!(matches!(
        store
            .publication_receipt(&p, p.labels[0], &r, Provenance::RecoveredContextOnly, 10)
            .await,
        Err(Failure::Conflict)
    ));
    assert_eq!(before, canonical(&c).await);
    assert!(!r.has_holds());
    r.finish(true, false).await.unwrap();
}

#[tokio::test]
#[ignore = "disposable local Redis only"]
async fn receipt_no_bar_before_canonical_and_real_integrity_stays_fatal() {
    let (_root, c, r, store, p) = setup().await;
    let mut missing = p.clone();
    missing.labels[0] += 60000;
    assert!(store
        .publication_receipt(
            &missing,
            missing.labels[0],
            &r,
            Provenance::ObservedPublication,
            10
        )
        .await
        .is_err());
    let mut conn = data::connection(&c).await.unwrap();
    let _: String = redis::cmd("SET")
        .arg(format!("{}:dataset", c.prefix()))
        .arg("foreign-marker")
        .query_async(&mut conn)
        .await
        .unwrap();
    assert!(matches!(
        store
            .publication_receipt(&p, p.labels[0], &r, Provenance::ObservedPublication, 10)
            .await,
        Err(Failure::Canonical(Error::LifecycleHold))
    ));
    assert!(r.finish(true, false).await.is_err());
}

#[tokio::test]
#[ignore = "disposable local Redis only"]
async fn receipt_aux_failure_does_not_hold_healthy_peers_and_stop() {
    let (_root, c, r, store, p) = setup().await;
    let j = crate::journal::Journal::continuous(c.run_id.clone(), p.instrument, r.clone());
    store
        .record_receipt(&p, p.labels[0], &j, Provenance::ObservedPublication, 0)
        .await
        .unwrap();
    assert!(!r.has_holds());
    let peer = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Usdrubf)
        .await
        .unwrap()
        .with_runtime(Some(r.clone()));
    let pp = tests_storage::plan(ShadowInstrument::Usdrubf, p.day_start_ms);
    let s = Slot::historical_fixture(
        &pp,
        pp.labels[0],
        crate::m10::tests::raw(&pp, pp.labels[0], &[1]),
    );
    peer.publish(&s.m1[0]).await.unwrap();
    assert_eq!(peer.checkpoint().await.unwrap().unwrap(), s.m1[0]);
    tokio::time::timeout(std::time::Duration::from_secs(3), r.finish(true, false))
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
#[ignore = "disposable local Redis only"]
async fn receipt_blocked_work_is_bounded_and_cancelled_stop_releases_fence() {
    use std::sync::atomic::Ordering;
    for cancel in [false, true] {
        let (_root, c, r, store, p) = setup().await;
        let j = Arc::new(crate::journal::Journal::continuous(
            c.run_id.clone(),
            p.instrument,
            r.clone(),
        ));
        r.before_receipt_write.active.store(true, Ordering::SeqCst);
        let plan = p.clone();
        let journal = j.clone();
        let job = tokio::spawn(async move {
            store
                .record_receipt(
                    &plan,
                    plan.labels[0],
                    &journal,
                    Provenance::ObservedPublication,
                    10,
                )
                .await
        });
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            r.before_receipt_write.entered.notified(),
        )
        .await
        .unwrap();
        if cancel {
            job.abort();
            assert!(job.await.unwrap_err().is_cancelled());
        } else {
            tokio::time::timeout(std::time::Duration::from_secs(1), job)
                .await
                .unwrap()
                .unwrap()
                .unwrap();
        }
        assert!(!r.has_holds());
        tokio::time::timeout(std::time::Duration::from_secs(1), r.validate_live())
            .await
            .unwrap()
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), r.finish(true, false))
            .await
            .unwrap()
            .unwrap();
    }
}

#[tokio::test]
#[ignore = "disposable local Redis only"]
async fn receipt_interior_payload_corruption_cannot_hide_behind_cached_frontier() {
    let (_root, c, r, store, p) = setup().await;
    store
        .publication_receipt(&p, p.labels[2], &r, Provenance::ObservedPublication, 10)
        .await
        .unwrap();
    // Coherent different valid M10 payload, same IDs/hash fields, old frontier.
    let mut conn = data::connection(&c).await.unwrap();
    let rows: Vec<(String, Vec<String>)> = redis::cmd("XRANGE")
        .arg(key(&c, "m10"))
        .arg("-")
        .arg("+")
        .query_async(&mut conn)
        .await
        .unwrap();
    let _: usize = redis::cmd("DEL")
        .arg(key(&c, "m10"))
        .query_async(&mut conn)
        .await
        .unwrap();
    let changed = Slot::historical_fixture(
        &p,
        p.labels[0],
        crate::m10::tests::raw(&p, p.labels[0], &[2, 7]),
    );
    for (n, (id, fields)) in rows.into_iter().enumerate() {
        let (h, payload) = if n == 0 {
            (
                changed.fingerprint().unwrap(),
                serde_json::to_string(&changed).unwrap(),
            )
        } else {
            let v: std::collections::BTreeMap<_, _> = fields
                .chunks(2)
                .map(|v| (v[0].clone(), v[1].clone()))
                .collect();
            (v["values_sha256"].clone(), v["payload"].clone())
        };
        let _: String = redis::cmd("XADD")
            .arg(key(&c, "m10"))
            .arg(id)
            .arg("values_sha256")
            .arg(h)
            .arg("payload")
            .arg(payload)
            .query_async(&mut conn)
            .await
            .unwrap();
    }
    assert!(matches!(
        store
            .publication_receipt(&p, p.labels[0], &r, Provenance::RecoveredContextOnly, 10)
            .await,
        Err(Failure::Canonical(Error::CanonicalIntegrity))
    ));
}

#[tokio::test]
#[ignore = "disposable local Redis only"]
async fn receipt_partial_lua_failure_never_qualifies_or_holds_canonical() {
    let (_root, c, r, _store, p) = setup().await;
    let before = canonical(&c).await;
    let mut admin = data::connection(&c).await.unwrap();
    let user = format!("receipt-deny-hset-{}", digest(c.run_id.as_bytes()));
    let _: String = redis::cmd("ACL")
        .arg("SETUSER")
        .arg(&user)
        .arg("on")
        .arg(">fixture-only-password")
        .arg(format!("~{}:*", c.prefix()))
        .arg("+@all")
        .arg("-hset")
        .query_async(&mut admin)
        .await
        .unwrap();
    let address = c.redis_url.strip_prefix("redis://").unwrap();
    assert!(!address.contains('@'));
    let url = format!("redis://{user}:fixture-only-password@{address}");
    let source = Publisher::connect(&url, &c.prefix(), p.instrument)
        .await
        .unwrap()
        .with_runtime(Some(r.clone()));
    let store = Store::new(source, &c.prefix(), p.instrument);
    assert!(matches!(
        store
            .publication_receipt(&p, p.labels[0], &r, Provenance::ObservedPublication, 10)
            .await,
        Err(Failure::Unavailable)
    ));
    let rows: usize = redis::cmd("XLEN")
        .arg(key(&c, "m10-receipts"))
        .query_async(&mut admin)
        .await
        .unwrap();
    assert_eq!(
        rows, 1,
        "Lua writes before ACL error remain auxiliary orphan, not proof"
    );
    assert!(matches!(
        store
            .publication_receipt(&p, p.labels[0], &r, Provenance::RecoveredContextOnly, 10)
            .await,
        Err(Failure::Conflict)
    ));
    assert_eq!(before, canonical(&c).await);
    assert!(!r.has_holds());
    r.finish(true, false).await.unwrap();
    let _: usize = redis::cmd("ACL")
        .arg("DELUSER")
        .arg(user)
        .query_async(&mut admin)
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "disposable local Redis only; measurements are local, not deployment limits"]
async fn receipt_measure_bytes_latency_aof_three_instruments() {
    let root = Directory::new();
    let mut c = config(&root, std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap());
    c.m10_receipts = true;
    policy(&c, json!([]));
    prepare_redis(&c).await;
    initialize(&c).await.unwrap();
    let day = crate::m10::calendar::day_start(now()).unwrap() - 86400000;
    let mut plans = Vec::new();
    for i in &c.instruments {
        let p = tests_storage::plan_length(*i, day, 25200000, 102);
        let src = Publisher::connect(&c.redis_url, &c.prefix(), *i)
            .await
            .unwrap();
        let store = Store::new(src, &c.prefix(), *i);
        store
            .append_session(&Session::Plan(p.clone()))
            .await
            .unwrap();
        for label in &p.labels {
            let s =
                Slot::historical_fixture(&p, *label, crate::m10::tests::raw(&p, *label, &[1, 8]));
            store.append_slot(&s, &p).await.unwrap();
        }
        plans.push(p);
    }
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    let before = canonical(&c).await;
    let mut conn = data::connection(&c).await.unwrap();
    let before_info: String = redis::cmd("INFO").query_async(&mut conn).await.unwrap();
    let metric = |raw: &str, name: &str| {
        raw.lines()
            .find_map(|s| s.strip_prefix(&format!("{name}:")))
            .unwrap()
            .trim()
            .parse::<u64>()
            .unwrap()
    };
    let mut micros = Vec::new();
    let mut bytes = 0usize;
    for p in plans {
        let src = Publisher::connect(&c.redis_url, &c.prefix(), p.instrument)
            .await
            .unwrap()
            .with_runtime(Some(r.clone()));
        let store = Store::new(src, &c.prefix(), p.instrument);
        for label in &p.labels {
            let tick = std::time::Instant::now();
            let ack = store
                .publication_receipt(&p, *label, &r, Provenance::RecoveredContextOnly, 10000)
                .await
                .unwrap();
            micros.push(tick.elapsed().as_micros());
            bytes += serde_json::to_vec(&ack.receipt).unwrap().len();
        }
    }
    micros.sort();
    let after_info: String = redis::cmd("INFO").query_async(&mut conn).await.unwrap();
    assert_eq!(before, canonical(&c).await);
    println!(
        "RECEIPT_MEASUREMENT {}",
        json!({"scope":"LOCAL_SYNTHETIC_SOURCE_ONLY_NOT_DEPLOYMENT_LIMITS","receipts":micros.len(),
        "serialized_receipt_bytes":bytes,"total_aof_growth_bytes":metric(&after_info,"aof_current_size")-metric(&before_info,"aof_current_size"),
        "redis_memory_delta_bytes":metric(&after_info,"used_memory") as i64-metric(&before_info,"used_memory") as i64,
        "redis_new_connections":metric(&after_info,"total_connections_received")-metric(&before_info,"total_connections_received"),
        "latency_us_min":micros[0],"latency_us_p50":micros[micros.len()/2],"latency_us_p95":micros[micros.len()*95/100],"latency_us_max":micros.last(),
        "canonical_unchanged":true,"AOF_rewrite":false,"provider_calls":false})
    );
    r.finish(true, false).await.unwrap();
}
