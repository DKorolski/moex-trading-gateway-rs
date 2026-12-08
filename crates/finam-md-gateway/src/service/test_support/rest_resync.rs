//! Real resync/worker/supervisor, loopback HTTP/WS and disposable Redis only.
use super::*;
use crate::service::rest_resync::{self as diagnosed, Reason, SnapshotReason, Stage};

async fn setup(name: &str, mode: usize) -> (Fixture, Arc<Config>, Arc<Journal>) {
    let fixture = Fixture::start().await;
    fixture.state.resync_mode.store(mode, Ordering::SeqCst);
    let c = Arc::new(config(
        std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap(),
        &format!("rest-resync-{name}-{}", std::process::id()),
    ));
    let j = Arc::new(Journal::new(c.run_id.clone(), ShadowInstrument::Imoexf));
    (fixture, c, j)
}
async fn prefix(c: &Config, label: i64) -> (Publisher, Record) {
    let i = ShadowInstrument::Imoexf;
    let dto: broker_finam::dto::Bar = serde_json::from_value(bar(label)).unwrap();
    let mut b = broker_finam::map_bar(i.venue_symbol(), &dto, 60).unwrap();
    b.instrument = i.instrument();
    b.is_final = true;
    let now = Utc::now().timestamp_millis();
    let r = Record::from_bar(&b, i, Origin::RestRecovery, now, now, 1).unwrap();
    let p = Publisher::connect(&c.redis_url, &c.prefix(), i)
        .await
        .unwrap();
    p.publish(&r).await.unwrap();
    (p, r)
}
fn diagnostic(j: &Journal) -> Value {
    let e = j
        .fixture_lines()
        .into_iter()
        .find(|v| v["event"] == "REST_RESYNC_REJECTED")
        .expect("missing typed REST rejecting branch");
    assert_eq!(e["timeframe_seconds"], 60);
    let text = e.to_string();
    for private in [
        "dummy-access-",
        "private-provider-body",
        "private-invalid-json",
        "fixture-selected",
        "authorization",
    ] {
        assert!(!text.contains(private));
    }
    assert!(text.len() < 1800, "unbounded diagnostic");
    e["details"]["rest_resync"].clone()
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn rest_resync_transient_http_recovers_exact_prefix_without_live_credit() {
    let (f, c, j) = setup("transient", 100).await;
    let (p, known) = prefix(&c, f.state.cut - 180000).await;
    let (stop, rx) = watch::channel(false);
    let task = tokio::spawn(worker(
        c.clone(),
        f.upstream.clone(),
        ShadowInstrument::Imoexf,
        j.clone(),
        stop.clone(),
        rx,
    ));
    resilience::wait_event(&j, "REST_RESYNC_REJECTED").await;
    resilience::wait_event(&j, "READY").await;
    let d = diagnostic(&j);
    assert_eq!(d["stage"], "FETCH");
    assert_eq!(d["reason"]["FETCH"], "HTTP_STATUS");
    assert_eq!(d["metadata"]["http_status"], 503);
    assert_eq!(d["retryable"], true);
    assert_eq!(d["connection_generation"], 1);
    assert_eq!(d["auth_generation"], 1);
    assert_eq!(d["attempt_in_resync"], 1);
    assert!(d["request_start_ms"].as_i64().unwrap() < d["request_end_ms"].as_i64().unwrap());
    assert!(f.state.imoexf_rest_attempts.load(Ordering::SeqCst) >= 2);
    assert!(j
        .fixture_lines()
        .iter()
        .any(|e| e["event"] == "RESYNC_COMPLETED" && e["connection_generation"] == 2));
    let rows = p.known_range(known.open_ms, known.close_ms).await.unwrap();
    assert_eq!(rows, vec![known]);
    // Historical REST remains historical even after a recovered worker reaches READY.
    assert_eq!(rows[0].source, Origin::RestRecovery);
    stop.send(true).unwrap();
    task.await.unwrap().unwrap();
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn rest_resync_invalid_body_identity_truncation_unknown_http_stay_closed() {
    for (mode, stage, reason, status) in [
        (102, "ADMISSION", "IDENTITY", 200),
        (103, "ADMISSION", "BODY", 200),
        (106, "FETCH", "BODY_READ", 200),
        (104, "FETCH", "HTTP_STATUS", 501),
        (105, "FETCH", "HTTP_STATUS", 401),
    ] {
        let (f, c, j) = setup(&format!("invalid-{mode}"), mode).await;
        let (_stop, rx) = watch::channel(false);
        let result = worker(
            c,
            f.upstream.clone(),
            ShadowInstrument::Imoexf,
            j.clone(),
            _stop.clone(),
            rx,
        )
        .await;
        assert_eq!(
            result.err(),
            Some(if status == 401 {
                Error::AuthBinding
            } else {
                Error::Protocol
            })
        );
        let d = diagnostic(&j);
        assert_eq!(d["stage"], stage);
        assert_eq!(d["metadata"]["http_status"], status);
        assert_eq!(d["retryable"], false);
        assert_eq!(
            d["reason"][if stage == "FETCH" {
                "FETCH"
            } else {
                "SNAPSHOT"
            }],
            reason
        );
        assert_eq!(f.state.imoexf_rest_attempts.load(Ordering::SeqCst), 1);
        assert!(!j
            .fixture_lines()
            .iter()
            .any(|v| v["event"] == "READY" || v["event"] == "RESYNC_COMPLETED"));
        if mode == 103 {
            assert_eq!(d["metadata"]["transport_complete"], true);
            assert_eq!(d["metadata"]["response_sha256"].as_str().unwrap().len(), 64);
        }
        if mode == 106 {
            assert_eq!(d["metadata"]["transport_complete"], false);
            assert!(d["metadata"]["response_sha256"].is_null());
        }
    }
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn rest_resync_missing_known_is_integrity_not_protocol_or_retry() {
    let (f, c, j) = setup("missing-known", 109).await;
    let (p, row) = prefix(&c, f.state.cut - 180000).await;
    let (stop, rx) = watch::channel(false);
    assert_eq!(
        worker(
            c,
            f.upstream.clone(),
            ShadowInstrument::Imoexf,
            j.clone(),
            stop,
            rx
        )
        .await
        .err(),
        Some(Error::CanonicalIntegrity)
    );
    let d = diagnostic(&j);
    assert_eq!(d["stage"], "INVENTORY");
    assert_eq!(d["reason"], "KNOWN_M1_MISSING");
    assert_eq!(d["retryable"], false);
    assert_eq!(p.checkpoint().await.unwrap(), Some(row));
    assert_eq!(f.state.imoexf_rest_attempts.load(Ordering::SeqCst), 1);
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn rest_resync_persistent_availability_waits_without_refilling_or_faking_gap_progress() {
    let (f, c, j) = setup("exhaustion", 101).await;
    let (p, row) = prefix(&c, f.state.cut - 180000).await;
    let (stop, rx) = watch::channel(false);
    let task = tokio::spawn(worker(
        c,
        f.upstream.clone(),
        ShadowInstrument::Imoexf,
        j.clone(),
        stop.clone(),
        rx,
    ));
    resilience::wait_event(&j, "BACKOFF").await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(700)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert!(!task.is_finished());
    tokio::time::resume();
    stop.send(true).unwrap();
    task.await.unwrap().unwrap();
    assert_eq!(p.checkpoint().await.unwrap(), Some(row));
    assert!(!j.fixture_lines().iter().any(|v| v["event"] == "READY"));
}

#[tokio::test]
#[ignore = "requires disposable local Redis"]
async fn rest_resync_stop_cancels_body_fetch_and_retry_backoff() {
    for mode in [101, 107] {
        let (f, c, j) = setup(&format!("stop-{mode}"), mode).await;
        let (stop, rx) = watch::channel(false);
        let task = tokio::spawn(worker(
            c,
            f.upstream.clone(),
            ShadowInstrument::Imoexf,
            j.clone(),
            stop.clone(),
            rx,
        ));
        if mode == 107 {
            tokio::time::timeout(Duration::from_secs(3), f.state.history_entered.notified())
                .await
                .unwrap();
        } else {
            resilience::wait_event(&j, "BACKOFF").await;
        }
        stop.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(!j.fixture_lines().iter().any(|v| v["event"] == "READY"));
        f.state.history_release.notify_one();
    }
}

#[tokio::test]
#[ignore = "requires disposable local Redis and cfg(test) process"]
async fn rest_resync_body_deadline_is_fatal_with_received_metadata() {
    let (f, c, j) = setup("body-deadline", 107).await;
    let (stop, rx) = watch::channel(false);
    let result = worker(
        c,
        f.upstream.clone(),
        ShadowInstrument::Imoexf,
        j.clone(),
        stop,
        rx,
    )
    .await;
    assert_eq!(result.err(), Some(Error::Protocol));
    let d = diagnostic(&j);
    assert_eq!(d["metadata"]["http_status"], 200);
    assert_eq!(d["metadata"]["declared_body_bytes"], 1000);
    assert!(d["metadata"]["observed_body_bytes"].as_u64().unwrap() > 0);
    assert_eq!(d["metadata"]["transport_complete"], false);
    assert_eq!(d["retryable"], false);
    assert!(d["reason"]["FETCH"] == "DEADLINE" || d["reason"]["FETCH"] == "BODY_READ");
    assert_eq!(f.state.imoexf_rest_attempts.load(Ordering::SeqCst), 1);
    f.state.history_release.notify_one();
}

#[tokio::test]
#[ignore = "requires disposable local Redis and cfg(test) process"]
async fn rest_resync_durable_hold_isolates_peers_and_m10_after_actual_process_stop() {
    use crate::continuous::{
        self,
        tests::{config as continuous_config, policy, prepare_redis, Directory},
    };
    let root = Directory::new();
    let c = continuous_config(&root, std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap());
    policy(&c, json!([]));
    prepare_redis(&c).await;
    continuous::initialize(&c).await.unwrap();
    let f = Fixture::start().await;
    f.state.resync_mode.store(103, Ordering::SeqCst);
    f.state.http_mode.store(4, Ordering::SeqCst); // real prior-day nonempty M10 fixtures
                                                  // Fixture Schedule describes yesterday, so restore its explicit saved Plan
                                                  // before expecting historical M10 progress (never invent today's session).
    let i = ShadowInstrument::Imoexf;
    let g = f.upstream.grant().await.unwrap();
    let cal = crate::m10::calendar::Calendar::admit(
        f.upstream.schedule(i, &g.token).await.unwrap(),
        i,
        Utc::now().timestamp_millis(),
    )
    .unwrap();
    let plan = cal.plan(*cal.days.keys().next().unwrap()).unwrap().unwrap();
    let db = crate::m10::store::Store::new(
        Publisher::connect(&c.redis_url, &c.prefix(), i)
            .await
            .unwrap(),
        &c.prefix(),
        i,
    );
    db.append_session(&crate::m10::store::Session::Plan(plan))
        .await
        .unwrap();
    let mut process = process::Process::start(&c, f.upstream.wire.as_ref().unwrap());
    let e = process.event("REST_RESYNC_REJECTED").await;
    assert_eq!(e["details"]["rest_resync"]["reason"]["SNAPSHOT"], "BODY");
    process.event("SOURCE_HOLD").await;
    let ready = [
        process.ready().await["instrument"]
            .as_str()
            .unwrap()
            .to_owned(),
        process.ready().await["instrument"]
            .as_str()
            .unwrap()
            .to_owned(),
    ];
    assert!(ready.contains(&"usdrubf".into()) && ready.contains(&"riz6".into()));
    loop {
        if process.event("M10_PUBLISHED").await["instrument"] == "imoexf" {
            break;
        }
    }
    let (exit, events) = process.finish(libc::SIGTERM).await;
    assert!(!exit.success());
    assert!(!events
        .iter()
        .any(|e| e["instrument"] == "imoexf" && e["event"] == "READY"));
    assert!(events
        .iter()
        .any(|e| e["event"] == "STOPPED" && e["instrument"] == "usdrubf"));
    let r = continuous::Runtime::open(&c, continuous::instance_token(&c).unwrap())
        .await
        .unwrap();
    assert!(r.held(ShadowInstrument::Imoexf, 60));
    assert!(!r.held(ShadowInstrument::Imoexf, 600));
    assert!(!r.held(ShadowInstrument::Usdrubf, 60));
    assert!(!r.held(ShadowInstrument::Riz6, 60));
    r.finish(true, true).await.unwrap();
}

#[tokio::test]
async fn rest_resync_snapshot_typed_rejections_are_safe_bounded_and_not_retryable() {
    let f = Fixture::start().await;
    let i = ShadowInstrument::Imoexf;
    let grant = f.upstream.grant().await.unwrap();
    let start = DateTime::<Utc>::from_timestamp_millis(f.state.cut - 180000).unwrap();
    let end = DateTime::<Utc>::from_timestamp_millis(f.state.cut).unwrap();
    let plan = ClosedM1RequestPlan::new(start, end, vec![end]).unwrap();
    let evidence = f.upstream.history(i, &grant.token, &plan).await.unwrap();
    let j = Journal::new("resync-safe-bounds".into(), i);
    let d = diagnosed::Diagnostic::snapshot(i, 4, 16, 1, &plan, &evidence);
    for _ in 0..40 {
        let mut transient = d.clone();
        transient.stage = Stage::Fetch;
        transient.reason = Reason::Fetch(PrimaryGetReason::HttpStatus);
        transient.fetch_failure = Some(PrimaryGetFailure::Unavailable);
        transient.part_count = None;
        transient.metadata = PrimaryGetMetadata {
            http_status: Some(503),
            ..Default::default()
        };
        transient.retryable = true;
        diagnosed::reject(&j, transient, Error::Read).unwrap();
    }
    for kind in [
        "identity",
        "range",
        "transport",
        "body",
        "freshness",
        "bar",
        "conflict",
        "empty-parts",
    ] {
        let mut e = evidence.clone();
        let p = &mut e.parts[0];
        match kind {
            "identity" => p.symbol = "private-wrong-binding-do-not-log".into(),
            "range" => e.start -= chrono::Duration::minutes(1),
            "transport" => p.transport_complete = false,
            "body" => p.response_sha256 = "0".repeat(64),
            "freshness" => p.received_at = Utc::now() + chrono::Duration::minutes(1),
            "bar" | "conflict" => {
                let mut v: Value = serde_json::from_str(&p.raw_body).unwrap();
                if kind == "bar" {
                    v["bars"][0]["volume"]["value"] = "-1".into();
                } else {
                    let mut extra = v["bars"][0].clone();
                    extra["volume"]["value"] = "2".into();
                    v["bars"].as_array_mut().unwrap().push(extra);
                }
                p.raw_body = v.to_string();
                p.declared_body_bytes = Some(p.raw_body.len() as u64);
                p.response_sha256 = crate::digest(p.raw_body.as_bytes());
            }
            "empty-parts" => e.parts.clear(),
            _ => unreachable!(),
        }
        let context = diagnosed::Diagnostic::snapshot(i, 4, 16, 1, &plan, &e);
        assert!(matches!(
            diagnosed::admit(i, e, &plan, &j, context),
            Err(Error::Protocol)
        ));
        if kind == "transport" {
            assert!(
                j.fixture_lines().last().unwrap()["details"]["rest_resync"]["metadata"]
                    ["response_sha256"]
                    .is_null()
            );
        }
    }
    let rows = j.fixture_lines();
    assert_eq!(rows.len(), 24); //16 transient +8 terminal; fatal budget reserved
    for row in &rows {
        let text = row.to_string();
        assert!(text.len() < 1800 && !text.contains("private-") && !text.contains("dummy-access-"));
    }
    let reasons: Vec<_> = rows[16..]
        .iter()
        .map(|v| v["details"]["rest_resync"]["reason"].clone())
        .collect();
    for r in [
        SnapshotReason::Identity,
        SnapshotReason::Range,
        SnapshotReason::Transport,
        SnapshotReason::Body,
        SnapshotReason::Freshness,
        SnapshotReason::Bar,
        SnapshotReason::Conflict,
    ] {
        assert!(reasons.contains(&serde_json::to_value(Reason::Snapshot(r)).unwrap()));
    }
    assert!(reasons.contains(&json!("MISSING_PART")));
}
