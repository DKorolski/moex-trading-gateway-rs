//! Actual actor/preparation + loopback HTTP/WS + disposable Redis regressions.
use super::*;
use crate::m10::{
    calendar::Calendar,
    store::{Session, Store},
    Coverage, PendingInventory, Plan, Proof,
};

pub(super) async fn wait_event(j: &Journal, event: &str) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !j.fixture_lines().iter().any(|r| r["event"] == event) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("missing actor event");
}

async fn setup(name: &str, mode: usize) -> (Fixture, Arc<Config>, Store, Plan) {
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").expect("disposable Redis only");
    let fixture = Fixture::start().await;
    fixture.state.http_mode.store(mode, Ordering::SeqCst);
    let mut cfg = config(url.clone(), &format!("{name}-{}", std::process::id()));
    cfg.m10 = true;
    let c = Arc::new(cfg);
    let i = ShadowInstrument::Imoexf;
    let grant = fixture.upstream.grant().await.unwrap();
    let raw = fixture.upstream.schedule(i, &grant.token).await.unwrap();
    let cal = Calendar::admit(raw, i, Utc::now().timestamp_millis()).unwrap();
    let p = cal.plan(*cal.days.keys().next().unwrap()).unwrap().unwrap();
    let db = Store::new(
        Publisher::connect(&url, &c.prefix(), i).await.unwrap(),
        &c.prefix(),
        i,
    );
    db.append_session(&Session::Plan(p.clone())).await.unwrap();
    (fixture, c, db, p)
}

async fn known(db: &Store, p: &Plan, minute: i64, generation: u64) -> Record {
    let mut bar = crate::publication::tests::record().to_bar().unwrap();
    bar.open_ts = DateTime::<Utc>::from_timestamp_millis(p.labels[0] + minute * 60000).unwrap();
    bar.close_ts = bar.open_ts + chrono::Duration::minutes(1);
    let now = Utc::now().timestamp_millis();
    let row =
        Record::from_bar(&bar, p.instrument, Origin::WsObserved, now, now, generation).unwrap();
    db.source.publish(&row).await.unwrap();
    row
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn stale_or_mixed_ws_proof_uses_real_rest_preparation() {
    for mixed in [false, true] {
        let (fixture, _c, db, p) = setup(
            if mixed {
                "mixed-coverage"
            } else {
                "stale-coverage"
            },
            4,
        )
        .await;
        let first = known(&db, &p, 1, 1).await;
        let second = known(&db, &p, 8, if mixed { 2 } else { 1 }).await;
        let observed = if mixed {
            Utc::now().timestamp_millis()
        } else {
            first.finalized_at_ms - 1
        };
        let proof = Coverage {
            auth_generation: 0,
            generation: 1,
            from_ms: p.labels[0],
            through_ms: p.labels[0] + 600000,
            observed_at_ms: observed,
        };
        assert!(proof.covers(p.labels[0]));
        let (_tx, rx) = watch::channel(Some(proof));
        let j = Journal::new("coverage-not-finam".into(), p.instrument);
        let mut pending = PendingInventory::default();
        let (candidate, inventory, _) = crate::m10::prepare_candidate(
            &fixture.upstream,
            &db,
            &p,
            p.labels[0],
            &rx,
            &j,
            &mut pending,
        )
        .await
        .unwrap();
        assert!(matches!(candidate.proof, Proof::Rest(_)));
        assert_eq!(inventory.rows, vec![first.clone(), second.clone()]);
        db.commit_slot(&candidate, &p, inventory).await.unwrap();
        assert_eq!(db.source.checkpoint().await.unwrap(), Some(second));
        assert_eq!(db.slot_tail().await.unwrap().unwrap(), candidate);
        assert_eq!(fixture.state.history_calls.load(Ordering::SeqCst), 1);
    }
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn persistent_missing_known_exhausts_original_600_second_budget() {
    let (fixture, c, db, p) = setup("persistent-candidate", 6).await;
    let row = known(&db, &p, 1, 1).await;
    let j = Arc::new(Journal::new("budget-not-finam".into(), p.instrument));
    let (_coverage, rx) = watch::channel(None);
    let (_stop, stop) = watch::channel(false);
    let task = tokio::spawn(crate::m10::run(
        c,
        fixture.upstream.clone(),
        p.instrument,
        j.clone(),
        rx,
        stop,
    ));
    wait_event(&j, "M10_RECOVERING").await;
    assert!(!task.is_finished());
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(600)).await;
    assert_eq!(task.await.unwrap().err(), Some(Error::RecoveryExhausted));
    // Real loopback I/O must not run under Tokio's auto-advanced paused clock.
    tokio::time::resume();
    assert_eq!(db.source.checkpoint().await.unwrap(), Some(row));
    assert!(db.slot_tail().await.unwrap().is_none());
    assert!(!j
        .fixture_lines()
        .iter()
        .any(|r| r["event"] == "EOD_ACCOUNTED"));
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn stop_interrupts_both_candidate_rest_and_retry_sleep() {
    for blocked in [false, true] {
        let (fixture, c, db, p) = setup(
            if blocked {
                "candidate-stop-http"
            } else {
                "candidate-stop-retry"
            },
            if blocked { 7 } else { 6 },
        )
        .await;
        known(&db, &p, 1, 1).await;
        let j = Arc::new(Journal::new("stop-not-finam".into(), p.instrument));
        let (_coverage, rx) = watch::channel(None);
        let (stop, stop_rx) = watch::channel(false);
        let task = tokio::spawn(crate::m10::run(
            c,
            fixture.upstream.clone(),
            p.instrument,
            j.clone(),
            rx,
            stop_rx,
        ));
        if blocked {
            tokio::time::timeout(
                Duration::from_secs(3),
                fixture.state.history_entered.notified(),
            )
            .await
            .unwrap();
        } else {
            wait_event(&j, "M10_RECOVERING").await;
        }
        stop.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(db.slot_tail().await.unwrap().is_none());
        fixture.state.history_release.notify_one();
    }
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn corrupt_retained_m1_is_not_candidate_retry_or_rest_fallback() {
    let (fixture, c, db, p) = setup("corrupt-candidate", 4).await;
    let row = known(&db, &p, 1, 1).await;
    let mut broken = row.clone();
    broken.open_ms += 60000;
    broken.close_ms += 60000;
    let mut conn = redis::Client::open(c.redis_url.as_str())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let _: String = redis::cmd("XADD")
        .arg(format!("{}:imoexf:m1", c.prefix()))
        .arg(broken.id())
        .arg("payload")
        .arg(serde_json::to_string(&broken).unwrap())
        .arg("values_sha256")
        .arg("0".repeat(64))
        .query_async(&mut conn)
        .await
        .unwrap();
    let (_coverage, rx) = watch::channel(None);
    let j = Journal::new("corrupt-not-finam".into(), p.instrument);
    let mut pending = PendingInventory::default();
    assert!(matches!(
        crate::m10::prepare_candidate(
            &fixture.upstream,
            &db,
            &p,
            p.labels[0],
            &rx,
            &j,
            &mut pending
        )
        .await,
        Err(Error::CanonicalIntegrity)
    ));
    assert_eq!(fixture.state.history_calls.load(Ordering::SeqCst), 0);
    assert!(db.slot_tail().await.unwrap().is_none());
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn allowed_session_close_rebinds_but_unknown_error_and_binary_hold() {
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap();
    for mode in 1..=3 {
        let fixture = Fixture::start().await;
        fixture.state.ws_mode.store(mode, Ordering::SeqCst);
        let c = Arc::new(config(
            url.clone(),
            &format!("protocol-actor-{mode}-{}", std::process::id()),
        ));
        let j = Arc::new(Journal::new(
            "protocol-not-finam".into(),
            ShadowInstrument::Imoexf,
        ));
        let (stop, rx) = watch::channel(false);
        let (coverage, coverage_rx) = watch::channel(None);
        let task = tokio::spawn(worker_feed(
            c,
            fixture.upstream.clone(),
            ShadowInstrument::Imoexf,
            j.clone(),
            stop.clone(),
            rx,
            coverage,
        ));
        if mode == 1 {
            wait_ready(&j, 2, 0).await;
            assert!(!j
                .fixture_lines()
                .iter()
                .any(|r| r["event"] == "READY" && r["connection_generation"] == 1));
            assert!(j
                .fixture_lines()
                .iter()
                .any(|r| r["event"] == "PROTOCOL_CONTROL"
                    && r["details"]["protocol"]["retryable"] == true));
            stop.send(true).unwrap();
            task.await.unwrap().unwrap();
            // Generation 1 may be cancelled before its HTTP request is sent.
            assert!(fixture.state.history_calls.load(Ordering::SeqCst) >= 1);
            assert!(j
                .fixture_lines()
                .iter()
                .any(|r| r["event"] == "RESYNC_COMPLETED" && r["connection_generation"] == 2));
        } else {
            assert_eq!(
                tokio::time::timeout(Duration::from_secs(3), task)
                    .await
                    .unwrap()
                    .unwrap()
                    .err(),
                Some(Error::Protocol)
            );
            assert_eq!(fixture.state.connections.load(Ordering::SeqCst), 1);
            assert!(!j.fixture_lines().iter().any(|r| r["event"] == "READY"));
            assert!(
                j.fixture_lines()
                    .iter()
                    .any(|r| r["event"] == "PROTOCOL_REJECTED"
                        && r["details"]["auth_generation"] == 1)
            );
        }
        assert!(
            coverage_rx.borrow().is_none(),
            "coverage survived failed/stopped iteration"
        );
        let raw = serde_json::to_string(&j.fixture_lines()).unwrap();
        for private in [
            "private-provider-echo",
            "private-binary",
            "dummy-access",
            "dummy-fixture",
            "fixture-binding",
        ] {
            assert!(!raw.contains(private), "diagnostic leaked input");
        }
        wait_closed(&fixture.state).await;
    }
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn protocol_hold_does_not_stop_healthy_peer_worker() {
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap();
    let fixture = Fixture::start().await;
    fixture.state.ws_mode.store(4, Ordering::SeqCst);
    let c = Arc::new(config(
        url.clone(),
        &format!("peer-isolation-{}", std::process::id()),
    ));
    let (stop, rx) = watch::channel(false);
    let mut tasks = Vec::new();
    for i in [ShadowInstrument::Imoexf, ShadowInstrument::Usdrubf] {
        let j = Arc::new(Journal::new("healthy-peer-not-finam".into(), i));
        tasks.push(tokio::spawn(worker(
            c.clone(),
            fixture.upstream.clone(),
            i,
            j,
            stop.clone(),
            rx.clone(),
        )));
    }
    let healthy = Publisher::connect(&url, &c.prefix(), ShadowInstrument::Usdrubf)
        .await
        .unwrap();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(3), tasks.remove(0))
            .await
            .unwrap()
            .unwrap()
            .err(),
        Some(Error::Protocol)
    );
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if healthy
                .checkpoint()
                .await
                .unwrap()
                .is_some_and(|r| r.source == Origin::WsObserved)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(!*rx.borrow());
    assert!(!tasks[0].is_finished());
    stop.send(true).unwrap();
    tasks.pop().unwrap().await.unwrap().unwrap();
    wait_closed(&fixture.state).await;
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn temporarily_incomplete_rest_converges_without_rewriting_known() {
    let (fixture, c, db, p) = setup("temporarily-incomplete", 6).await;
    let original = known(&db, &p, 1, 1).await;
    let j = Arc::new(Journal::new(
        "incomplete-rest-not-finam".into(),
        p.instrument,
    ));
    let (_coverage, rx) = watch::channel(None);
    let (stop, stop_rx) = watch::channel(false);
    let task = tokio::spawn(crate::m10::run(
        c,
        fixture.upstream.clone(),
        p.instrument,
        j.clone(),
        rx,
        stop_rx,
    ));
    wait_event(&j, "M10_RECOVERING").await;
    assert!(j
        .fixture_lines()
        .iter()
        .any(|r| r["event"] == "CANDIDATE_DIVERGED"
            && r["details"]["candidate_stage"] == "REST_MISSING_KNOWN"));
    assert!(db.slot_tail().await.unwrap().is_none());
    fixture.state.http_mode.store(9, Ordering::SeqCst);
    wait_event(&j, "M10_PUBLISHED").await;
    stop.send(true).unwrap();
    task.await.unwrap().unwrap();
    assert_eq!(db.source.checkpoint().await.unwrap(), Some(original));
    let retained = db.slot_tail().await.unwrap().unwrap();
    assert_eq!(retained.open_ms, p.labels[0]);
    assert!(matches!(retained.proof, Proof::Rest(_)));
    assert_eq!(retained.m1.len(), 1);
}

/// Deliberately privileged mutation of disposable fixture Redis only.
/// Production writer ACL still excludes XDEL/DEL; no production mutation path.
async fn regress_inventory(c: &Config, db: &Store, p: &Plan, remove: bool) {
    let key = format!("{}:imoexf:m1", c.prefix());
    let mut rows = db
        .source
        .inventory(p.labels[0], p.labels[0] + 600000)
        .await
        .unwrap()
        .rows;
    let mut redis = redis::Client::open(c.redis_url.as_str())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    if remove {
        let deleted: usize = redis::cmd("XDEL")
            .arg(&key)
            .arg(rows[0].id())
            .query_async(&mut redis)
            .await
            .unwrap();
        assert_eq!(deleted, 1);
    } else {
        // Same ID and values hash, different valid exact payload/provenance.
        // Restore the remaining rows exactly, so every individual read is valid.
        let original_hash = rows[0].values_hash().unwrap();
        rows[0].connection_generation += 1;
        rows[0].validate(p.instrument).unwrap();
        assert_eq!(rows[0].values_hash().unwrap(), original_hash);
        let _: usize = redis::cmd("DEL")
            .arg(&key)
            .query_async(&mut redis)
            .await
            .unwrap();
        for row in rows {
            let _: String = redis::cmd("XADD")
                .arg(&key)
                .arg(row.id())
                .arg("values_sha256")
                .arg(row.values_hash().unwrap())
                .arg("payload")
                .arg(serde_json::to_string(&row).unwrap())
                .query_async(&mut redis)
                .await
                .unwrap();
        }
    }
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn inventory_regression_between_reads_is_fatal_not_candidate_retry() {
    for remove in [false, true] {
        let (fixture, c, db, p) = setup(&format!("floor-between-{remove}"), 7).await;
        known(&db, &p, 1, 1).await;
        let (_coverage, rx) = watch::channel(None);
        let j = Journal::new("regression-between-not-finam".into(), p.instrument);
        let mut pending = PendingInventory::default();
        let preparation = crate::m10::prepare_candidate(
            &fixture.upstream,
            &db,
            &p,
            p.labels[0],
            &rx,
            &j,
            &mut pending,
        );
        tokio::pin!(preparation);
        tokio::select! {
            _=fixture.state.history_entered.notified()=>{},
            _=&mut preparation=>panic!("REST barrier not reached"),
            _=tokio::time::sleep(Duration::from_secs(3))=>panic!("REST barrier timeout"),
        }
        regress_inventory(&c, &db, &p, remove).await;
        fixture.state.history_release.notify_one();
        assert!(matches!(preparation.await, Err(Error::CanonicalIntegrity)));
        assert!(db.slot_tail().await.unwrap().is_none());
        assert_eq!(db.next_index(&p).await.unwrap(), 0);
        assert!(!j
            .fixture_lines()
            .iter()
            .any(|r| r["event"] == "CANDIDATE_DIVERGED"));
    }
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn inventory_floor_survives_cas_refusal_and_allows_only_append() {
    for mutation in [None, Some(false), Some(true)] {
        let (fixture, c, db, p) =
            setup(&format!("floor-cas-{}", mutation.map_or(2, usize::from)), 9).await;
        known(&db, &p, 1, 1).await;
        let (_coverage, rx) = watch::channel(None);
        let j = Journal::new("regression-cas-not-finam".into(), p.instrument);
        let mut pending = PendingInventory::default();
        let (candidate, inventory, _) = crate::m10::prepare_candidate(
            &fixture.upstream,
            &db,
            &p,
            p.labels[0],
            &rx,
            &j,
            &mut pending,
        )
        .await
        .unwrap();
        // Real concurrent append after the last Rust inventory read: exact Lua
        // CAS must still reject this candidate without exposing any M10.
        known(&db, &p, 8, 1).await;
        assert_eq!(
            db.commit_slot(&candidate, &p, inventory).await.err(),
            Some(Error::InventoryChanged)
        );
        assert!(db.slot_tail().await.unwrap().is_none());
        if let Some(remove) = mutation {
            regress_inventory(&c, &db, &p, remove).await;
        }
        fixture.state.http_mode.store(4, Ordering::SeqCst);
        let calls = fixture.state.history_calls.load(Ordering::SeqCst);
        let rebuilt = crate::m10::prepare_candidate(
            &fixture.upstream,
            &db,
            &p,
            p.labels[0],
            &rx,
            &j,
            &mut pending,
        )
        .await;
        if mutation.is_some() {
            assert!(matches!(rebuilt, Err(Error::CanonicalIntegrity)));
            assert_eq!(fixture.state.history_calls.load(Ordering::SeqCst), calls);
            assert!(db.slot_tail().await.unwrap().is_none());
            assert_eq!(db.next_index(&p).await.unwrap(), 0);
        } else {
            let (candidate, inventory, _) = rebuilt.unwrap();
            assert_eq!(candidate.m1.len(), 2);
            assert_eq!(
                db.commit_slot(&candidate, &p, inventory).await.unwrap(),
                crate::publication::Published::Appended
            );
            assert_eq!(db.next_index(&p).await.unwrap(), 1);
        }
    }
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn actor_keeps_inventory_floor_across_candidate_retry() {
    for remove in [false, true] {
        let (fixture, c, db, p) = setup(&format!("floor-actor-{remove}"), 6).await;
        known(&db, &p, 1, 1).await;
        let j = Arc::new(Journal::new(
            "regression-actor-not-finam".into(),
            p.instrument,
        ));
        let (_coverage, rx) = watch::channel(None);
        let (_stop, stop_rx) = watch::channel(false);
        let task = tokio::spawn(crate::m10::run(
            c.clone(),
            fixture.upstream.clone(),
            p.instrument,
            j.clone(),
            rx,
            stop_rx,
        ));
        wait_event(&j, "M10_RECOVERING").await;
        regress_inventory(&c, &db, &p, remove).await;
        if !remove {
            fixture.state.http_mode.store(9, Ordering::SeqCst);
        }
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(7), task)
                .await
                .unwrap()
                .unwrap()
                .err(),
            Some(Error::CanonicalIntegrity)
        );
        assert!(db.slot_tail().await.unwrap().is_none());
        assert_eq!(db.next_index(&p).await.unwrap(), 0);
        assert!(!j.fixture_lines().iter().any(|r| matches!(
            r["event"].as_str(),
            Some("M10_PUBLISHED" | "M10_EMPTY_CONFIRMED" | "EOD_ACCOUNTED")
        )));
    }
}
