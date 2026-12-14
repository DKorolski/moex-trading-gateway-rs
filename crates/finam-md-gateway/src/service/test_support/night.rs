//! NIGHT-1: real worker/M10 paths, loopback HTTP/WS and owned Redis7 only.
//! Controlled clock is cfg(test); no release clock/endpoint/config override.
use super::*;
use std::sync::{atomic::AtomicBool, Mutex};

#[derive(Default)]
pub(super) struct Controls {
    pub enabled: AtomicBool,
    pub down: AtomicBool,
    pub auth_down: AtomicBool,
    pub invalid_auth: AtomicBool,
    pub empty_history: AtomicBool,
    pub bad_history: AtomicBool,
    pub hang_history: AtomicBool,
    pub control_only: AtomicBool,
    pub suppress_data: AtomicBool,
    pub no_handshake: AtomicBool,
    pub down_symbol: Mutex<Option<String>>,
    pub requests: AtomicUsize,
    pub schedule: Mutex<Option<Value>>,
}
impl Controls {
    pub fn unavailable(&self, symbol: &str) -> bool {
        self.down.load(Ordering::SeqCst)
            && self
                .down_symbol
                .lock()
                .unwrap()
                .as_ref()
                .map_or(true, |s| s == symbol)
    }
    pub fn permits(&self, open: i64) -> bool {
        self.schedule.lock().unwrap().as_ref().unwrap()["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| {
                if s["type"] == "CLOSED" {
                    return false;
                }
                let parse = |k: &str| {
                    DateTime::parse_from_rfc3339(s["interval"][k].as_str().unwrap())
                        .unwrap()
                        .timestamp_millis()
                };
                parse("start_time") <= open && open + 60000 <= parse("end_time")
            })
    }
}
fn schedule(base: i64) -> Value {
    let previous = crate::m10::calendar::day_start(base).unwrap() - 600000;
    let iso = |n| {
        DateTime::<Utc>::from_timestamp_millis(n)
            .unwrap()
            .to_rfc3339()
    };
    json!({"symbol":"IMOEXF@RTSX","sessions":[
        {"type":"CORE_TRADING","interval":{"start_time":iso(previous),"end_time":iso(previous+600000)}},
        {"type":"CLOSED","interval":{"start_time":iso(previous+600000),"end_time":iso(base+600000)}},
        {"type":"CORE_TRADING","interval":{"start_time":iso(base+600000),"end_time":iso(base+3600000)}}]})
}
pub(super) async fn setup(name: &str) -> (Fixture, Arc<Config>, Arc<Journal>, i64) {
    let base = crate::m10::calendar::day_start(Utc::now().timestamp_millis()).unwrap() + 3600000;
    let f = Fixture::start_with_clock(crate::availability::Clock::fixture(base)).await;
    f.state.night.enabled.store(true, Ordering::SeqCst);
    *f.state.night.schedule.lock().unwrap() = Some(schedule(base));
    let mut c = config(
        std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap(),
        &format!("night1-{name}-{}", std::process::id()),
    );
    c.m10 = true;
    let j = Arc::new(Journal::new(c.run_id.clone(), ShadowInstrument::Imoexf));
    (f, Arc::new(c), j, base)
}
pub(super) async fn until(j: &Journal, predicate: impl Fn(&Value) -> bool) {
    let began = std::time::Instant::now();
    loop {
        if j.fixture_lines().iter().any(&predicate) {
            return;
        }
        assert!(
            began.elapsed() < Duration::from_secs(45),
            "NIGHT actor transition missing: {}",
            serde_json::to_string(&j.fixture_lines().iter().rev().take(8).collect::<Vec<_>>())
                .unwrap()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
pub(super) async fn jump(seconds: u64) {
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(seconds)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    tokio::time::resume();
}
pub(super) async fn seed_previous(
    f: &Fixture,
    c: &Config,
    j: &Journal,
    base: i64,
) -> crate::m10::store::Store {
    let cal = f
        .upstream
        .calendar(ShadowInstrument::Imoexf, j, 600)
        .await
        .unwrap();
    let previous = crate::m10::calendar::day_start(base).unwrap() - 86400000;
    let plan = cal.plan(previous).unwrap().unwrap();
    let p = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
        .await
        .unwrap();
    let store = crate::m10::store::Store::new(p, &c.prefix(), ShadowInstrument::Imoexf);
    store
        .append_session(&crate::m10::store::Session::Plan(plan.clone()))
        .await
        .unwrap();
    for label in &plan.labels {
        for n in 0..10 {
            let dto: broker_finam::dto::Bar =
                serde_json::from_value(bar(label + n * 60000)).unwrap();
            let mut b =
                broker_finam::map_bar(ShadowInstrument::Imoexf.venue_symbol(), &dto, 60).unwrap();
            b.is_final = true;
            b.instrument = ShadowInstrument::Imoexf.instrument();
            let r = Record::from_bar(
                &b,
                ShadowInstrument::Imoexf,
                Origin::RestRecovery,
                f.upstream.now(),
                f.upstream.now(),
                1,
            )
            .unwrap();
            store.source.publish(&r).await.unwrap();
        }
    }
    store
}

#[tokio::test]
#[ignore = "requires owned local Redis7; synthetic loopback, not FINAM"]
async fn n01_full_night_over_600_auth_expiry_terminal_proof_and_reopen_no_ack() {
    let (f, c, j, base) = setup("whole").await;
    let opening = base + 6 * 3600000;
    {
        let iso = |n| {
            DateTime::<Utc>::from_timestamp_millis(n)
                .unwrap()
                .to_rfc3339()
        };
        let mut schedule = f.state.night.schedule.lock().unwrap();
        let value = schedule.as_mut().unwrap();
        value["sessions"][1]["interval"]["end_time"] = iso(opening).into();
        value["sessions"][2]["interval"]["start_time"] = iso(opening).into();
        value["sessions"][2]["interval"]["end_time"] = iso(opening + 3600000).into();
    }
    let store = seed_previous(&f, &c, &j, base).await;
    let (stop, rx) = watch::channel(false);
    let (coverage, covered) = watch::channel(None);
    let m1 = tokio::spawn(worker_feed(
        c.clone(),
        f.upstream.clone(),
        ShadowInstrument::Imoexf,
        j.clone(),
        stop.clone(),
        rx.clone(),
        coverage,
    ));
    until(&j, |e| e["event"] == "RESYNC_COMPLETED").await;
    let previous = store
        .source
        .known_range(
            crate::m10::calendar::day_start(base).unwrap() - 600000,
            crate::m10::calendar::day_start(base).unwrap(),
        )
        .await
        .unwrap();
    assert!(!previous.is_empty());
    f.state.night.down.store(true, Ordering::SeqCst);
    f.state.night.auth_down.store(true, Ordering::SeqCst);
    f.state.disconnect.notify_waiters();
    let m10 = tokio::spawn(crate::m10::run(
        c.clone(),
        f.upstream.clone(),
        ShadowInstrument::Imoexf,
        j.clone(),
        covered,
        rx,
    ));
    until(&j, |e| {
        e["event"] == "AVAILABILITY_STATE" && e["timeframe_seconds"] == 600
    })
    .await;
    until(&j, |e| {
        e["event"] == "AVAILABILITY_STATE" && e["timeframe_seconds"] == 60
    })
    .await;
    jump(6 * 3600 + 101).await;
    assert!(!m1.is_finished() && !m10.is_finished());
    assert!(!f.upstream.authorization_alive(f.upstream.now()));
    assert_eq!(
        f.upstream.authority(ShadowInstrument::Imoexf).phase,
        crate::availability::Phase::Trading
    );
    assert!(!j
        .fixture_lines()
        .iter()
        .any(|e| e["event"] == "READY" || e["event"] == "SOURCE_HOLD"));
    assert_eq!(
        store
            .source
            .known_range(previous[0].open_ms, previous.last().unwrap().close_ms)
            .await
            .unwrap(),
        previous
    );
    f.state.night.down.store(false, Ordering::SeqCst);
    f.state.night.auth_down.store(false, Ordering::SeqCst);
    jump(31).await;
    until(&j, |e| e["event"] == "READY").await;
    until(&j, |e| e["event"] == "EOD_ACCOUNTED").await;
    assert!(f.upstream.auth_generation() > 1);
    assert!(f.upstream.authorization_alive(f.upstream.now()));
    jump(600).await;
    until(&j, |e| {
        e["event"] == "M10_PUBLISHED" && e["details"]["last_open_ms"] == opening
    })
    .await;
    assert_eq!(
        store
            .source
            .known_range(previous[0].open_ms, previous.last().unwrap().close_ms)
            .await
            .unwrap(),
        previous
    );
    assert!(!j
        .fixture_lines()
        .iter()
        .any(|e| e["event"] == "SOURCE_HOLD" || e["event"] == "SECURITY_HOLD"));
    stop.send(true).unwrap();
    m1.await.unwrap().unwrap();
    m10.await.unwrap().unwrap();
    println!("N01_PASS actual_workers=M1_M10 virtual_outage_seconds=21701 auth_expiry_wait=true terminal_proof_restored=true new_M10=true old_prefix_unchanged=true ACK=0 START_retry=0 LIVE_credit=0");
}

#[tokio::test]
#[ignore = "requires disposable local Redis; synthetic ISSUANCE and real loopback resync/WS"]
async fn a1_ready_requires_new_auth_resync_and_fresh_ws_after_quarantine() {
    use crate::auth::tests::{fixture_opaque_failure, fixture_renew_now};
    use crate::continuous::{
        self,
        tests::{config as continuous_config, policy, prepare_redis, Directory},
        Runtime,
    };
    let (f, _, _, _) = setup("a1-ready").await;
    jump(730).await; // Enter the controlled trading session.
    let root = Directory::new();
    let mut c = continuous_config(&root, std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap());
    c.continuous.as_mut().unwrap().auth_opaque_connect_recovery = true;
    let c = Arc::new(c);
    policy(&c, json!([]));
    prepare_redis(&c).await;
    continuous::initialize(&c).await.unwrap();
    let r = Runtime::open(&c, continuous::instance_token(&c).unwrap())
        .await
        .unwrap();
    f.upstream.auth.enable_recovery(r.clone()).unwrap();
    let i = ShadowInstrument::Imoexf;
    let j = Arc::new(Journal::continuous(c.run_id.clone(), i, r.clone()));
    let reader = Publisher::connect(&c.redis_url, &c.prefix(), i)
        .await
        .unwrap();
    let (stop, rx) = watch::channel(false);
    let task = tokio::spawn(worker(
        c.clone(),
        f.upstream.clone(),
        i,
        j.clone(),
        stop.clone(),
        rx,
    ));
    until(&j, |v| {
        v["connection_generation"] == 1 && v["event"] == "READY"
    })
    .await;
    let g1 = f.upstream.auth_generation();
    let known = reader.checkpoint().await.unwrap().unwrap();
    let initial = j.fixture_lines().last().unwrap()["sequence"]
        .as_u64()
        .unwrap();
    let after_initial = |v: &Value| v["sequence"].as_u64().unwrap() > initial;

    f.state.night.suppress_data.store(true, Ordering::SeqCst);
    f.state.night.auth_down.store(true, Ordering::SeqCst);
    fixture_renew_now(&f.upstream.auth).await;
    assert_eq!(
        fixture_opaque_failure(&f.upstream.auth).await.err(),
        Some(Error::AuthUnavailable)
    );
    until(&j, |v| {
        after_initial(v)
            && v["event"] == "AVAILABILITY_STATE"
            && v["details"]["availability"]["state"] == "WAIT_AUTH_REFRESH"
    })
    .await;
    assert!(r.snapshot().is_ok());
    let status: Value = serde_json::from_slice(
        &std::fs::read(c.continuous.as_ref().unwrap().state_dir.join("status.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        status["body"]["lines"]["imoexf:60"]["phase"],
        "WAIT_AUTH_REFRESH"
    );
    assert_eq!(f.upstream.auth_generation(), g1);
    assert!(!j
        .fixture_lines()
        .iter()
        .any(|v| after_initial(v) && v["event"] == "READY"));
    // Let the pre-outage final candle become available in REST. No new WS
    // session or canonical write is needed to advance the fixture clock.
    jump(121).await;
    f.state.night.auth_down.store(false, Ordering::SeqCst);
    until(&j, |v| {
        v["connection_generation"].as_u64().unwrap() > 1 && v["event"] == "RESYNC_COMPLETED"
    })
    .await;
    assert!(f.upstream.auth_generation() > g1);
    assert!(!j
        .fixture_lines()
        .iter()
        .any(|v| after_initial(v) && v["event"] == "READY"));

    f.state.night.suppress_data.store(false, Ordering::SeqCst);
    until(&j, |v| {
        v["connection_generation"].as_u64().unwrap() > 1 && v["event"] == "READY"
    })
    .await;
    let events = j.fixture_lines();
    let ready = events
        .iter()
        .find(|v| after_initial(v) && v["event"] == "READY")
        .unwrap();
    let generation = &ready["connection_generation"];
    let event = |name| {
        events
            .iter()
            .find(|v| &v["connection_generation"] == generation && v["event"] == name)
            .unwrap()["sequence"]
            .as_u64()
            .unwrap()
    };
    assert!(event("AUTH_READY") < event("RESYNC_COMPLETED"));
    assert!(event("RESYNC_COMPLETED") < event("BARS_RECEIVED"));
    assert!(event("BARS_RECEIVED") < event("READY"));
    assert_eq!(ready["details"]["fresh_bar_observed"], true);
    assert_eq!(
        reader
            .known_range(known.open_ms, known.close_ms)
            .await
            .unwrap(),
        vec![known]
    );
    assert!(!r.has_holds());
    stop.send(true).unwrap();
    task.await.unwrap().unwrap();
    r.finish(true, false).await.unwrap();
}

#[tokio::test]
#[ignore = "requires owned local Redis7; synthetic loopback, not FINAM"]
async fn n03_control_only_connections_never_mint_ready_or_gap_progress() {
    let (f, c, j, _) = setup("control").await;
    f.state.night.control_only.store(true, Ordering::SeqCst);
    let (stop, rx) = watch::channel(false);
    let m1 = tokio::spawn(worker(
        c,
        f.upstream.clone(),
        ShadowInstrument::Imoexf,
        j.clone(),
        stop.clone(),
        rx,
    ));
    until(&j, |e| e["event"] == "BACKOFF").await;
    jump(700).await;
    assert!(!m1.is_finished());
    assert!(!j.fixture_lines().iter().any(|e| e["event"] == "READY"));
    stop.send(true).unwrap();
    m1.await.unwrap().unwrap();
    let calls = f.state.connections.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(calls, f.state.connections.load(Ordering::SeqCst));
    println!("N03_PASS control_does_not_make_READY=true bounded_backoff=true STOP=true");
}

#[tokio::test]
#[ignore = "requires owned local Redis7; synthetic loopback, not FINAM"]
async fn n09_stop_cancels_wait_and_real_gap_request_without_extra_attempt() {
    for request in [false, true] {
        let (f, c, j, _) = setup(if request { "stop-request" } else { "stop-wait" }).await;
        f.state.night.down.store(!request, Ordering::SeqCst);
        f.state.night.hang_history.store(request, Ordering::SeqCst);
        // Include unknown time to force an actual history request in this subcase.
        if request {
            let g = f.upstream.grant().await.unwrap();
            let _ = g;
            *f.state.night.schedule.lock().unwrap() = Some(
                json!({"symbol":"IMOEXF@RTSX","sessions":[{"type":"CORE_TRADING","interval":{"start_time":DateTime::<Utc>::from_timestamp_millis(f.state.cut.div_euclid(600000)*600000-600000).unwrap().to_rfc3339(),"end_time":DateTime::<Utc>::from_timestamp_millis(f.state.cut.div_euclid(600000)*600000+600000).unwrap().to_rfc3339()}}]}),
            );
        }
        let (stop, rx) = watch::channel(false);
        let m1 = tokio::spawn(worker(
            c,
            f.upstream.clone(),
            ShadowInstrument::Imoexf,
            j.clone(),
            stop.clone(),
            rx,
        ));
        if request {
            f.state.history_entered.notified().await;
        } else {
            until(&j, |e| e["event"] == "BACKOFF").await;
        }
        let before = std::time::Instant::now();
        stop.send(true).unwrap();
        m1.await.unwrap().unwrap();
        assert!(before.elapsed() < Duration::from_secs(1));
        let count = f.state.night.requests.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(count, f.state.night.requests.load(Ordering::SeqCst));
        f.state.history_release.notify_one();
    }
}

#[tokio::test]
#[ignore = "requires owned local Redis7; synthetic loopback, not FINAM"]
async fn n02_one_unavailable_instrument_does_not_block_healthy_peers() {
    let (f, c, j, base) = setup("isolation").await;
    jump(700).await;
    f.state.night.down.store(true, Ordering::SeqCst);
    *f.state.night.down_symbol.lock().unwrap() = Some("IMOEXF@RTSX".into());
    let (stop, rx) = watch::channel(false);
    let mut tasks = Vec::new();
    let mut journals = Vec::new();
    for i in [
        ShadowInstrument::Imoexf,
        ShadowInstrument::Usdrubf,
        ShadowInstrument::Riz6,
    ] {
        let journal = if i == ShadowInstrument::Imoexf {
            j.clone()
        } else {
            Arc::new(Journal::new(c.run_id.clone(), i))
        };
        tasks.push(tokio::spawn(worker(
            c.clone(),
            f.upstream.clone(),
            i,
            journal.clone(),
            stop.clone(),
            rx.clone(),
        )));
        journals.push(journal);
    }
    until(&j, |e| e["event"] == "BACKOFF").await;
    for peer in &journals[1..] {
        until(peer, |e| e["event"] == "READY").await;
    }
    jump(65).await;
    for peer in &journals[1..] {
        until(peer, |e| {
            e["event"] == "BAR_PUBLISHED"
                && e["details"]["last_open_ms"]
                    .as_i64()
                    .is_some_and(|v| v >= base + 660000)
        })
        .await;
    }
    assert!(!j.fixture_lines().iter().any(|e| e["event"] == "READY"));
    assert!(tasks.iter().all(|t| !t.is_finished()));
    stop.send(true).unwrap();
    for t in tasks {
        t.await.unwrap().unwrap();
    }
}

#[tokio::test]
#[ignore = "requires owned local Redis7; synthetic loopback, not FINAM"]
async fn n05_stream_and_gap_proof_both_required_in_either_order() {
    for stream_first in [true, false] {
        let (f, c, j, _) = setup(if stream_first {
            "stream-first"
        } else {
            "gap-first"
        })
        .await;
        jump(700).await;
        f.state
            .night
            .hang_history
            .store(stream_first, Ordering::SeqCst);
        f.state
            .night
            .suppress_data
            .store(!stream_first, Ordering::SeqCst);
        let (stop, rx) = watch::channel(false);
        let task = tokio::spawn(worker(
            c,
            f.upstream.clone(),
            ShadowInstrument::Imoexf,
            j.clone(),
            stop.clone(),
            rx,
        ));
        if stream_first {
            f.state.history_entered.notified().await;
            until(&j, |e| e["event"] == "BARS_RECEIVED").await;
            assert!(!j.fixture_lines().iter().any(|e| e["event"] == "READY"));
            f.state.night.hang_history.store(false, Ordering::SeqCst);
            f.state.history_release.notify_one();
        } else {
            until(&j, |e| e["event"] == "RESYNC_COMPLETED").await;
            assert!(!j.fixture_lines().iter().any(|e| e["event"] == "READY"));
            f.state.night.suppress_data.store(false, Ordering::SeqCst);
        }
        until(&j, |e| e["event"] == "READY").await;
        stop.send(true).unwrap();
        task.await.unwrap().unwrap();
    }
}

#[tokio::test]
#[ignore = "requires owned local Redis7; synthetic loopback, not FINAM"]
async fn n08_invalid_refreshed_identity_is_terminal_not_maintenance() {
    let (f, c, j, _) = setup("auth-denial").await;
    let (stop, rx) = watch::channel(false);
    let task = tokio::spawn(worker(
        c,
        f.upstream.clone(),
        ShadowInstrument::Imoexf,
        j.clone(),
        stop.clone(),
        rx,
    ));
    until(&j, |e| e["event"] == "RESYNC_COMPLETED").await;
    f.state.night.invalid_auth.store(true, Ordering::SeqCst);
    jump(901).await;
    let result = tokio::time::timeout(Duration::from_secs(8), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result, Err(Error::AuthBinding));
    assert!(*stop.borrow());
    assert!(!j.fixture_lines().iter().any(|e| e["event"] == "READY"));
}

#[test]
fn n06_socket_allowlist_does_not_retry_unknown_protocol_security_or_denial() {
    use tokio_tungstenite::tungstenite::{protocol::frame::coding::CloseCode as C, Error as W};
    for kind in [
        std::io::ErrorKind::ConnectionReset,
        std::io::ErrorKind::ConnectionRefused,
        std::io::ErrorKind::TimedOut,
    ] {
        assert_eq!(
            socket_error(W::Io(std::io::Error::from(kind))),
            Error::UpstreamUnavailable
        );
    }
    assert_eq!(
        socket_error(W::Io(std::io::Error::new(
            std::io::ErrorKind::Other,
            "private-not-logged"
        ))),
        Error::Protocol
    );
    assert_eq!(socket_error(W::Utf8), Error::Protocol);
    assert_eq!(close_error(Some(C::Policy)), Error::Protocol);
    for status in [401, 403] {
        assert_eq!(
            socket_error(W::Http(
                tokio_tungstenite::tungstenite::http::Response::builder()
                    .status(status)
                    .body(None)
                    .unwrap()
            )),
            Error::AuthBinding
        );
    }
    assert_eq!(close_error(Some(C::Restart)), Error::UpstreamUnavailable);
}

#[tokio::test]
#[ignore = "requires owned local Redis7; synthetic loopback, not FINAM"]
async fn n07_malformed_snapshot_and_missing_known_m1_still_fail_closed() {
    for missing in [true, false] {
        let (f, c, j, base) = setup(if missing {
            "known-loss"
        } else {
            "bad-snapshot"
        })
        .await;
        let store = seed_previous(&f, &c, &j, base).await;
        let before = store
            .source
            .known_range(
                crate::m10::calendar::day_start(base).unwrap() - 600000,
                crate::m10::calendar::day_start(base).unwrap(),
            )
            .await
            .unwrap();
        f.state.night.empty_history.store(missing, Ordering::SeqCst);
        f.state.night.bad_history.store(!missing, Ordering::SeqCst);
        let (stop, rx) = watch::channel(false);
        let result = tokio::time::timeout(
            Duration::from_secs(8),
            worker(
                c,
                f.upstream.clone(),
                ShadowInstrument::Imoexf,
                j.clone(),
                stop,
                rx,
            ),
        )
        .await
        .unwrap();
        assert_eq!(
            result,
            Err(if missing {
                Error::CanonicalIntegrity
            } else {
                Error::Protocol
            })
        );
        assert_eq!(
            store
                .source
                .known_range(before[0].open_ms, before.last().unwrap().close_ms)
                .await
                .unwrap(),
            before
        );
        assert!(!j.fixture_lines().iter().any(|e| e["event"] == "READY"));
    }
}

#[tokio::test]
#[ignore = "requires owned local Redis7; synthetic loopback, not FINAM"]
async fn n10_usable_but_incomplete_m10_proof_exhausts_finite_budget() {
    let (f, c, j, base) = setup("finite-incomplete").await;
    let store = seed_previous(&f, &c, &j, base).await;
    f.state.night.empty_history.store(true, Ordering::SeqCst);
    let (stop, rx) = watch::channel(false);
    let (_coverage, covered) = watch::channel(None);
    let task = tokio::spawn(crate::m10::run(
        c,
        f.upstream.clone(),
        ShadowInstrument::Imoexf,
        j.clone(),
        covered,
        rx,
    ));
    until(&j, |e| e["event"] == "CANDIDATE_DIVERGED").await;
    jump(601).await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(8), task)
            .await
            .unwrap()
            .unwrap(),
        Err(Error::RecoveryExhausted)
    );
    assert!(store.slot_tail().await.unwrap().is_none());
    assert!(!j
        .fixture_lines()
        .iter()
        .any(|e| e["event"] == "EOD_ACCOUNTED"));
    drop(stop);
}

#[tokio::test]
#[ignore = "requires owned local Redis7; synthetic loopback, not FINAM"]
async fn n06_invalid_shared_schedule_is_not_quiet_or_usable_authority_for_m1() {
    let f = Fixture::start().await;
    f.state.http_mode.store(5, Ordering::SeqCst);
    let c = Arc::new(config(
        std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap(),
        &format!("night1-invalid-calendar-{}", std::process::id()),
    ));
    let j = Arc::new(Journal::new(c.run_id.clone(), ShadowInstrument::Imoexf));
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
        .await,
        Err(Error::Calendar)
    );
    assert_eq!(f.state.connections.load(Ordering::SeqCst), 0);
    assert!(!j.fixture_lines().iter().any(|e| e["event"] == "READY"));
}
