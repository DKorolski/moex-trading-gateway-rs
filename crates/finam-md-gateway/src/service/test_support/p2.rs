//! R1 P2: actual callers and owned local fixtures. Never production endpoints.
use super::*;
use crate::{
    continuous::{
        self,
        tests::{config as continuous_config, policy, prepare_redis, Directory},
        Runtime,
    },
    recovery::Recovery,
};

async fn runtime() -> (Directory, Arc<Config>, Arc<Runtime>) {
    let root = Directory::new();
    let c = Arc::new(continuous_config(
        &root,
        std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap(),
    ));
    policy(&c, json!([]));
    prepare_redis(&c).await;
    continuous::initialize(&c).await.unwrap();
    let r = Runtime::open(&c, continuous::instance_token(&c).unwrap())
        .await
        .unwrap();
    (root, c, r)
}
async fn event(j: &Journal, name: &str, generation: u64) {
    night::until(j, |e| {
        e["event"] == name && e["connection_generation"] == generation
    })
    .await
}

#[tokio::test]
#[ignore = "owned local Redis7 only"]
async fn p2_m1_first_usable_rest_restores_small_remaining_before_delayed_cas() {
    let (_root, c, r) = runtime().await;
    let f = Fixture::start().await;
    let i = ShadowInstrument::Imoexf;
    let p = Publisher::connect(&c.redis_url, &c.prefix(), i)
        .await
        .unwrap()
        .with_runtime(Some(r.clone()));
    let j = Arc::new(Journal::continuous(c.run_id.clone(), i, r.clone()));
    r.before_write.active.store(true, Ordering::SeqCst);
    let work = {
        let (c, a, p, j) = (c.clone(), f.upstream.clone(), p.clone(), j.clone());
        tokio::spawn(async move {
            let data = Recovery::fixture_paused(Duration::from_millis(150));
            let subscription = Recovery::fixture_paused(Duration::from_millis(150));
            let progress = AtomicBool::new(false);
            subscription
                .limit(data.limit(resync(
                    &c,
                    &a,
                    &p,
                    i,
                    &j,
                    1,
                    (&progress, None, &data, &subscription),
                )))
                .await
        })
    };
    tokio::time::timeout(Duration::from_secs(3), r.before_write.entered.notified())
        .await
        .unwrap();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(2), work)
            .await
            .unwrap()
            .unwrap(),
        Err(Error::RecoveryExhausted)
    );
    assert!(p.checkpoint().await.unwrap().is_none());
    r.latch(i, 60, Error::RecoveryExhausted).unwrap();
    r.finish(true, true).await.unwrap();
    let status = continuous::inspect(&c).unwrap();
    assert_eq!(status["last_attempt"]["orderly"], true);
    assert_eq!(status["last_attempt"]["reason"], "LIFECYCLE_HOLD");
    assert_eq!(status["holds"]["imoexf:60"]["reason"], "RECOVERY_EXHAUSTED");
    println!("P2_01A_M1 actual_REST=true post_response_CAS_barrier=true remaining_ms=150 exhaustion=true no_publication=true");
}

#[tokio::test]
#[ignore = "owned local Redis7 only"]
async fn p2_m10_first_usable_proof_limits_cas_and_stop_still_cancels() {
    for stop_first in [false, true] {
        let root = Directory::new();
        let c = Arc::new(continuous_config(
            &root,
            std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap(),
        ));
        policy(&c, json!([]));
        prepare_redis(&c).await;
        continuous::initialize(&c).await.unwrap();
        let (f, _, seed_j, base) = night::setup(if stop_first {
            "p2-stop"
        } else {
            "p2-m10-budget"
        })
        .await;
        let store = night::seed_previous(&f, &c, &seed_j, base).await;
        let r = Runtime::open(&c, continuous::instance_token(&c).unwrap())
            .await
            .unwrap();
        let j = Arc::new(Journal::continuous(
            c.run_id.clone(),
            ShadowInstrument::Imoexf,
            r.clone(),
        ));
        let before = store
            .source
            .known_range(
                crate::m10::calendar::day_start(base).unwrap() - 600000,
                crate::m10::calendar::day_start(base).unwrap(),
            )
            .await
            .unwrap();
        r.before_write.active.store(true, Ordering::SeqCst);
        let (stop, rx) = watch::channel(false);
        let (_tx, coverage) = watch::channel(None);
        let task = tokio::spawn(crate::m10::run_recovering(
            c.clone(),
            f.upstream.clone(),
            ShadowInstrument::Imoexf,
            j.clone(),
            coverage,
            rx,
            Recovery::fixture_paused(Duration::from_millis(if stop_first { 2000 } else { 150 })),
        ));
        tokio::time::timeout(Duration::from_secs(3), r.before_write.entered.notified())
            .await
            .unwrap();
        if stop_first {
            stop.send(true).unwrap();
        }
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(3), task)
                .await
                .unwrap()
                .unwrap(),
            if stop_first {
                Ok(())
            } else {
                Err(Error::RecoveryExhausted)
            }
        );
        assert!(store.slot_tail().await.unwrap().is_none());
        assert_eq!(
            store
                .source
                .known_range(before[0].open_ms, before.last().unwrap().close_ms)
                .await
                .unwrap(),
            before
        );
        if !stop_first {
            r.latch(ShadowInstrument::Imoexf, 600, Error::RecoveryExhausted)
                .unwrap();
        }
        r.finish(true, !stop_first).await.unwrap();
        let status = continuous::inspect(&c).unwrap();
        assert_eq!(status["last_attempt"]["orderly"], true);
        assert_eq!(
            status["last_attempt"]["reason"],
            if stop_first {
                Value::Null
            } else {
                json!("LIFECYCLE_HOLD")
            }
        );
    }
}

#[tokio::test]
#[ignore = "owned local Redis7 only"]
async fn p2_m1_replayed_rest_and_closed_chunks_never_refill_missing_handshake_budget() {
    for closed in [false, true] {
        let now = Utc::now().timestamp_millis();
        let cut = (now - 1000).div_euclid(60000) * 60000;
        let f = Fixture::start_with_clock(crate::availability::Clock::frozen(now)).await;
        let base = now.div_euclid(600000) * 600000;
        let iso = |t| {
            DateTime::<Utc>::from_timestamp_millis(t)
                .unwrap()
                .to_rfc3339()
        };
        *f.state.night.schedule.lock().unwrap() = Some(
            json!({"symbol":"IMOEXF@RTSX","sessions":[{"type":if closed{"CLOSED"}else{"CORE_TRADING"},"interval":{"start_time":iso(base-600000),"end_time":iso(base+3600000)}}]}),
        );
        f.state.night.enabled.store(true, Ordering::SeqCst);
        f.state.night.no_handshake.store(true, Ordering::SeqCst);
        let c = Arc::new(config(
            std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap(),
            &format!("p2-handshake-{closed}-{}", std::process::id()),
        ));
        let j = Arc::new(Journal::new(c.run_id.clone(), ShadowInstrument::Imoexf));
        let (stop, rx) = watch::channel(false);
        let task = tokio::spawn(worker(
            c.clone(),
            f.upstream.clone(),
            ShadowInstrument::Imoexf,
            j.clone(),
            stop,
            rx,
        ));
        event(&j, "RESYNC_COMPLETED", 1).await;
        let p = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
            .await
            .unwrap();
        let before = p.known_range(cut - 900000, cut).await.unwrap();
        assert_eq!(before.is_empty(), closed);
        let mut generation = 1;
        loop {
            night::jump(6).await;
            tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    if task.is_finished()
                        || j.fixture_lines().iter().any(|e| {
                            e["event"] == "BACKOFF" && e["connection_generation"] == generation
                        })
                    {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
            if task.is_finished() {
                break;
            }
            night::jump(31).await;
            generation += 1;
            tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    if task.is_finished()
                        || j.fixture_lines().iter().any(|e| {
                            e["event"] == "RESYNC_COMPLETED"
                                && e["connection_generation"] == generation
                        })
                    {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
            if task.is_finished() {
                break;
            }
            assert!(generation < 30, "finite subscription was reset");
        }
        assert_eq!(task.await.unwrap(), Err(Error::RecoveryExhausted));
        assert!(generation > 5);
        assert_eq!(p.known_range(cut - 900000, cut).await.unwrap(), before);
        assert!(!j
            .fixture_lines()
            .iter()
            .any(|e| e["event"] == "READY" || e["event"] == "SUBSCRIBE_SENT"));
        println!("P2_01B actual_worker=true closed={closed} attempts={generation} immutable_prefix=true READY=0 finite_exhaustion=true");
    }
}

#[tokio::test]
#[ignore = "owned local Redis7 only"]
async fn p2_real_new_canonical_progress_clears_only_the_data_episode() {
    let f = Fixture::start().await;
    let c = config(
        std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap(),
        &format!("p2-new-progress-{}", std::process::id()),
    );
    let i = ShadowInstrument::Imoexf;
    let p = Publisher::connect(&c.redis_url, &c.prefix(), i)
        .await
        .unwrap();
    let j = Journal::new(c.run_id.clone(), i);
    let data = Recovery::default();
    let subscription = Recovery::default();
    let progress = AtomicBool::new(false);
    resync(
        &c,
        &f.upstream,
        &p,
        i,
        &j,
        1,
        (&progress, None, &data, &subscription),
    )
    .await
    .unwrap();
    let before = p.checkpoint().await.unwrap().unwrap();
    data.failed().unwrap();
    subscription.failed().unwrap();
    let data_episode = data.episode();
    let subscription_episode = subscription.episode();
    night::jump(599).await;
    data.wait_availability().unwrap();
    subscription.wait_availability().unwrap();
    data.limit(subscription.limit(resync(
        &c,
        &f.upstream,
        &p,
        i,
        &j,
        2,
        (&progress, Some(before.open_ms), &data, &subscription),
    )))
    .await
    .unwrap();
    assert_eq!(p.checkpoint().await.unwrap(), Some(before.clone()));
    assert_eq!(data.episode(), data_episode);
    assert_eq!(subscription.episode(), subscription_episode);
    assert!(data.remaining_ms().is_some_and(|n| n > 0 && n <= 1000));
    f.state.stage.store(1, Ordering::SeqCst);
    data.limit(subscription.limit(resync(
        &c,
        &f.upstream,
        &p,
        i,
        &j,
        3,
        (&progress, Some(before.open_ms), &data, &subscription),
    )))
    .await
    .unwrap();
    assert_eq!(data.episode(), None);
    assert_eq!(subscription.episode(), subscription_episode);
    let after = p.checkpoint().await.unwrap().unwrap();
    assert_eq!(after.open_ms, f.state.cut - 60000);
    assert_eq!(after.source, Origin::RestRecovery);
    assert!(after.open_ms > before.open_ms);
    println!("P2_01_PROGRESS actual_rest=true replay_preserved_episode=true new_append_cleared_data_only=true subscription_not_forgiven=true LIVE_credit=0");
}

#[tokio::test]
#[ignore = "owned local Redis7 only"]
async fn p2_wait_observing_same_wait_uses_one_monotonic_transition_owner() {
    let (f, c, j, _) = night::setup("p2-transitions").await;
    night::jump(700).await;
    let (stop, rx) = watch::channel(false);
    let task = tokio::spawn(worker(
        c,
        f.upstream.clone(),
        ShadowInstrument::Imoexf,
        j.clone(),
        stop.clone(),
        rx,
    ));
    event(&j, "READY", 1).await;
    for generation in 1..=2 {
        f.state.night.down.store(true, Ordering::SeqCst);
        f.state.disconnect.notify_waiters();
        event(&j, "BACKOFF", generation).await;
        if generation == 1 {
            f.state.night.down.store(false, Ordering::SeqCst);
            night::jump(31).await;
            event(&j, "READY", 2).await;
        }
    }
    let transitions: Vec<_> = j
        .fixture_lines()
        .into_iter()
        .filter(|e| e["event"] == "AVAILABILITY_STATE")
        .collect();
    assert!(transitions
        .windows(2)
        .all(|p| p[0]["details"]["availability"]["transition_sequence"]
            .as_u64()
            .unwrap()
            < p[1]["details"]["availability"]["transition_sequence"]
                .as_u64()
                .unwrap()));
    assert_eq!(
        transitions
            .iter()
            .filter(|e| e["details"]["availability"]["state"] == "WAIT_UPSTREAM")
            .count(),
        2
    );
    stop.send(true).unwrap();
    task.await.unwrap().unwrap();
}

#[tokio::test]
#[ignore = "owned local Redis7 only"]
async fn p2_cached_schedule_rejection_does_not_change_live_ws_generation() {
    let (_root, c, r) = runtime().await;
    let f = Fixture::start().await;
    let i = ShadowInstrument::Imoexf;
    let j = Arc::new(Journal::continuous(c.run_id.clone(), i, r.clone()));
    let (stop, rx) = watch::channel(false);
    let task = tokio::spawn(worker(
        c.clone(),
        f.upstream.clone(),
        i,
        j.clone(),
        stop.clone(),
        rx,
    ));
    event(&j, "READY", 1).await;
    let g = f.upstream.grant().await.unwrap();
    let raw = f.upstream.schedule(i, &g.token).await.unwrap();
    *f.state.night.schedule.lock().unwrap() = Some(serde_json::from_str(&raw.raw_body).unwrap());
    f.state.night.enabled.store(true, Ordering::SeqCst);
    f.state.night.down.store(true, Ordering::SeqCst);
    *f.upstream.schedule_cache(i).unwrap().refresh.lock().await = Instant::now();
    f.upstream.calendar(i, &j, 60).await.unwrap();
    assert!(j
        .fixture_lines()
        .iter()
        .any(|e| e["event"] == "UPSTREAM_REJECTED" && e["connection_generation"] == 0));
    r.snapshot().unwrap();
    let line = continuous::inspect(&c).unwrap()["lines"]["imoexf:60"].clone();
    assert_eq!(line["generation"], 1);
    assert_eq!(line["last_ws_generation"], 1);
    assert_eq!(line["phase"], "READY");
    assert_eq!(f.state.connections.load(Ordering::SeqCst), 1);
    stop.send(true).unwrap();
    task.await.unwrap().unwrap();
    r.finish(true, false).await.unwrap();
}

fn endpoint(f: &Fixture, url: String) -> Arc<Upstream> {
    let wire = f.upstream.wire.as_ref().unwrap();
    Arc::new(Upstream {
        auth: f.upstream.auth.clone(),
        account: f.upstream.account.clone(),
        calendars: Default::default(),
        wire: Some(Arc::new(Wire {
            opaque_rest: None,
            clock: wire.clock.clone(),
            http: wire.http.clone(),
            http_origin: wire.http_origin.clone(),
            ws_origin: url,
        })),
    })
}
fn ws_evidence(j: &Journal) -> Value {
    let lines = j.fixture_lines();
    let e = lines
        .iter()
        .rev()
        .find(|e| e["event"] == "WS_TRANSPORT_REJECTED")
        .expect("actual rejecting caller emitted no typed diagnostic")
        .clone();
    let raw = serde_json::to_string(&e).unwrap();
    for private in [
        "private-provider",
        "dummy-access-",
        "fixture-binding-",
        "Authorization",
    ] {
        assert!(!raw.contains(private));
    }
    assert!(raw.len() < 2000);
    e
}

#[tokio::test]
async fn p2_actual_ws_connect_emits_refused_http_tls_and_timeout_without_private_echo() {
    let f = Fixture::start().await;
    let g = f.upstream.grant().await.unwrap();
    let j = Arc::new(Journal::new(
        "p2-ws-connect".into(),
        ShadowInstrument::Imoexf,
    ));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    assert_eq!(
        connect(&endpoint(&f, format!("ws://{address}")), &g, &j, 41)
            .await
            .err(),
        Some(Error::UpstreamUnavailable)
    );
    let e = ws_evidence(&j);
    assert_eq!(e["details"]["ws_transport"]["io_kind"], "REFUSED");
    assert_eq!(e["connection_generation"], 41);
    for (status, expected) in [
        (503, Error::UpstreamUnavailable),
        (401, Error::AuthBinding),
        (501, Error::Protocol),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let peer = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut b = [0; 4096];
            let _ = s.read(&mut b).await;
            let _=s.write_all(format!("HTTP/1.1 {status} private-provider\r\nContent-Length: 16\r\nConnection: close\r\n\r\nprivate-provider").as_bytes()).await;
        });
        assert_eq!(
            connect(&endpoint(&f, format!("ws://{address}")), &g, &j, 42)
                .await
                .err(),
            Some(expected)
        );
        peer.await.unwrap();
        let e = ws_evidence(&j);
        assert_eq!(e["details"]["ws_transport"]["http_status"], status);
        assert_eq!(e["details"]["ws_transport"]["stage"], "CONNECT");
        assert_eq!(
            e["details"]["ws_transport"]["connection_auth_generation"],
            g.generation
        );
        assert_eq!(
            e["details"]["ws_transport"]["shared_auth_generation"],
            f.upstream.auth_generation()
        );
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let peer = tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut b = [0; 4096];
        let _ = s.read(&mut b).await;
        let _ = s.write_all(b"not TLS private-provider").await;
    });
    assert_eq!(
        connect(&endpoint(&f, format!("wss://{address}")), &g, &j, 43)
            .await
            .err(),
        Some(Error::Protocol)
    );
    peer.await.unwrap();
    assert_eq!(
        ws_evidence(&j)["details"]["ws_transport"]["retryable"],
        false
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let entered = Arc::new(Notify::new());
    let peer = {
        let entered = entered.clone();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut b = [0; 4096];
            let _ = s.read(&mut b).await;
            entered.notify_one();
            std::future::pending::<()>().await;
        })
    };
    let work = {
        let a = endpoint(&f, format!("ws://{address}"));
        let g = g.clone();
        let j = j.clone();
        tokio::spawn(async move { connect(&a, &g, &j, 44).await })
    };
    entered.notified().await;
    night::jump(6).await;
    assert_eq!(work.await.unwrap().err(), Some(Error::UpstreamUnavailable));
    peer.abort();
    let _ = peer.await;
    assert_eq!(
        ws_evidence(&j)["details"]["ws_transport"]["category"],
        "DEADLINE"
    );
}

#[tokio::test]
async fn p2_actual_ws_pump_read_and_close_emit_typed_causes_without_close_reason() {
    use tokio_tungstenite::tungstenite::protocol::{frame::coding::CloseCode as C, CloseFrame};
    let f = Fixture::start().await;
    let g = f.upstream.grant().await.unwrap();
    for code in [None, Some(C::Normal), Some(C::Policy)] {
        let j = Arc::new(Journal::new("p2-ws-pump".into(), ShadowInstrument::Imoexf));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let peer = tokio::spawn(async move {
            let (s, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(s).await.unwrap();
            ws.send(Message::Text(
                r#"{"type":"EVENT","eventInfo":{"event":"HANDSHAKE_SUCCESS"}}"#.into(),
            ))
            .await
            .unwrap();
            let _ = ws.next().await;
            if let Some(code) = code {
                let _ = ws
                    .send(Message::Close(Some(CloseFrame {
                        code,
                        reason: "private-provider-close".into(),
                    })))
                    .await;
            } else {
                #[allow(deprecated)]
                let _ = ws.get_ref().set_linger(Some(Duration::ZERO));
            }
        });
        let socket = connect(&endpoint(&f, format!("ws://{address}")), &g, &j, 45)
            .await
            .unwrap();
        let (tx, _rx) = mpsc::channel(10);
        let error = pump(
            socket,
            g.clone(),
            ShadowInstrument::Imoexf,
            j.clone(),
            45,
            tx,
            Arc::new(AtomicBool::new(false)),
            f.upstream.clone(),
        )
        .await
        .unwrap_err();
        peer.await.unwrap();
        assert_eq!(
            error,
            if code == Some(C::Policy) {
                Error::Protocol
            } else {
                Error::UpstreamUnavailable
            }
        );
        let e = ws_evidence(&j);
        let d = &e["details"]["ws_transport"];
        if let Some(code) = code {
            assert_eq!(d["stage"], "CLOSE");
            assert_eq!(d["close_code"], u16::from(code));
        } else {
            assert_eq!(d["stage"], "READ");
            assert!(matches!(
                d["category"].as_str(),
                Some("IO" | "RESET_WITHOUT_CLOSE" | "CONNECTION_CLOSED")
            ));
        }
    }
}

#[tokio::test]
async fn p2_actual_ws_write_reject_and_bounded_transient_terminal_budgets() {
    let f = Fixture::start().await;
    let g = f.upstream.grant().await.unwrap();
    let j = Arc::new(Journal::new("p2-ws-write".into(), ShadowInstrument::Imoexf));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let peer = tokio::spawn(async move {
        let (s, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(s).await.unwrap();
        while let Some(Ok(_)) = ws.next().await {}
    });
    let mut socket = connect(&endpoint(&f, format!("ws://{address}")), &g, &j, 46)
        .await
        .unwrap();
    socket.close(None).await.unwrap();
    let context = ws_diagnostics::Context::new(&j, &f.upstream, &g, 46);
    assert!(context
        .write(
            ws_diagnostics::Stage::WriteSubscribe,
            socket.send(Message::Text("private-provider".into()))
        )
        .await
        .is_err());
    assert_eq!(
        ws_evidence(&j)["details"]["ws_transport"]["stage"],
        "WRITE_SUBSCRIBE"
    );
    // The first rejection above is actual socket I/O. Inject repeated typed
    // connection-closed results only to exercise the log caps independently.
    for _ in 0..40 {
        let _ = context
            .write(ws_diagnostics::Stage::WritePing, async {
                Err(tokio_tungstenite::tungstenite::Error::ConnectionClosed)
            })
            .await;
    }
    assert_eq!(
        context.close(Some(
            tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode::Policy
        )),
        Error::Protocol
    );
    let lines = j.fixture_lines();
    let transient = lines
        .iter()
        .filter(|e| {
            e["event"] == "WS_TRANSPORT_REJECTED"
                && e["details"]["ws_transport"]["retryable"] == true
        })
        .count();
    let terminal = lines
        .iter()
        .filter(|e| {
            e["event"] == "WS_TRANSPORT_REJECTED"
                && e["details"]["ws_transport"]["retryable"] == false
        })
        .count();
    assert!(transient <= 16 && terminal <= 16);
    assert_eq!(
        ws_evidence(&j)["details"]["ws_transport"]["close_code"],
        1008
    );
    peer.abort();
    let _ = peer.await;
}

#[tokio::test]
async fn p2_actual_missing_pong_emits_typed_timeout_without_changing_heartbeat() {
    let f = Fixture::start().await;
    let g = f.upstream.grant().await.unwrap();
    let j = Arc::new(Journal::new("p2-ws-pong".into(), ShadowInstrument::Imoexf));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let peer = tokio::spawn(async move {
        let (s, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(s).await.unwrap();
        ws.send(Message::Text(
            r#"{"type":"EVENT","eventInfo":{"event":"HANDSHAKE_SUCCESS"}}"#.into(),
        ))
        .await
        .unwrap();
        let _ = ws.next().await;
        std::future::pending::<()>().await;
    });
    let socket = connect(&endpoint(&f, format!("ws://{address}")), &g, &j, 47)
        .await
        .unwrap();
    let (tx, _rx) = mpsc::channel(10);
    let task = tokio::spawn(pump(
        socket,
        g,
        ShadowInstrument::Imoexf,
        j.clone(),
        47,
        tx,
        Arc::new(AtomicBool::new(false)),
        f.upstream.clone(),
    ));
    event(&j, "SUBSCRIBE_SENT", 47).await;
    night::jump(16).await;
    event(&j, "HEARTBEAT", 47).await;
    night::jump(6).await;
    assert_eq!(task.await.unwrap(), Err(Error::Heartbeat));
    let e = ws_evidence(&j);
    assert_eq!(e["details"]["ws_transport"]["stage"], "PONG");
    assert_eq!(e["details"]["ws_transport"]["category"], "MISSING_PONG");
    peer.abort();
    let _ = peer.await;
}
