//! Actual gateway supervisor in separate cfg(test) processes, not publisher-only.
use super::*;
use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
};
pub(super) struct Process {
    child: Child,
    reader: Option<thread::JoinHandle<Vec<String>>>,
    rx: Receiver<Value>,
    pending: Vec<Value>,
}
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(t) = self.reader.take() {
            let _ = t.join();
        }
    }
}
impl Process {
    pub(super) fn start(c: &Config, wire: &Wire) -> Self {
        let mut child=Command::new(std::env::current_exe().unwrap())
            .args(["service::test_support::process::fixture_driver_process","--exact","--ignored","--nocapture"])
            .env("FINAM_MD_DRIVER_FIXTURE",json!({"redis":c.redis_url,"run":c.run_id,"http":wire.http_origin,"ws":wire.ws_origin,"m10":c.m10,"schema_version":c.schema_version,"continuous":c.continuous,"instruments":c.instruments}).to_string())
            .stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        let reader = thread::spawn(move || {
            let mut lines = Vec::new();
            for line in BufReader::new(stdout).lines() {
                let line = line.unwrap();
                if let Some(p) = line.find('{') {
                    if let Ok(v) = serde_json::from_str::<Value>(&line[p..]) {
                        if v["schema"] == "finam.md.lifecycle.v1" {
                            let _ = tx.send(v);
                        }
                    }
                }
                lines.push(line);
            }
            lines
        });
        Self {
            child,
            reader: Some(reader),
            rx,
            pending: Vec::new(),
        }
    }
    pub(super) async fn ready(&mut self) -> Value {
        self.event("READY").await
    }
    pub(super) async fn event(&mut self, event: &str) -> Value {
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                if let Some(n) = self.pending.iter().position(|v| v["event"] == event) {
                    return self.pending.remove(n);
                }
                while let Ok(v) = self.rx.try_recv() {
                    if v["event"] == event {
                        return v;
                    }
                    self.pending.push(v);
                }
                assert!(
                    self.child.try_wait().unwrap().is_none(),
                    "gateway fixture exited before READY"
                );
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|e| {
            panic!(
                "gateway fixture event {event} timeout: {e:?}; last transitions={:?}",
                self.pending
                    .iter()
                    .rev()
                    .take(32)
                    .map(|v| (
                        &v["instrument"],
                        &v["timeframe_seconds"],
                        &v["event"],
                        &v["details"]["reason"]
                    ))
                    .collect::<Vec<_>>()
            )
        })
    }
    pub(super) async fn finish(&mut self, signal: i32) -> (ExitStatus, Vec<Value>) {
        if signal != 0 {
            assert_eq!(unsafe { libc::kill(self.child.id() as i32, signal) }, 0);
        }
        let status = tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                if let Some(s) = self.child.try_wait().unwrap() {
                    return s;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("gateway process did not stop");
        let raw = self.reader.take().unwrap().join().unwrap();
        let mut events = Vec::new();
        for line in raw {
            if let Some(p) = line.find('{') {
                if let Ok(v) = serde_json::from_str::<Value>(&line[p..]) {
                    if v["schema"] == "finam.md.lifecycle.v1" {
                        assert!(
                            !line.contains("dummy-access-")
                                && !line.contains("dummy-fixture-not-a-real-key")
                                && !line.contains("fixture-binding-")
                        );
                        println!("CHILD_LIFECYCLE {v}");
                        events.push(v);
                    }
                }
            }
        }
        (status, events)
    }
}

#[tokio::test]
#[ignore = "parent-controlled fixture helper, not a standalone gate"]
async fn fixture_driver_process() {
    let v: Value =
        serde_json::from_str(&std::env::var("FINAM_MD_DRIVER_FIXTURE").expect("parent only"))
            .unwrap();
    let http = v["http"].as_str().unwrap().to_owned();
    let ws = v["ws"].as_str().unwrap().to_owned();
    for (raw, scheme) in [(&http, "http"), (&ws, "ws")] {
        let u = reqwest::Url::parse(raw).unwrap();
        assert_eq!(u.scheme(), scheme);
        assert_eq!(u.host_str(), Some("127.0.0.1"));
        assert!(u.port().is_some());
    }
    let mut c = config(
        v["redis"].as_str().unwrap().into(),
        v["run"].as_str().unwrap(),
    );
    c.m10 = v["m10"].as_bool().unwrap_or(false);
    if v["schema_version"] == 2 {
        c.schema_version = 2;
        c.run_for_seconds = None;
        c.continuous = Some(serde_json::from_value(v["continuous"].clone()).unwrap());
        c.instruments = serde_json::from_value(v["instruments"].clone()).unwrap();
    }
    assert!(
        c.run_id.starts_with("driver-process-fixture-")
            || c.run_id.starts_with("continuous-fixture-")
    );
    c.validate().unwrap();
    let upstream = Arc::new(Upstream {
        calendars: Default::default(),
        auth: Auth::new(
            SecretToken::new("dummy-fixture-not-a-real-key"),
            "fixture-selected".into(),
        )
        .unwrap(),
        account: "fixture-selected".into(),
        wire: Some(Arc::new(Wire {
            opaque_rest: None,
            clock: Default::default(),
            http: reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap(),
            http_origin: http,
            ws_origin: ws,
        })),
    });
    if let Err(e) = supervise(c, upstream).await {
        eprintln!(
            "{}",
            json!({"schema":"finam.md.exit.v1","status":"FAILED","reason":e,"orders":false})
        );
        std::process::exit(1);
    }
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn actual_gateway_sigkill_restart_and_sigterm_join() {
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").expect("explicit disposable Redis");
    let fixture = Fixture::start().await;
    let c = config(
        url,
        &format!("driver-process-fixture-{}", std::process::id()),
    );
    let p = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
        .await
        .unwrap();
    assert!(p.checkpoint().await.unwrap().is_none());
    let wire = fixture.upstream.wire.as_ref().unwrap();
    let mut first = Process::start(&c, wire);
    let first_pid = first.child.id();
    let first_ready = first.ready().await;
    let before = p.checkpoint().await.unwrap().unwrap();
    assert_eq!(first_ready["details"]["cursor_open_ms"], before.open_ms);
    assert_eq!(before.open_ms, fixture.state.cut - 120000);
    let (status, old_events) = first.finish(libc::SIGKILL).await;
    assert!(!status.success());
    assert!(
        !old_events.iter().any(|v| v["event"] == "STOPPED"),
        "SIGKILL incorrectly presented as graceful STOP"
    );
    wait_closed(&fixture.state).await;
    fixture.state.stage.store(1, Ordering::SeqCst);
    let mut second = Process::start(&c, wire);
    assert_ne!(first_pid, second.child.id());
    let ready = second.ready().await;
    assert_eq!(
        ready["details"]["cursor_open_ms"],
        fixture.state.cut - 60000
    );
    let (status, events) = second.finish(libc::SIGTERM).await;
    assert!(status.success(), "SIGTERM/join did not exit successfully");
    assert!(events
        .iter()
        .any(|v| v["event"] == "CHECKPOINT_LOADED"
            && v["details"]["cursor_open_ms"] == before.open_ms));
    assert!(events.iter().any(|v| v["event"] == "STOPPED"));
    wait_closed(&fixture.state).await;
    let mut conn = redis::Client::open(c.redis_url.as_str())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let rows: redis::streams::StreamRangeReply = redis::cmd("XRANGE")
        .arg(format!("{}:imoexf:m1", c.prefix()))
        .arg("-")
        .arg("+")
        .query_async(&mut conn)
        .await
        .unwrap();
    assert_eq!(rows.ids.len(), 3);
    let payload: String = redis::from_redis_value(&rows.ids[1].map["payload"]).unwrap();
    assert_eq!(
        serde_json::from_str::<Record>(&payload).unwrap(),
        before,
        "pre-crash prefix was rewritten"
    );
    assert_eq!(fixture.state.failures.load(Ordering::SeqCst), 0);
    println!("GATEWAY_PROCESS_FIXTURE_PASS different_pids=true SIGKILL=1 retained_prefix=true SIGTERM_join_exit0=true finam=false");
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn actual_gateway_m10_session_restart_and_eod() {
    use crate::m10::{
        calendar::Calendar,
        store::{Session, Store},
    };
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap();
    let fixture = Fixture::start().await;
    fixture.state.http_mode.store(4, Ordering::SeqCst);
    let mut c = config(
        url,
        &format!("driver-process-fixture-m10-{}", std::process::id()),
    );
    c.m10 = true;
    let i = ShadowInstrument::Imoexf;
    let grant = fixture.upstream.grant().await.unwrap();
    let wire = fixture.upstream.wire.as_ref().unwrap();
    let raw = wire.schedule(i, &grant.token).await.unwrap();
    let cal = Calendar::admit(raw, i, Utc::now().timestamp_millis()).unwrap();
    let day = *cal.days.keys().next().unwrap();
    let plan = cal.plan(day).unwrap().unwrap();
    let db = Store::new(
        Publisher::connect(&c.redis_url, &c.prefix(), i)
            .await
            .unwrap(),
        &c.prefix(),
        i,
    );
    db.append_session(&Session::Plan(plan.clone()))
        .await
        .unwrap();
    let mut first = Process::start(&c, wire);
    let pid = first.child.id();
    let first_event = first.event("M10_PUBLISHED").await;
    assert_eq!(first_event["timeframe_seconds"], 600);
    let prefix = db.slot_tail().await.unwrap().unwrap();
    assert_eq!(prefix.open_ms, plan.labels[0]);
    assert_eq!(prefix.m1.len(), 2);
    let (status, _) = first.finish(libc::SIGKILL).await;
    assert!(!status.success());
    wait_closed(&fixture.state).await;
    let mut second = Process::start(&c, wire);
    assert_ne!(pid, second.child.id());
    let eod_event = second.event("EOD_ACCOUNTED").await;
    assert_eq!(eod_event["details"]["rows"], 3);
    assert_eq!(eod_event["details"]["empty_slots"], 1);
    let (status, events) = second.finish(libc::SIGTERM).await;
    assert!(status.success());
    wait_closed(&fixture.state).await;
    assert!(events.iter().any(|v| v["event"] == "M10_EMPTY_CONFIRMED"));
    let Some(Session::Eod(eod)) = db.session().await.unwrap() else {
        panic!("no retained EOD")
    };
    assert!(!eod.complete_bars);
    assert_eq!(eod.empty_labels, vec![plan.labels[1]]);
    let slots = db.day_slots(&plan).await.unwrap();
    assert_eq!(slots[0], prefix);
    assert_eq!(slots[2].m1.len(), 1);
    assert!(matches!(slots[2].proof, crate::m10::Proof::Rest(_)));
    assert_eq!(fixture.state.failures.load(Ordering::SeqCst), 0);
    println!("M10_PROCESS_FIXTURE_PASS SIGKILL_restart=true immutable_prefix=true empty_not_bar=true terminal_rest=true eod_accounted=true complete_bars=false finam=false");
}
#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn m10_calendar_hold_does_not_stop_m1_reconnect() {
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap();
    let fixture = Fixture::start().await;
    let mut c = config(
        url,
        &format!("driver-process-fixture-cal-hold-{}", std::process::id()),
    );
    c.m10 = true;
    // Both M1 and M10 now require valid source Schedule. An invalid shared
    // Schedule cannot be used to claim a healthy M1. Isolate a genuine M10
    // Plan mismatch instead: current Schedule remains structurally valid.
    let i = ShadowInstrument::Imoexf;
    let g = fixture.upstream.grant().await.unwrap();
    let raw = fixture.upstream.schedule(i, &g.token).await.unwrap();
    let cal = crate::m10::calendar::Calendar::admit(raw, i, Utc::now().timestamp_millis()).unwrap();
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
    fixture.state.http_mode.store(8, Ordering::SeqCst);
    let wire = fixture.upstream.wire.as_ref().unwrap();
    let mut child = Process::start(&c, wire);
    let held = child.event("SOURCE_HOLD").await;
    assert_eq!(held["timeframe_seconds"], 600);
    assert_eq!(held["details"]["reason"], "CALENDAR");
    tokio::time::timeout(Duration::from_secs(5), async {
        while fixture.state.live_peers.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    fixture.state.disconnect.notify_one();
    child.event("TRANSPORT_LOST").await;
    let ready = loop {
        let ready = child.ready().await;
        if ready["connection_generation"] == 2 {
            break ready;
        }
    };
    assert_eq!(ready["connection_generation"], 2);
    let (status, events) = child.finish(libc::SIGTERM).await;
    assert!(
        !status.success(),
        "M10 failure must remain a partial/non-PASS result"
    );
    assert!(!events.iter().any(|v| v["event"] == "EOD_ACCOUNTED"));
    wait_closed(&fixture.state).await;
    println!("M10_ISOLATION_FIXTURE_PASS calendar_hold=true m1_reconnected_after_hold=true no_false_eod=true partial_exit_nonzero=true finam=false");
}
