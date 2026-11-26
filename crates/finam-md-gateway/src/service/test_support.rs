//! Loopback-only HTTP/WS adapters. Entire module is cfg(test), no release route.
//! FINAM-shaped evidence here is synthetic, not a claim of broker collection.
use super::*;
use broker_finam::{
    sparse_m10::{ClosedM1RestPartV1, ClosedM1SnapshotEvidenceV1, OBSERVED_M1_POLICY_V1},
    AccessToken, TokenDetailsResponse,
};
use serde_json::{json, Value};
mod process;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Notify,
    task::{JoinHandle, JoinSet},
};

pub(super) struct Wire {
    http: reqwest::Client,
    http_origin: String,
    ws_origin: String,
}
impl Wire {
    pub(super) async fn schedule(
        &self,
        i: ShadowInstrument,
        token: &AccessToken,
    ) -> Result<broker_finam::PrimaryScheduleSnapshotV1> {
        let requested_at = Utc::now();
        let response = self
            .http
            .get(format!(
                "{}/v1/assets/{}/schedule",
                self.http_origin,
                i.venue_symbol()
            ))
            .bearer_auth(token.as_str())
            .send()
            .await
            .map_err(|_| Error::Read)?;
        if response.status() != 200 {
            return Err(Error::Calendar);
        }
        let declared_body_bytes = response.content_length();
        let raw_body = response.text().await.map_err(|_| Error::Calendar)?;
        let received_at = Utc::now();
        Ok(broker_finam::PrimaryScheduleSnapshotV1 {
            endpoint: format!(
                "https://api.finam.ru/v1/assets/{}/schedule",
                i.venue_symbol()
            ),
            symbol: i.venue_symbol().into(),
            requested_at,
            received_at,
            status: 200,
            transport_complete: true,
            declared_body_bytes,
            response_sha256: crate::digest(raw_body.as_bytes()),
            raw_body,
        })
    }
    pub(super) async fn issue(&self) -> Result<(AccessToken, TokenDetailsResponse)> {
        let response = self
            .http
            .post(format!("{}/v1/sessions", self.http_origin))
            .json(&json!({"secret":"dummy-fixture-not-a-real-key"}))
            .send()
            .await
            .map_err(|_| Error::AuthUnavailable)?;
        if response.status() != 200 {
            return Err(Error::AuthBinding);
        }
        let raw: Value = response.json().await.map_err(|_| Error::AuthBinding)?;
        let token = AccessToken::new(raw["token"].as_str().ok_or(Error::AuthBinding)?);
        let response = self
            .http
            .post(format!("{}/v1/sessions/details", self.http_origin))
            .json(&json!({"token":token.as_str()}))
            .send()
            .await
            .map_err(|_| Error::AuthUnavailable)?;
        if response.status() != 200 {
            return Err(Error::AuthBinding);
        }
        let details = response.json().await.map_err(|_| Error::AuthBinding)?;
        Ok((token, details))
    }
    pub(super) async fn history(
        &self,
        i: ShadowInstrument,
        token: &AccessToken,
        plan: &ClosedM1RequestPlan,
    ) -> Result<ClosedM1SnapshotEvidenceV1> {
        let requested_at = Utc::now();
        let response = self
            .http
            .get(format!(
                "{}/v1/instruments/{}/bars",
                self.http_origin,
                i.venue_symbol()
            ))
            .bearer_auth(token.as_str())
            .query(&[
                ("start", plan.start().timestamp_millis()),
                ("end", plan.end().timestamp_millis()),
            ])
            .send()
            .await
            .map_err(|_| Error::Read)?;
        if response.status() != 200 {
            return Err(Error::Protocol);
        }
        let declared_body_bytes = response.content_length();
        let raw_body = response.text().await.map_err(|_| Error::Protocol)?;
        let received_at = Utc::now();
        // Logical identity expected by the shared admission. Physical origin is
        // deliberately loopback; these DTOs are fixture evidence only.
        Ok(ClosedM1SnapshotEvidenceV1 {
            policy: OBSERVED_M1_POLICY_V1.into(),
            start: plan.start(),
            end: plan.end(),
            parts: vec![ClosedM1RestPartV1 {
                method: "GET".into(),
                endpoint: format!(
                    "https://api.finam.ru/v1/instruments/{}/bars",
                    i.venue_symbol()
                ),
                symbol: i.venue_symbol().into(),
                timeframe: "TIME_FRAME_M1".into(),
                start: plan.start(),
                end: plan.end(),
                requested_at,
                received_at,
                status: 200,
                transport_complete: true,
                declared_body_bytes,
                response_sha256: crate::digest(raw_body.as_bytes()),
                raw_body,
            }],
        })
    }
    pub(super) async fn connect(&self) -> Result<Socket> {
        tokio_tungstenite::connect_async(&self.ws_origin)
            .await
            .map(|x| x.0)
            .map_err(|_| Error::Connect)
    }
}

struct State {
    cut: i64,
    stage: AtomicUsize,
    auth_calls: AtomicUsize,
    history_calls: AtomicUsize,
    connections: AtomicUsize,
    live_peers: AtomicUsize,
    failures: AtomicUsize,
    http_mode: AtomicUsize,
    disconnect: Notify,
}
pub(super) struct Fixture {
    pub(super) upstream: Arc<Upstream>,
    state: Arc<State>,
    tasks: Vec<JoinHandle<()>>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}
impl Fixture {
    async fn start() -> Self {
        let http = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ws = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http_origin = format!("http://{}", http.local_addr().unwrap());
        let ws_origin = format!("ws://{}", ws.local_addr().unwrap());
        let state = Arc::new(State {
            cut: (Utc::now().timestamp_millis() - 1000).div_euclid(60000) * 60000,
            stage: AtomicUsize::new(0),
            auth_calls: AtomicUsize::new(0),
            history_calls: AtomicUsize::new(0),
            connections: AtomicUsize::new(0),
            live_peers: AtomicUsize::new(0),
            failures: AtomicUsize::new(0),
            http_mode: AtomicUsize::new(0),
            disconnect: Notify::new(),
        });
        let hstate = state.clone();
        let http_task = tokio::spawn(async move {
            let mut peers = JoinSet::new();
            loop {
                tokio::select! {
                    r=http.accept()=>{let (s,_)=r.unwrap();let st=hstate.clone();peers.spawn(async move {http_peer(s,st).await;});},
                r=peers.join_next(),if !peers.is_empty()=>{if matches!(r,Some(Err(_))){hstate.failures.fetch_add(1,Ordering::SeqCst);}},
                }
            }
        });
        let wstate = state.clone();
        let ws_task = tokio::spawn(async move {
            let mut peers = JoinSet::new();
            loop {
                tokio::select! {
                    r=ws.accept()=>{let (s,_)=r.unwrap();let st=wstate.clone();peers.spawn(async move{ws_peer(s,st).await;});},
                r=peers.join_next(),if !peers.is_empty()=>{if matches!(r,Some(Err(_))){wstate.failures.fetch_add(1,Ordering::SeqCst);}},
                }
            }
        });
        let wire = Arc::new(Wire {
            http: reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap(),
            http_origin,
            ws_origin,
        });
        let upstream = Arc::new(Upstream {
            auth: Auth::new(
                SecretToken::new("dummy-fixture-not-a-real-key"),
                "fixture-selected".into(),
            )
            .unwrap(),
            account: "fixture-selected".into(),
            wire: Some(wire),
        });
        Self {
            upstream,
            state,
            tasks: vec![http_task, ws_task],
        }
    }
}
fn bar(label: i64) -> Value {
    json!({"timestamp":DateTime::<Utc>::from_timestamp_millis(label).unwrap().to_rfc3339(),
        "open":{"value":"2000"},"high":{"value":"2005"},"low":{"value":"1995"},"close":{"value":"2000"},"volume":{"value":"1"}})
}
async fn http_peer(mut socket: TcpStream, state: Arc<State>) {
    let mut request = Vec::new();
    let (header_end, content_length) = loop {
        if let Some(p) = request.windows(4).position(|w| w == b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&request[..p]);
            let length = headers
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            break (p + 4, length);
        }
        assert!(request.len() < 8192);
        let mut b = [0; 2048];
        let n = socket.read(&mut b).await.unwrap();
        if n == 0 {
            return;
        }
        request.extend_from_slice(&b[..n]);
    };
    assert!(content_length <= 16384);
    while request.len() < header_end + content_length {
        let mut b = [0; 2048];
        let n = socket.read(&mut b).await.unwrap();
        if n == 0 {
            return;
        }
        request.extend_from_slice(&b[..n]);
    }
    let head = String::from_utf8_lossy(&request[..header_end]);
    let first = head.lines().next().unwrap();
    let parts: Vec<_> = first.split_whitespace().collect();
    let response = match (parts[0], parts[1]) {
        ("POST", "/v1/sessions") => {
            let body: Value =
                serde_json::from_slice(&request[header_end..header_end + content_length]).unwrap();
            assert_eq!(body["secret"], "dummy-fixture-not-a-real-key");
            let n = state.auth_calls.fetch_add(1, Ordering::SeqCst) + 1;
            if state.http_mode.load(Ordering::SeqCst) == 1 {
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
            json!({"token":format!("dummy-access-{n}")})
        }
        ("POST", "/v1/sessions/details") => {
            let n = state.auth_calls.load(Ordering::SeqCst);
            json!({"readonly":true,"account_ids":["fixture-other","fixture-selected"],
                "expires_at":DateTime::<Utc>::from_timestamp_millis(Utc::now().timestamp_millis()+900000+n as i64*1000).unwrap().to_rfc3339(),
                "md_permissions":[{"mic":"RTSX","delay_minutes":0,"quote_level":"QUOTE_LEVEL_DEPTH_OF_MARKET"}]})
        }
        ("GET", path) if path.starts_with("/v1/instruments/") => {
            assert!(head
                .to_ascii_lowercase()
                .contains("authorization: bearer dummy-access-"));
            state.history_calls.fetch_add(1, Ordering::SeqCst);
            if state.http_mode.load(Ordering::SeqCst) == 2 {
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
            let u = reqwest::Url::parse(&format!("http://fixture{path}")).unwrap();
            let mut start = 0;
            let mut end = 0;
            for (k, v) in u.query_pairs() {
                match k.as_ref() {
                    "start" => start = v.parse().unwrap(),
                    "end" => end = v.parse().unwrap(),
                    _ => panic!("unknown query"),
                }
            }
            let last = if state.stage.load(Ordering::SeqCst) == 0 {
                1
            } else {
                3
            };
            let mut rows: Vec<_> = (0..last)
                .map(|n| state.cut - 180000 + n * 60000)
                .filter(|t| *t >= start && *t < end)
                .map(bar)
                .collect();
            if state.http_mode.load(Ordering::SeqCst) == 4 {
                let base = crate::m10::calendar::day_start(Utc::now().timestamp_millis()).unwrap()
                    - 86400000
                    + 10 * 3600000;
                rows = [
                    base + 60000,
                    base + 8 * 60000,
                    base + 29 * 60000,
                    state.cut - 180000,
                    state.cut - 120000,
                    state.cut - 60000,
                ]
                .into_iter()
                .filter(|t| *t >= start && *t < end)
                .map(bar)
                .collect();
            }
            if state.http_mode.load(Ordering::SeqCst) == 6 {
                rows.clear();
            }
            if state.http_mode.load(Ordering::SeqCst) == 3 {
                json!({"symbol":"IMOEXF@RTSX"})
            } else {
                json!({"symbol":"IMOEXF@RTSX","bars":rows})
            }
        }
        ("GET", "/v1/assets/IMOEXF@RTSX/schedule") => {
            let base = crate::m10::calendar::day_start(Utc::now().timestamp_millis()).unwrap()
                - 86400000
                + 10 * 3600000;
            json!({"symbol":"IMOEXF@RTSX","sessions":[{"type":if state.http_mode.load(Ordering::SeqCst)==5{"UNKNOWN_SESSION"}else{"CORE_TRADING"},"interval":{
                "start_time":DateTime::<Utc>::from_timestamp_millis(base).unwrap().to_rfc3339(),
                "end_time":DateTime::<Utc>::from_timestamp_millis(base+1800000).unwrap().to_rfc3339(),
            }}]})
        }
        _ => panic!("unexpected fixture HTTP method/path"),
    };
    let body = serde_json::to_vec(&response).unwrap();
    let header=format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len());
    socket.write_all(header.as_bytes()).await.unwrap();
    socket.write_all(&body).await.unwrap();
    socket.shutdown().await.unwrap();
}
async fn ws_peer(socket: TcpStream, state: Arc<State>) {
    let mut ws = tokio_tungstenite::accept_async(socket).await.unwrap();
    let connection = state.connections.fetch_add(1, Ordering::SeqCst) + 1;
    state.live_peers.fetch_add(1, Ordering::SeqCst);
    struct Peer(Arc<State>);
    impl Drop for Peer {
        fn drop(&mut self) {
            self.0.live_peers.fetch_sub(1, Ordering::SeqCst);
        }
    }
    let _peer = Peer(state.clone());
    ws.send(Message::Text(
        r#"{"type":"EVENT","eventInfo":{"event":"HANDSHAKE_SUCCESS"}}"#.into(),
    ))
    .await
    .unwrap();
    let Some(Ok(Message::Text(raw))) = ws.next().await else {
        return;
    };
    let v: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(v["action"], "SUBSCRIBE");
    assert_eq!(v["type"], "BARS");
    assert_eq!(v["data"]["symbol"], "IMOEXF@RTSX");
    assert!(v["token"].as_str().unwrap().starts_with("dummy-access-"));
    let label = state.cut - if connection == 1 { 120000 } else { 60000 };
    ws.send(Message::Text(json!({"type":"DATA","subscriptionType":"BARS","subscriptionKey":format!("fixture-binding-{connection}"),
        "payload":{"symbol":"IMOEXF@RTSX","timeframe":"TIME_FRAME_M1","bars":[bar(label)]}}).to_string())).await.unwrap();
    loop {
        tokio::select! {
            _=state.disconnect.notified()=>{state.stage.store(1,Ordering::SeqCst);let _=ws.close(None).await;return},
            message=ws.next()=>match message {
                Some(Ok(Message::Ping(_)))if ws.flush().await.is_err()=>return,
                Some(Ok(Message::Close(_)))|None|Some(Err(_))=>return,
                _=>{},
            },
        }
    }
}

fn config(url: String, prefix: &str) -> Config {
    Config {
        schema_version: 1,
        run_id: prefix.into(),
        account_id: "fixture-selected".into(),
        secret_file: "/unused-fixture-only".into(),
        redis_url: url,
        instruments: vec![ShadowInstrument::Imoexf],
        run_for_seconds: 60,
        bootstrap_minutes: 5,
        m10: false,
    }
}
async fn wait_cursor(p: &Publisher, expected: i64) -> Record {
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if let Some(r) = p.checkpoint().await.unwrap() {
                if r.open_ms == expected {
                    return r;
                }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("driver cursor timeout")
}
async fn wait_closed(state: &State) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while state.live_peers.load(Ordering::SeqCst) != 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("WS pump not joined")
}
#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn driver_http_ws_redis_reconnect_resync_and_restart() {
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").expect("explicit disposable Redis");
    let fixture = Fixture::start().await;
    let c = Arc::new(config(
        url,
        &format!("driver-fixture-{}", std::process::id()),
    ));
    c.validate().unwrap();
    let i = ShadowInstrument::Imoexf;
    let publisher = Publisher::connect(&c.redis_url, &c.prefix(), i)
        .await
        .unwrap();
    assert!(publisher.checkpoint().await.unwrap().is_none());
    let j = Arc::new(Journal::new("fixture-driver-not-finam".into(), i));
    let (stop, rx) = watch::channel(false);
    let task = tokio::spawn(worker(
        c.clone(),
        fixture.upstream.clone(),
        i,
        j.clone(),
        stop.clone(),
        rx,
    ));
    let before = wait_cursor(&publisher, fixture.state.cut - 120000).await;
    assert_eq!(before.source, Origin::WsObserved);
    fixture.state.disconnect.notify_one();
    let after = wait_cursor(&publisher, fixture.state.cut - 60000).await;
    assert_eq!(after.source, Origin::RestRecovery);
    assert_eq!(after.connection_generation, 2);
    wait_ready(&j, 2, 0).await;
    let lines = j.fixture_lines();
    assert!(lines.iter().any(|v| v["event"] == "CHECKPOINT_LOADED"
        && v["connection_generation"] == 2
        && v["details"]["cursor_open_ms"] == before.open_ms));
    assert!(lines.iter().any(|v| v["event"] == "READY"
        && v["connection_generation"] == 2
        && v["details"]["fresh_bar_observed"] == false));
    // Same auth binding survives a new subscription; only one actual issuance.
    assert_eq!(fixture.state.auth_calls.load(Ordering::SeqCst), 1);
    assert!(fixture.state.history_calls.load(Ordering::SeqCst) >= 2);
    stop.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(3), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    wait_closed(&fixture.state).await;
    let stable = publisher.checkpoint().await.unwrap().unwrap();
    assert_eq!(stable, after);
    let stopped_sequence = j.fixture_lines().last().unwrap()["sequence"]
        .as_u64()
        .unwrap();
    // Fresh worker and Auth state, same Redis namespace. No test resets cursor.
    let wire = fixture.upstream.wire.clone();
    let restarted = Arc::new(Upstream {
        auth: Auth::new(
            SecretToken::new("dummy-fixture-not-a-real-key"),
            "fixture-selected".into(),
        )
        .unwrap(),
        account: "fixture-selected".into(),
        wire,
    });
    let (stop, rx) = watch::channel(false);
    let task = tokio::spawn(worker(c.clone(), restarted, i, j.clone(), stop.clone(), rx));
    wait_ready(&j, 1, stopped_sequence).await;
    stop.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(3), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    wait_closed(&fixture.state).await;
    assert_eq!(publisher.checkpoint().await.unwrap().unwrap(), stable);
    let mut redis = redis::Client::open(c.redis_url.as_str())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let len: usize = redis::cmd("XLEN")
        .arg(format!("{}:imoexf:m1", c.prefix()))
        .query_async(&mut redis)
        .await
        .unwrap();
    assert_eq!(len, 3, "restart/resync appended a duplicate");
    assert_eq!(fixture.state.failures.load(Ordering::SeqCst), 0);
    println!("DRIVER_FIXTURE_PASS http_auth_history=true ws_connections=3 reconnect_resync=true worker_restart=true joined_stop=true redis_rows=3 finam=false");
}

async fn wait_ready(j: &Journal, generation: u64, after_sequence: u64) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if j.fixture_lines().iter().any(|v| {
                v["event"] == "READY"
                    && v["connection_generation"] == generation
                    && v["sequence"].as_u64().unwrap() > after_sequence
            }) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("driver READY not observed");
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn driver_startup_stop_and_bad_history_never_claim_ready() {
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").expect("explicit disposable Redis");
    for mode in [1, 2, 3, 6] {
        let fixture = Fixture::start().await;
        fixture.state.http_mode.store(mode, Ordering::SeqCst);
        let c = Arc::new(config(
            url.clone(),
            &format!("driver-startup-fixture-{}-{mode}", std::process::id()),
        ));
        let p = Publisher::connect(&c.redis_url, &c.prefix(), ShadowInstrument::Imoexf)
            .await
            .unwrap();
        let original = if mode == 6 {
            let mut r = crate::publication::tests::record();
            r.open_ms = fixture.state.cut - 120000;
            r.close_ms = r.open_ms + 60000;
            let now = Utc::now().timestamp_millis();
            r.received_at_ms = now;
            r.finalized_at_ms = now;
            r.published_at_ms = now;
            p.publish(&r).await.unwrap();
            Some(r)
        } else {
            None
        };
        let j = Arc::new(Journal::new(
            "fixture-startup-stop-not-finam".into(),
            ShadowInstrument::Imoexf,
        ));
        let (stop, rx) = watch::channel(false);
        let task = tokio::spawn(worker(
            c,
            fixture.upstream.clone(),
            ShadowInstrument::Imoexf,
            j.clone(),
            stop.clone(),
            rx,
        ));
        tokio::time::timeout(Duration::from_secs(3), async {
            let counter = if mode == 1 {
                &fixture.state.auth_calls
            } else {
                &fixture.state.history_calls
            };
            while counter.load(Ordering::SeqCst) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        if mode < 3 {
            let began = Instant::now();
            stop.send(true).unwrap();
            tokio::time::timeout(Duration::from_secs(1), task)
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert!(began.elapsed() < Duration::from_secs(1));
            assert!(j.fixture_lines().iter().any(|v| v["event"] == "STOPPED"));
        } else {
            let result = tokio::time::timeout(Duration::from_secs(3), task)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                result.err(),
                Some(if mode == 6 {
                    Error::CanonicalIntegrity
                } else {
                    Error::Protocol
                })
            );
        }
        wait_closed(&fixture.state).await;
        assert!(!j.fixture_lines().iter().any(|v| v["event"] == "READY"));
        assert_eq!(
            p.checkpoint().await.unwrap(),
            original,
            "unadmitted data reached canonical Redis"
        );
        assert_eq!(fixture.state.failures.load(Ordering::SeqCst), 0);
    }
    println!("STARTUP_FIXTURE_PASS auth_stop_lt1s=true resync_stop_lt1s=true bad_history_hold_no_ready=true missing_known_m1_hold=true finam=false");
}
