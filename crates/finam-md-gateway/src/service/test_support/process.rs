//! Actual gateway supervisor in separate cfg(test) processes, not publisher-only.
use super::*;
use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
};
struct Process {
    child: Child,
    reader: Option<thread::JoinHandle<Vec<String>>>,
    rx: Receiver<Value>,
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
    fn start(c: &Config, wire: &Wire) -> Self {
        let mut child=Command::new(std::env::current_exe().unwrap())
            .args(["service::test_support::process::fixture_driver_process","--exact","--ignored","--nocapture"])
            .env("FINAM_MD_DRIVER_FIXTURE",json!({"redis":c.redis_url,"run":c.run_id,"http":wire.http_origin,"ws":wire.ws_origin}).to_string())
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
        }
    }
    async fn ready(&mut self) -> Value {
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                while let Ok(v) = self.rx.try_recv() {
                    if v["event"] == "READY" {
                        return v;
                    }
                }
                assert!(
                    self.child.try_wait().unwrap().is_none(),
                    "gateway fixture exited before READY"
                );
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("gateway process READY timeout")
    }
    async fn finish(&mut self, signal: i32) -> (ExitStatus, Vec<Value>) {
        assert_eq!(unsafe { libc::kill(self.child.id() as i32, signal) }, 0);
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
    let c = config(
        v["redis"].as_str().unwrap().into(),
        v["run"].as_str().unwrap(),
    );
    assert!(c.run_id.starts_with("driver-process-fixture-"));
    c.validate().unwrap();
    let upstream = Arc::new(Upstream {
        auth: Auth::new(
            SecretToken::new("dummy-fixture-not-a-real-key"),
            "fixture-selected".into(),
        )
        .unwrap(),
        account: "fixture-selected".into(),
        wire: Some(Arc::new(Wire {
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
    supervise(c, upstream).await.unwrap();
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
