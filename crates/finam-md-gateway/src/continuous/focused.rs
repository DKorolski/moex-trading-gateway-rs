//! R1 counterexamples through actual Rust publication/store/Redis/STOP paths.
use super::{
    tests::*,
    tests_storage::{fixture, plan, seed},
    *,
};
use crate::{
    m10::{
        store::{Session, Store},
        Slot,
    },
    publication::{Publisher, Record},
};
use serde_json::json;
use std::sync::atomic::Ordering;

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn night_startup_reject_preserves_prior_terminal_and_never_looks_orderly() {
    let (_root, c) = fixture().await;
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    r.finish(true, false).await.unwrap();
    drop(r);
    let (old, body) = {
        let d = disk::Disk::lock(&c, false).unwrap();
        (
            d.raw_hash("attempt.json").unwrap(),
            d.read::<serde_json::Value>("attempt.json").unwrap(),
        )
    };
    let mut conn = data::connection(&c).await.unwrap();
    let _: usize = redis::cmd("DEL")
        .arg(format!("{}:dataset", c.prefix()))
        .query_async(&mut conn)
        .await
        .unwrap();
    assert!(matches!(
        Runtime::open(&c, instance_token(&c).unwrap()).await,
        Err(Error::LifecycleHold)
    ));
    let d = disk::Disk::lock(&c, false).unwrap();
    let prior: serde_json::Value = d.read("prior-terminal-attempt.json").unwrap();
    assert_eq!(prior["original_raw_sha256"], old);
    assert_eq!(prior["attempt"], body);
    let attempt: Attempt = d.read("attempt.json").unwrap();
    assert_eq!(attempt.phase, "opening");
    assert!(!attempt.orderly);
    drop(d);
    assert!(matches!(
        Runtime::open(&c, instance_token(&c).unwrap()).await,
        Err(Error::LifecycleHold)
    ));
}

pub(crate) fn row(i: ShadowInstrument, at: i64) -> Record {
    let mut r = crate::publication::tests::record();
    r.instrument = i;
    r.open_ms = at.div_euclid(60000) * 60000;
    r.close_ms = r.open_ms + 60000;
    r.open = "2000".into();
    r.high = "2020".into();
    r.low = "1990".into();
    r.close = "2010".into();
    r.received_at_ms = now();
    r.finalized_at_ms = now();
    r.candidate_at_ms = now();
    r
}
async fn counts(c: &Config) -> BTreeMap<String, usize> {
    let mut conn = data::connection(c).await.unwrap();
    let mut out = BTreeMap::new();
    for i in &c.instruments {
        for kind in ["m1", "m10", "sessions"] {
            let key = format!("{}:{}:{kind}", c.prefix(), i.symbol().to_ascii_lowercase());
            let len: usize = redis::cmd("XLEN")
                .arg(&key)
                .query_async(&mut conn)
                .await
                .unwrap();
            out.insert(key, len);
        }
    }
    out
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn r1_live_identity_and_known_witness_loss_block_all_mutations_and_stop_checkpoint() {
    for kind in [
        "dataset",
        "foreign",
        "started",
        "retention",
        "write-epoch",
        "m1",
        "m10",
        "sessions",
        "m10-frontier",
    ] {
        let (_root, c) = fixture().await;
        let day = crate::m10::calendar::day_start(now()).unwrap() - 86400000;
        seed(&c, &[(day, true)]).await;
        let r = Runtime::open(&c, instance_token(&c).unwrap())
            .await
            .unwrap();
        let source = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
            .await
            .unwrap()
            .with_runtime(Some(r.clone()));
        let store = Store::new(source.clone(), &c.prefix(), ShadowInstrument::Imoexf);
        let mut conn = data::connection(&c).await.unwrap();
        let key = if ["dataset", "foreign", "started", "retention", "write-epoch"].contains(&kind) {
            format!(
                "{}:{}",
                c.prefix(),
                if kind == "foreign" { "dataset" } else { kind }
            )
        } else {
            format!("{}:imoexf:{kind}", c.prefix())
        };
        if kind == "foreign" || kind == "retention" {
            let _: String = redis::cmd("SET")
                .arg(&key)
                .arg("foreign-fixture")
                .query_async(&mut conn)
                .await
                .unwrap();
        } else {
            let _: usize = redis::cmd("DEL")
                .arg(&key)
                .query_async(&mut conn)
                .await
                .unwrap();
        }
        let before = counts(&c).await;
        let failure = source
            .publish(&row(ShadowInstrument::Imoexf, day + 40000000))
            .await
            .unwrap_err();
        assert_eq!(failure, Error::LifecycleHold, "{kind}");
        assert_eq!(source.checkpoint().await.err(), Some(Error::LifecycleHold));
        assert_eq!(
            store
                .append_session(&Session::Plan(plan(ShadowInstrument::Imoexf, day)))
                .await
                .err(),
            Some(Error::LifecycleHold)
        );
        let p = plan(ShadowInstrument::Imoexf, day);
        let s = Slot::historical_fixture(
            &p,
            p.labels[0],
            crate::m10::tests::raw(&p, p.labels[0], &[1]),
        );
        assert_eq!(
            store.append_slot(&s, &p).await.err(),
            Some(Error::LifecycleHold)
        );
        assert_eq!(before, counts(&c).await, "no rebootstrap on {kind}");
        r.latch(ShadowInstrument::Imoexf, 60, failure).unwrap();
        assert!(r.held(ShadowInstrument::Riz6, 600));
        assert!(
            r.finish(true, true).await.is_err(),
            "no regressed stop checkpoint"
        );
        drop(store);
        drop(source);
        drop(r);
        assert_eq!(inspect(&c).unwrap()["last_attempt"]["orderly"], false);
        assert!(Runtime::open(&c, instance_token(&c).unwrap())
            .await
            .is_err());
    }
    println!("R1_IDENTITY_PASS marker_started_retention_epoch=true known_m1_m10_sessions_frontier=true no_new_plan_or_bootstrap=true stop_not_regressed=true");
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn r1_identity_change_after_precheck_is_rejected_by_actual_atomic_append() {
    let (_root, c) = fixture().await;
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    let p = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
        .await
        .unwrap()
        .with_runtime(Some(r.clone()));
    r.before_write.active.store(true, Ordering::SeqCst);
    let task = tokio::spawn(async move {
        p.publish(&row(ShadowInstrument::Imoexf, now() - 120000))
            .await
    });
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        r.before_write.entered.notified(),
    )
    .await
    .unwrap();
    let mut conn = data::connection(&c).await.unwrap();
    let _: usize = redis::cmd("DEL")
        .arg(format!("{}:dataset", c.prefix()))
        .query_async(&mut conn)
        .await
        .unwrap();
    r.before_write.release.notify_one();
    assert_eq!(task.await.unwrap().err(), Some(Error::LifecycleHold));
    assert_eq!(counts(&c).await.values().sum::<usize>(), 0);
    assert!(r.finish(true, false).await.is_err());
    println!("R1_ATOMIC_IDENTITY_PASS deletion_after_rust_precheck=true original_append_not_executed=true");
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn r1_transient_hold_fsync_failure_stays_unclean_after_successful_join_and_stop() {
    let (_root, c) = fixture().await;
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    r.disk.fail_hold_rename_once.store(true, Ordering::SeqCst);
    assert_eq!(
        r.latch(ShadowInstrument::Riz6, 60, Error::Protocol),
        Err(Error::InputFile)
    );
    assert!(!r.disk.exists("holds.json").unwrap());
    // Disk writes recover, and all workers have physically joined, but the
    // application's terminal failure was not durably represented.
    r.snapshot().unwrap();
    assert!(r.finish(true, true).await.is_err());
    drop(r);
    assert_eq!(inspect(&c).unwrap()["last_attempt"]["orderly"], false);
    assert!(Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .is_err());
    approve(&c, vec![]);
    acknowledge(&c).await.unwrap();
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    r.finish(true, false).await.unwrap();
    println!("R1_UNSAVED_HOLD_PASS actual_pre_rename_io_fault=true disk_recovers=true stop_cannot_clean=true explicit_ack_required=true");
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn r1_real_join_error_during_stop_drain_never_becomes_orderly() {
    let (_root, c) = fixture().await;
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    let (stop, mut rx) = watch::channel(false);
    let mut jobs = tokio::task::JoinSet::new();
    jobs.spawn(async move {
        crate::service::wait_stop(&mut rx).await;
        panic!("synthetic joined STOP failure");
        #[allow(unreachable_code)]
        (false, Ok(()))
    });
    stop.send(true).unwrap();
    let mut failed = false;
    let mut unclean = false;
    crate::service::account_drain(
        jobs.join_next().await.unwrap(),
        &mut failed,
        &mut unclean,
        Some(&r),
    );
    assert!(failed && unclean);
    assert!(r.finish(true, failed).await.is_err());
    drop(r);
    assert!(Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .is_err());
    approve(&c, vec![]);
    acknowledge(&c).await.unwrap();
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    r.finish(true, false).await.unwrap();
    println!("R1_JOIN_PASS actual_tokio_join_error=true drain_uses_production_classifier=true no_clean_restart=true");
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn r1_retention_m1_only_context_without_eod_remains_hot_even_with_later_valid_plan() {
    for case in ["no_plan", "later_plan", "outside_closed_plan"] {
        let (_root, c) = fixture().await;
        let day = crate::m10::calendar::day_start(now()).unwrap();
        for i in &c.instruments {
            let source = Publisher::connect(&c.redis_url, &c.prefix(), *i)
                .await
                .unwrap();
            source
                .publish(&row(
                    *i,
                    day - 40 * 86400000
                        + if case == "outside_closed_plan" {
                            30000000
                        } else {
                            36000000
                        },
                ))
                .await
                .unwrap();
        }
        if case != "no_plan" {
            if case == "outside_closed_plan" {
                seed(&c, &[(day - 40 * 86400000, true)]).await;
            }
            seed(&c, &[(day - 86400000, true)]).await;
        } else {
            for i in &c.instruments {
                Publisher::connect(&c.redis_url, &c.prefix(), *i)
                    .await
                    .unwrap()
                    .publish(&row(*i, day - 86400000 + 36000000))
                    .await
                    .unwrap();
            }
        }
        let r = Runtime::open(&c, instance_token(&c).unwrap())
            .await
            .unwrap();
        r.finish(true, false).await.unwrap();
        drop(r);
        let before = data::audit(&c).await.unwrap();
        maintain(&c).await.unwrap();
        let after = data::audit(&c).await.unwrap();
        for lane in ["imoexf", "usdrubf", "riz6"] {
            assert_eq!(before.counts[lane][0], after.counts[lane][0], "{case}");
            assert_eq!(before.points[lane].m1, after.points[lane].m1);
        }
        let mut conn = data::connection(&c).await.unwrap();
        let floors = data::floors(&c, &mut conn).await.unwrap();
        for i in &c.instruments {
            let lane = i.symbol().to_ascii_lowercase();
            assert!(floors[&lane].m1 <= day - 40 * 86400000);
        }
        let r = Runtime::open(&c, instance_token(&c).unwrap())
            .await
            .unwrap();
        r.finish(true, false).await.unwrap();
        println!("R1_RETENTION_PASS orphan_m1_preserved=true later_eod_not_authority_for_earlier_day=true no_age_only_trim=true");
    }
}

/// Own separate loopback Redis for reconnect/AOF tests; never the harness's or host's Redis.
pub(crate) struct RedisFixture {
    child: std::process::Child,
    directory: Directory,
    port: u16,
}
impl RedisFixture {
    pub(crate) fn new() -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let directory = Directory::new();
        let child = Self::spawn(port, &directory);
        Self {
            child,
            directory,
            port,
        }
    }
    fn spawn(port: u16, d: &Directory) -> std::process::Child {
        std::process::Command::new("redis-server")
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
            .arg(&d.0)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap()
    }
    pub(crate) fn url(&self) -> String {
        format!("redis://127.0.0.1:{}/15", self.port)
    }
    pub(crate) fn restart(&mut self, empty: bool) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
        if empty {
            self.directory = Directory::new();
        }
        self.child = Self::spawn(self.port, &self.directory);
    }
}
impl Drop for RedisFixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn r1_cancelled_delayed_mutation_is_invalidated_before_orderly_stop() {
    let (_root, c) = fixture().await;
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    let p = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
        .await
        .unwrap()
        .with_runtime(Some(r.clone()));
    r.before_write.active.store(true, Ordering::SeqCst);
    let task = tokio::spawn(async move {
        p.publish(&row(ShadowInstrument::Imoexf, now() - 120000))
            .await
    });
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        r.before_write.entered.notified(),
    )
    .await
    .unwrap();
    let (code, keys, args) = r.before_write.wire.lock().unwrap().clone().unwrap();
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    r.finish(true, false).await.unwrap();
    // Replay the exact encoded guarded command after its original future has
    // gone. This models delayed wire arrival, not a Python transcription.
    let mut conn = data::connection(&c).await.unwrap();
    let script = redis::Script::new(&code);
    let mut q = script.prepare_invoke();
    for key in keys {
        q.key(key);
    }
    for arg in args {
        q.arg(arg);
    }
    let reply: Vec<String> = q.invoke_async(&mut conn).await.unwrap();
    assert_eq!(reply, ["LIFECYCLE_HOLD"]);
    assert_eq!(counts(&c).await.values().sum::<usize>(), 0);
    drop(r);
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    r.finish(true, false).await.unwrap();
    println!("R1_LATE_WIRE_PASS actual_encoded_command=true stop_barrier_invalidates_epoch=true no_post_stop_canonical_write=true normal_reopen_exact=true");
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn r1_stopped_maintenance_rewrite_export_reject_identity_loss_without_mutation() {
    let (_root, c) = fixture().await;
    let day = crate::m10::calendar::day_start(now()).unwrap();
    seed(&c, &[(day - 40 * 86400000, true), (day - 86400000, true)]).await;
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    r.finish(true, false).await.unwrap();
    drop(r);
    let before = counts(&c).await;
    let mut conn = data::connection(&c).await.unwrap();
    let _: usize = redis::cmd("DEL")
        .arg(format!("{}:write-epoch", c.prefix()))
        .query_async(&mut conn)
        .await
        .unwrap();
    assert_eq!(maintain(&c).await.err(), Some(Error::LifecycleHold));
    assert_eq!(rewrite(&c).await.err(), Some(Error::LifecycleHold));
    let date = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(day + 10800000 - 86400000)
        .unwrap()
        .format("%Y-%m-%d")
        .to_string();
    assert_eq!(
        export_day(&c, &date).await.err(),
        Some(Error::LifecycleHold)
    );
    assert_eq!(before, counts(&c).await);
    println!("R1_STOPPED_IDENTITY_PASS maintenance_rewrite_export=true missing_epoch_rejected=true no_trim_or_new_export=true");
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn r1_committed_guarded_append_without_caller_readback_resolves_exactly_once() {
    let (_root, c) = fixture().await;
    let record = row(ShadowInstrument::Imoexf, now() - 120000);
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    let p = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
        .await
        .unwrap()
        .with_runtime(Some(r.clone()));
    r.after_write.active.store(true, Ordering::SeqCst);
    let proposed = record.clone();
    let task = tokio::spawn(async move { p.publish(&proposed).await });
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        r.after_write.entered.notified(),
    )
    .await
    .unwrap();
    assert_eq!(counts(&c).await.values().sum::<usize>(), 1);
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    r.finish(true, false).await.unwrap();
    drop(r);
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    let p = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
        .await
        .unwrap()
        .with_runtime(Some(r.clone()));
    assert_eq!(
        p.publish(&record).await.unwrap(),
        crate::publication::Published::ExactDuplicate
    );
    assert_eq!(counts(&c).await.values().sum::<usize>(), 1);
    r.finish(true, false).await.unwrap();
    println!("R1_AMBIGUOUS_COMPLETION_PASS actual_guarded_commit=true caller_cancelled_before_readback=true after_witness_resolved=true exact_once_reopen=true");
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn auth1_reconciliation_reports_prior_or_pending_and_rejects_stale_command() {
    for committed in [false, true] {
        let (_root, c) = fixture().await;
        let record = row(ShadowInstrument::Imoexf, now() - 120000);
        let r = Runtime::open(&c, instance_token(&c).unwrap())
            .await
            .unwrap();
        let writer = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
            .await
            .unwrap()
            .with_runtime(Some(r.clone()));
        assert_eq!(
            r.reconcile_pending().await.unwrap(),
            fence::Reconciled::NoPending
        );
        let mut conn = data::connection(&c).await.unwrap();
        r.before_write.active.store(true, Ordering::SeqCst);
        if committed {
            r.after_write.active.store(true, Ordering::SeqCst);
        }
        let proposed = record.clone();
        let task = tokio::spawn(async move { writer.publish(&proposed).await });
        tokio::time::timeout(
            std::time::Duration::from_secs(3),
            r.before_write.entered.notified(),
        )
        .await
        .unwrap();
        let (code, keys, args) = r.before_write.wire.lock().unwrap().clone().unwrap();
        if committed {
            r.before_write.release.notify_one();
            tokio::time::timeout(
                std::time::Duration::from_secs(3),
                r.after_write.entered.notified(),
            )
            .await
            .unwrap();
        }
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert_eq!(
            r.reconcile_pending().await.unwrap(),
            if committed {
                fence::Reconciled::MatchedPending
            } else {
                fence::Reconciled::MatchedPrior
            }
        );
        let script = redis::Script::new(&code);
        let mut q = script.prepare_invoke();
        for key in keys {
            q.key(key);
        }
        for arg in args {
            q.arg(arg);
        }
        let delayed: Vec<String> = q.invoke_async(&mut conn).await.unwrap();
        assert_eq!(delayed, ["LIFECYCLE_HOLD"]);
        assert_eq!(
            counts(&c).await.values().sum::<usize>(),
            usize::from(committed)
        );
        assert_eq!(
            r.reconcile_pending().await.unwrap(),
            fence::Reconciled::NoPending
        );
        r.finish(true, false).await.unwrap();
    }
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn auth1_reconciliation_duplicate_ack_loss_seals_epoch_without_claiming_unapplied() {
    let (_root, c) = fixture().await;
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    let record = row(ShadowInstrument::Imoexf, now() - 120000);
    let writer = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
        .await
        .unwrap()
        .with_runtime(Some(r.clone()));
    assert_eq!(
        writer.publish(&record).await.unwrap(),
        crate::publication::Published::Appended
    );
    r.before_write.active.store(true, Ordering::SeqCst);
    r.after_write.active.store(true, Ordering::SeqCst);
    let task = tokio::spawn(async move { writer.publish(&record).await });
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        r.before_write.entered.notified(),
    )
    .await
    .unwrap();
    let (code, keys, args) = r.before_write.wire.lock().unwrap().clone().unwrap();
    let mut conn = data::connection(&c).await.unwrap();
    let epoch_key = format!("{}:write-epoch", c.prefix());
    let sent_under = data::get(&mut conn, &epoch_key).await.unwrap();
    let points = hash(&data::capture_points(&c).await.unwrap()).unwrap();
    r.before_write.release.notify_one();
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        r.after_write.entered.notified(),
    )
    .await
    .unwrap();
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    let committed_epoch = data::get(&mut conn, &epoch_key).await.unwrap();
    assert_ne!(committed_epoch, sent_under);
    assert_eq!(
        hash(&data::capture_points(&c).await.unwrap()).unwrap(),
        points
    );
    assert_eq!(
        r.reconcile_pending().await.unwrap(),
        fence::Reconciled::MatchedPrior
    );
    let sealed_epoch = data::get(&mut conn, &epoch_key).await.unwrap();
    assert_ne!(sealed_epoch, committed_epoch);
    let script = redis::Script::new(&code);
    let mut q = script.prepare_invoke();
    for key in keys {
        q.key(key);
    }
    for arg in args {
        q.arg(arg);
    }
    let delayed: Vec<String> = q.invoke_async(&mut conn).await.unwrap();
    assert_eq!(delayed, ["LIFECYCLE_HOLD"]);
    assert_eq!(
        data::get(&mut conn, &epoch_key).await.unwrap(),
        sealed_epoch
    );
    assert_eq!(counts(&c).await.values().sum::<usize>(), 1);
    r.finish(true, false).await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn r1_cancelled_read_barrier_after_redis_set_is_resolved_without_false_integrity_hold() {
    let (_root, c) = fixture().await;
    let day = crate::m10::calendar::day_start(now()).unwrap() - 86400000;
    seed(&c, &[(day, true)]).await;
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    let p = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
        .await
        .unwrap()
        .with_runtime(Some(r.clone()));
    r.after_read_barrier.active.store(true, Ordering::SeqCst);
    let task = tokio::spawn(async move { p.checkpoint().await });
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        r.after_read_barrier.entered.notified(),
    )
    .await
    .unwrap();
    let (code, _, args) = r.after_read_barrier.wire.lock().unwrap().clone().unwrap();
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    r.finish(true, false).await.unwrap();
    let mut conn = data::connection(&c).await.unwrap();
    let stale: Vec<String> = redis::Script::new(&code)
        .arg(&args[0])
        .invoke_async(&mut conn)
        .await
        .unwrap();
    assert_eq!(stale, ["LIFECYCLE_HOLD"]); // stale barrier cannot rewind the final epoch
    drop(r);
    let r = Runtime::open(&c, instance_token(&c).unwrap())
        .await
        .unwrap();
    r.finish(true, false).await.unwrap();
    println!("R1_CANCELLED_BARRIER_PASS actual_epoch_set=true reply_not_observed=true exact_witness_preserved=true normal_stop_reopen=true stale_barrier_cannot_rewind=true");
}

#[tokio::test]
#[ignore = "starts only its own loopback Redis"]
async fn r1_same_runtime_connection_manager_rebind_recovers_exact_aof_but_never_empty_or_foreign() {
    for replacement in ["exact", "empty", "foreign"] {
        let root = Directory::new();
        let mut redis = RedisFixture::new();
        let c = config(&root, redis.url());
        policy(&c, json!([]));
        prepare_redis(&c).await;
        initialize(&c).await.unwrap();
        let r = Runtime::open(&c, instance_token(&c).unwrap())
            .await
            .unwrap();
        let source = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
            .await
            .unwrap()
            .with_runtime(Some(r.clone()));
        source
            .publish(&row(ShadowInstrument::Imoexf, now() - 180000))
            .await
            .unwrap();
        let before = source.checkpoint().await.unwrap().unwrap();
        redis.restart(replacement != "exact");
        prepare_redis(&c).await;
        if replacement == "foreign" {
            let mut conn = data::connection(&c).await.unwrap();
            let _: String = redis::cmd("SET")
                .arg(format!("{}:dataset", c.prefix()))
                .arg("foreign-dataset")
                .query_async(&mut conn)
                .await
                .unwrap();
        }
        if replacement == "exact" {
            let resumed = tokio::time::timeout(std::time::Duration::from_secs(5), async {
                loop {
                    match source.checkpoint().await {
                        Err(Error::RedisUnavailable) => {
                            tokio::time::sleep(std::time::Duration::from_millis(20)).await
                        }
                        other => break other,
                    }
                }
            })
            .await
            .unwrap()
            .unwrap();
            assert_eq!(resumed, Some(before));
            source
                .publish(&row(ShadowInstrument::Imoexf, now() - 120000))
                .await
                .unwrap();
            r.finish(true, false).await.unwrap();
        } else {
            assert_eq!(
                source
                    .publish(&row(ShadowInstrument::Imoexf, now() - 120000))
                    .await
                    .err(),
                Some(Error::LifecycleHold)
            );
            assert_eq!(counts(&c).await.values().sum::<usize>(), 0);
            assert!(r.finish(true, false).await.is_err());
        }
    }
    println!("R1_REBIND_PASS same_runtime=true same_publisher_connection_manager=true exact_aof_resumes=true empty_and_foreign_do_not_bootstrap=true");
}
