//! Loopback-only HTTP/WS adapters. Entire module is cfg(test), no release route.
//! FINAM-shaped evidence here is synthetic, not a claim of broker collection.
use super::*;
use broker_finam::{
    sparse_m10::{ClosedM1RestPartV1, ClosedM1SnapshotEvidenceV1, OBSERVED_M1_POLICY_V1},
    AccessToken, TokenDetailsResponse,
};
use serde_json::{json, Value};
mod continuous;
mod continuous_r1;
mod night;
mod p2;
mod process;
mod resilience;
mod rest_precision;
mod rest_resync;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Notify,
    task::{JoinHandle, JoinSet},
};

pub(super) struct Wire {
    clock: crate::availability::Clock,
    http: reqwest::Client,
    http_origin: String,
    ws_origin: String,
    opaque_rest: Option<(reqwest::Client, Arc<AtomicUsize>)>,
}
struct OpaqueResolver;
impl reqwest::dns::Resolve for OpaqueResolver {
    fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
        // Deterministic connect-stage error; no DNS traffic and no claim that
        // the production symptom came from a resolver.
        Box::pin(async { Err(std::io::Error::other("fixture-private-do-not-log").into()) })
    }
}

#[tokio::test]
async fn md_opaque_connect_applies_to_schedule_and_m10_fetch_only() {
    use upstream_diagnostics::{fetch, readonly_fetch_error, Operation};

    let client = reqwest::Client::builder()
        .no_proxy()
        .dns_resolver(Arc::new(OpaqueResolver))
        .build()
        .unwrap();
    let error = client
        .get("http://fixture.invalid/")
        .send()
        .await
        .unwrap_err();
    let mut observed = PrimaryGetRejection::transport(error, false, &PrimaryGetMetadata::default());
    // Same typed signature as USDRUBF Schedule FETCH 17 Dec 13:51:25 MSK:
    // connect/request, Other/no errno, untruncated, not TLS, no HTTP or body.
    assert_eq!(observed.failure, PrimaryGetFailure::Unavailable);
    assert_eq!(observed.reason, PrimaryGetReason::UnknownTransport);
    assert!(observed.opaque_connect_without_response());
    assert!(!observed.retryable()); // Shared broker policy is unchanged.
    // Replay the three metadata fields that differ from the captured FETCH.
    observed.metadata.requested_at_ms = Some(1797504685968);
    observed.metadata.observed_at_ms = Some(1797504685973);
    observed.metadata.transport.as_mut().unwrap().source_depth = 2;
    assert!(observed.opaque_connect_without_response());

    for (operation, strict, range) in [
        (Operation::Schedule, Error::Calendar, None),
        (Operation::M10History, Error::Protocol, Some((1, 2))),
    ] {
        let journal = Journal::new("opaque-md-get".into(), ShadowInstrument::Usdrubf);
        let result = fetch(
            &journal,
            operation,
            600,
            340,
            range,
            observed.clone(),
            strict,
        );
        assert_eq!(result, Error::UpstreamUnavailable);
        assert!(crate::availability::waiting(result));
        let rows = journal.fixture_lines();
        let details = &rows[0]["details"]["upstream"];
        assert_eq!(details["stage"], "FETCH");
        assert_eq!(details["fetch_reason"], "UNKNOWN_TRANSPORT");
        assert_eq!(details["retryable"], true);
        assert!(!serde_json::to_string(&rows)
            .unwrap()
            .contains("fixture-private"));

        for mutate in [
            |r: &mut PrimaryGetRejection| r.failure = PrimaryGetFailure::Unknown,
            |r: &mut PrimaryGetRejection| r.metadata.http_status = Some(200),
            |r: &mut PrimaryGetRejection| r.metadata.declared_body_bytes = Some(0),
            |r: &mut PrimaryGetRejection| r.metadata.observed_body_bytes = 1,
            |r: &mut PrimaryGetRejection| r.metadata.transport_complete = true,
            |r: &mut PrimaryGetRejection| r.metadata.response_sha256 = Some("a".repeat(64)),
            |r: &mut PrimaryGetRejection| r.metadata.transport = None,
            |r: &mut PrimaryGetRejection| r.metadata.transport.as_mut().unwrap().is_connect = false,
            |r: &mut PrimaryGetRejection| r.metadata.transport.as_mut().unwrap().tls_error = true,
            |r: &mut PrimaryGetRejection| r.metadata.transport.as_mut().unwrap().is_body = true,
            |r: &mut PrimaryGetRejection| r.metadata.transport.as_mut().unwrap().is_decode = true,
            |r: &mut PrimaryGetRejection| {
                r.metadata.transport.as_mut().unwrap().source_truncated = true
            },
            |r: &mut PrimaryGetRejection| {
                r.metadata.transport.as_mut().unwrap().io[0].raw_os_error = Some(13)
            },
        ] as [fn(&mut PrimaryGetRejection); 13]
        {
            let mut unrelated = observed.clone();
            mutate(&mut unrelated);
            assert_eq!(readonly_fetch_error(&unrelated, strict), strict);
        }
    }
}

impl Wire {
    pub(super) fn rest_now(&self) -> DateTime<Utc> {
        self.clock.rest_now()
    }
    fn now(&self) -> DateTime<Utc> {
        DateTime::from_timestamp_millis(self.clock.now()).unwrap()
    }
    // Existing cfg(test) wire seam, now carrying the same safe typed fetch
    // result into the real production resync/worker/supervisor path.
    pub(super) async fn history_diagnosed(
        &self,
        i: ShadowInstrument,
        token: &AccessToken,
        plan: &ClosedM1RequestPlan,
        meta: &mut PrimaryGetMetadata,
    ) -> std::result::Result<ClosedM1SnapshotEvidenceV1, PrimaryGetRejection> {
        let requested_at = self.rest_now();
        *meta = PrimaryGetMetadata {
            requested_at_ms: Some(requested_at.timestamp_millis()),
            ..Default::default()
        };
        if let Some((client, enabled)) = &self.opaque_rest {
            if i == ShadowInstrument::Imoexf && enabled.load(Ordering::SeqCst) != 0 {
                let error = client
                    .get("http://fixture.invalid/")
                    .send()
                    .await
                    .unwrap_err();
                return Err(PrimaryGetRejection::transport(error, false, meta));
            }
        }
        let mut response = self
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
                ("resync", 1),
            ])
            .send()
            .await
            .map_err(|e| PrimaryGetRejection::transport(e, false, meta))?;
        meta.http_status = Some(response.status().as_u16());
        meta.declared_body_bytes = response.content_length();
        if let Some(e) = PrimaryGetRejection::http(response.status().as_u16(), meta) {
            return Err(e);
        }
        let mut raw = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| PrimaryGetRejection::transport(e, true, meta))?
        {
            meta.observed_body_bytes += chunk.len() as u64;
            if raw.len() + chunk.len() > broker_finam::sparse_m10::SNAPSHOT_MAX_BODY_BYTES {
                return Err(PrimaryGetRejection::new(
                    PrimaryGetFailure::Integrity,
                    PrimaryGetReason::BodyLimit,
                    meta,
                ));
            }
            raw.extend_from_slice(&chunk);
        }
        meta.transport_complete = true;
        meta.response_sha256 = Some(crate::digest(&raw));
        let raw_body = String::from_utf8(raw).map_err(|_| {
            PrimaryGetRejection::new(
                PrimaryGetFailure::Integrity,
                PrimaryGetReason::BodyDecode,
                meta,
            )
        })?;
        let received_at = self.rest_now();
        meta.observed_at_ms = Some(received_at.timestamp_millis());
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
                declared_body_bytes: meta.declared_body_bytes,
                response_sha256: meta.response_sha256.clone().unwrap(),
                raw_body,
            }],
        })
    }
    pub(super) async fn schedule(
        &self,
        i: ShadowInstrument,
        token: &AccessToken,
    ) -> Result<broker_finam::PrimaryScheduleSnapshotV1> {
        let requested_at = self.now();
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
            return Err(match response.status().as_u16() {
                408 | 429 | 500 | 502 | 503 | 504 => Error::UpstreamUnavailable,
                401 | 403 => Error::AuthBinding,
                _ => Error::Calendar,
            });
        }
        let declared_body_bytes = response.content_length();
        let raw_body = response.text().await.map_err(|_| Error::Calendar)?;
        let received_at = self.now();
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
            return Err(match response.status().as_u16() {
                408 | 429 | 500 | 502 | 503 | 504 => Error::AuthUnavailable,
                _ => Error::AuthBinding,
            });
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
            return Err(match response.status().as_u16() {
                408 | 429 | 500 | 502 | 503 | 504 => Error::AuthUnavailable,
                _ => Error::AuthBinding,
            });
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
        // M10 retained proof admission deliberately uses the real wall clock.
        // Keep its actual loopback collection times; the controlled source clock
        // changes session phase, never the canonical Slot validator.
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
            return Err(match response.status().as_u16() {
                408 | 429 | 500 | 502 | 503 | 504 => Error::UpstreamUnavailable,
                401 | 403 => Error::AuthBinding,
                _ => Error::Protocol,
            });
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
    pub(super) async fn connect(
        &self,
    ) -> std::result::Result<Socket, tokio_tungstenite::tungstenite::Error> {
        tokio_tungstenite::connect_async(&self.ws_origin)
            .await
            .map(|x| x.0)
    }
}

struct State {
    clock: crate::availability::Clock,
    night: night::Controls,
    cut: i64,
    stage: AtomicUsize,
    auth_calls: AtomicUsize,
    history_calls: AtomicUsize,
    connections: AtomicUsize,
    live_peers: AtomicUsize,
    failures: AtomicUsize,
    http_mode: AtomicUsize,
    ws_mode: AtomicUsize,
    resync_mode: AtomicUsize,
    opaque_connect: Arc<AtomicUsize>,
    imoexf_rest_attempts: AtomicUsize,
    disconnect: Notify,
    history_entered: Notify,
    history_release: Notify,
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
        Self::start_with_clock(crate::availability::Clock::default()).await
    }
    async fn start_with_clock(clock: crate::availability::Clock) -> Self {
        let http = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ws = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http_origin = format!("http://{}", http.local_addr().unwrap());
        let ws_origin = format!("ws://{}", ws.local_addr().unwrap());
        let state = Arc::new(State {
            cut: (clock.now() - 1000).div_euclid(60000) * 60000,
            clock: clock.clone(),
            night: Default::default(),
            stage: AtomicUsize::new(0),
            auth_calls: AtomicUsize::new(0),
            history_calls: AtomicUsize::new(0),
            connections: AtomicUsize::new(0),
            live_peers: AtomicUsize::new(0),
            failures: AtomicUsize::new(0),
            http_mode: AtomicUsize::new(0),
            ws_mode: AtomicUsize::new(0),
            resync_mode: AtomicUsize::new(0),
            opaque_connect: Arc::new(AtomicUsize::new(0)),
            imoexf_rest_attempts: AtomicUsize::new(0),
            disconnect: Notify::new(),
            history_entered: Notify::new(),
            history_release: Notify::new(),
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
            clock: clock.clone(),
            http: reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap(),
            http_origin,
            ws_origin,
            opaque_rest: Some((
                reqwest::Client::builder()
                    .no_proxy()
                    .dns_resolver(Arc::new(OpaqueResolver))
                    .build()
                    .unwrap(),
                state.opaque_connect.clone(),
            )),
        });
        let upstream = Arc::new(Upstream {
            calendars: Default::default(),
            auth: Auth::with_clock(
                SecretToken::new("dummy-fixture-not-a-real-key"),
                "fixture-selected".into(),
                clock,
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
    if state.night.enabled.load(Ordering::SeqCst) {
        state.night.requests.fetch_add(1, Ordering::SeqCst);
        let auth = parts[1].starts_with("/v1/sessions");
        let symbol = parts[1].split('/').nth(3).unwrap_or_default();
        let down = if auth {
            state.night.auth_down.load(Ordering::SeqCst)
        } else {
            state.night.unavailable(symbol)
        };
        if down {
            let raw = b"HTTP/1.1 503 fixture\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = socket.write_all(raw).await;
            return;
        }
        if parts[1].contains("/bars") && state.night.hang_history.load(Ordering::SeqCst) {
            state.history_entered.notify_one();
            state.history_release.notified().await;
        }
    }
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
            json!({"readonly":!state.night.invalid_auth.load(Ordering::SeqCst),"account_ids":["fixture-other","fixture-selected"],
                "expires_at":DateTime::<Utc>::from_timestamp_millis(state.clock.now()+900000+n as i64*1000).unwrap().to_rfc3339(),
                "md_permissions":[{"mic":"RTSX","delay_minutes":0,"quote_level":"QUOTE_LEVEL_DEPTH_OF_MARKET"}]})
        }
        ("GET", path) if path.starts_with("/v1/instruments/") => {
            assert!(head
                .to_ascii_lowercase()
                .contains("authorization: bearer dummy-access-"));
            state.history_calls.fetch_add(1, Ordering::SeqCst);
            let imoexf = path.starts_with("/v1/instruments/IMOEXF@RTSX/")
                || path.starts_with("/v1/instruments/IMOEXF%40RTSX/");
            let imoexf_resync = imoexf && path.contains("resync=1");
            if imoexf_resync {
                let n = state.imoexf_rest_attempts.fetch_add(1, Ordering::SeqCst);
                let mode = state.resync_mode.load(Ordering::SeqCst);
                let status = match mode {
                    100 if n == 0 => Some(503),
                    101 => Some(503),
                    104 => Some(501),
                    105 => Some(401),
                    110 => Some(499),
                    _ => None,
                };
                if let Some(code) = status {
                    let body = b"private-provider-body-do-not-log";
                    let header=format!("HTTP/1.1 {code} fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len());
                    let _ = socket.write_all(header.as_bytes()).await;
                    let _ = socket.write_all(body).await;
                    return;
                }
                if mode == 103 || mode == 106 || mode == 107 {
                    let body = b"private-invalid-json-do-not-log";
                    let declared = if mode == 106 || mode == 107 {
                        1000
                    } else {
                        body.len()
                    };
                    let header=format!("HTTP/1.1 200 OK\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n");
                    let _ = socket.write_all(header.as_bytes()).await;
                    let _ = socket.write_all(body).await;
                    if mode == 107 {
                        state.history_entered.notify_one();
                        state.history_release.notified().await;
                    }
                    return;
                }
            }
            if state.http_mode.load(Ordering::SeqCst) == 2 {
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
            if state.http_mode.load(Ordering::SeqCst) == 7 {
                state.history_entered.notify_one();
                state.history_release.notified().await;
            }
            let u = reqwest::Url::parse(&format!("http://fixture{path}")).unwrap();
            let mut start = 0;
            let mut end = 0;
            for (k, v) in u.query_pairs() {
                match k.as_ref() {
                    "start" => start = v.parse().unwrap(),
                    "end" => end = v.parse().unwrap(),
                    "resync" => {}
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
            if state.night.enabled.load(Ordering::SeqCst) {
                rows = (start
                    ..end.min((state.clock.now() - 1000).div_euclid(60000) * 60000 - 60000))
                    .step_by(60000)
                    .filter(|t| state.night.permits(*t))
                    .map(bar)
                    .collect();
                if state.night.empty_history.load(Ordering::SeqCst) {
                    rows.clear();
                }
                if state.night.bad_history.load(Ordering::SeqCst) && !rows.is_empty() {
                    rows[0]["close"]["value"] = "NaN".into();
                }
            }
            if matches!(state.http_mode.load(Ordering::SeqCst), 4 | 8) {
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
            if state.http_mode.load(Ordering::SeqCst) == 9 {
                let base = crate::m10::calendar::day_start(Utc::now().timestamp_millis()).unwrap()
                    - 86400000
                    + 10 * 3600000;
                rows = [base + 60000]
                    .into_iter()
                    .filter(|t| *t >= start && *t < end)
                    .map(bar)
                    .collect();
            }
            if state.http_mode.load(Ordering::SeqCst) == 6 {
                rows.clear();
            }
            if state.http_mode.load(Ordering::SeqCst) == 7 {
                rows.clear();
            }
            if u.path().split('/').nth(3) == Some("RIZ6@RTSX") {
                for row in &mut rows {
                    for (key, value) in [
                        ("open", "2000"),
                        ("high", "2020"),
                        ("low", "1990"),
                        ("close", "2010"),
                    ] {
                        row[key]["value"] = value.into();
                    }
                }
            }
            if imoexf_resync && state.resync_mode.load(Ordering::SeqCst) == 102 {
                json!({"symbol":"USDRUBF@RTSX","bars":rows})
            } else if imoexf_resync && state.resync_mode.load(Ordering::SeqCst) == 109 {
                json!({"symbol":"IMOEXF@RTSX","bars":[]})
            } else if state.http_mode.load(Ordering::SeqCst) == 3 {
                json!({"symbol":"IMOEXF@RTSX"})
            } else {
                json!({"symbol":u.path().split('/').nth(3).unwrap(),"bars":rows})
            }
        }
        ("GET", path) if path.starts_with("/v1/assets/") && path.ends_with("/schedule") => {
            if state.night.enabled.load(Ordering::SeqCst) {
                let mut value = state.night.schedule.lock().unwrap().clone().unwrap();
                value["symbol"] = path.split('/').nth(3).unwrap().into();
                let body = serde_json::to_vec(&value).unwrap();
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                socket.write_all(header.as_bytes()).await.unwrap();
                socket.write_all(&body).await.unwrap();
                return;
            }
            let base = crate::m10::calendar::day_start(state.clock.now()).unwrap() - 86400000
                + 10 * 3600000;
            let current = state.cut.div_euclid(600000) * 600000 - 600000;
            json!({"symbol":path.split('/').nth(3).unwrap(),"sessions":[{"type":if state.http_mode.load(Ordering::SeqCst)==5{"UNKNOWN_SESSION"}else{"CORE_TRADING"},"interval":{
                "start_time":DateTime::<Utc>::from_timestamp_millis(base).unwrap().to_rfc3339(),
                "end_time":DateTime::<Utc>::from_timestamp_millis(base+if state.http_mode.load(Ordering::SeqCst)==8{2400000}else{1800000}).unwrap().to_rfc3339(),
            }},{"type":"CORE_TRADING","interval":{"start_time":DateTime::<Utc>::from_timestamp_millis(current).unwrap().to_rfc3339(),"end_time":DateTime::<Utc>::from_timestamp_millis(current+7200000).unwrap().to_rfc3339()}}]})
        }
        _ => panic!("unexpected fixture HTTP method/path"),
    };
    let body = serde_json::to_vec(&response).unwrap();
    let header=format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len());
    socket.write_all(header.as_bytes()).await.unwrap();
    socket.write_all(&body).await.unwrap();
    socket.shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn m10_http_barrier_detects_m1_arriving_during_rest() {
    use crate::m10::{
        calendar::Calendar,
        store::{Session, Store},
    };
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap();
    let fixture = Fixture::start().await;
    fixture.state.http_mode.store(7, Ordering::SeqCst);
    let c = Arc::new(config(
        url.clone(),
        &format!("r1-http-fixture-{}", std::process::id()),
    ));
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
    let j = Arc::new(Journal::new("fixture-r1-rest-race-not-finam".into(), i));
    let (_coverage, rx) = watch::channel(None);
    let (stop_tx, stop) = watch::channel(false);
    let task = tokio::spawn(crate::m10::run(
        c.clone(),
        fixture.upstream.clone(),
        i,
        j.clone(),
        rx,
        stop,
    ));
    tokio::time::timeout(
        Duration::from_secs(3),
        fixture.state.history_entered.notified(),
    )
    .await
    .unwrap();
    let mut bar = crate::publication::tests::record().to_bar().unwrap();
    bar.open_ts = DateTime::<Utc>::from_timestamp_millis(p.labels[0] + 60000).unwrap();
    bar.close_ts = bar.open_ts + chrono::Duration::minutes(1);
    let now = Utc::now().timestamp_millis();
    let row = Record::from_bar(&bar, i, Origin::WsObserved, now, now, 1).unwrap();
    let writer = Publisher::connect(&url, &c.prefix(), i).await.unwrap();
    writer.publish(&row).await.unwrap();
    // An unrelated healthy lane makes progress while REST is still blocked.
    let peer = ShadowInstrument::Usdrubf;
    let mut other = row.clone();
    other.instrument = peer;
    let healthy = Publisher::connect(&url, &c.prefix(), peer).await.unwrap();
    healthy.publish(&other).await.unwrap();
    assert_eq!(healthy.checkpoint().await.unwrap(), Some(other));
    fixture.state.history_release.notify_one();
    resilience::wait_event(&j, "M10_RECOVERING").await;
    assert!(
        !task.is_finished(),
        "candidate divergence became a terminal HOLD"
    );
    assert!(db.slot_tail().await.unwrap().is_none());
    assert!(matches!(
        db.session().await.unwrap(),
        Some(Session::Plan(_))
    ));
    assert!(!j
        .fixture_lines()
        .iter()
        .any(|v| v["event"] == "M10_EMPTY_CONFIRMED" || v["event"] == "EOD_ACCOUNTED"));
    fixture.state.http_mode.store(9, Ordering::SeqCst);
    resilience::wait_event(&j, "M10_PUBLISHED").await;
    stop_tx.send(true).unwrap();
    task.await.unwrap().unwrap();
    assert_eq!(writer.checkpoint().await.unwrap(), Some(row));
    assert_eq!(db.slot_tail().await.unwrap().unwrap().open_ms, p.labels[0]);
    println!("CANDIDATE_HTTP_RACE_PASS rebuilt_after_rest=true no_false_empty=true prefix_immutable=true healthy_peer_progress=true finam=false");
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn refreshed_inventory_after_eod_is_explicit_conflict_without_rewrite() {
    use crate::m10::{
        calendar::Calendar,
        store::{Eod, Session, Store},
        Slot,
    };
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap();
    let fixture = Fixture::start().await;
    fixture.state.http_mode.store(4, Ordering::SeqCst);
    let c = Arc::new(config(
        url.clone(),
        &format!("r1-eod-fixture-{}", std::process::id()),
    ));
    let i = ShadowInstrument::Imoexf;
    let grant = fixture.upstream.grant().await.unwrap();
    let cal = Calendar::admit(
        fixture.upstream.schedule(i, &grant.token).await.unwrap(),
        i,
        Utc::now().timestamp_millis(),
    )
    .unwrap();
    let p = cal.plan(*cal.days.keys().next().unwrap()).unwrap().unwrap();
    let db = Store::new(
        Publisher::connect(&url, &c.prefix(), i).await.unwrap(),
        &c.prefix(),
        i,
    );
    db.append_session(&Session::Plan(p.clone())).await.unwrap();
    for &label in &p.labels {
        let start = DateTime::<Utc>::from_timestamp_millis(label).unwrap();
        let end = start + chrono::Duration::minutes(10);
        let request = ClosedM1RequestPlan::new(start, end, vec![end]).unwrap();
        let raw = fixture
            .upstream
            .history(i, &grant.token, &request)
            .await
            .unwrap();
        let slot = Slot::rest(&p, label, raw, Utc::now().timestamp_millis()).unwrap();
        db.append_slot(&slot, &p).await.unwrap();
    }
    let e = Eod::build(
        p.clone(),
        db.day_slots(&p).await.unwrap(),
        Utc::now().timestamp_millis(),
    )
    .unwrap();
    db.append_session(&Session::Eod(e.clone())).await.unwrap();
    fixture.state.http_mode.store(8, Ordering::SeqCst);
    let j = Arc::new(Journal::new("fixture-r1-eod-change-not-finam".into(), i));
    let (_tx, rx) = watch::channel(None);
    let (_stop, stop) = watch::channel(false);
    assert_eq!(
        crate::m10::run(c, fixture.upstream.clone(), i, j.clone(), rx, stop)
            .await
            .err(),
        Some(Error::Calendar)
    );
    assert!(j
        .fixture_lines()
        .iter()
        .any(|v| v["event"] == "EOD_INVENTORY_CONFLICT"));
    assert_eq!(db.session().await.unwrap(), Some(Session::Eod(e)));
    println!("R1_EOD_SCOPE_PASS changed_inventory_conflict=true old_eod_immutable=true no_new_day_credit=true finam=false");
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
    if state.night.no_handshake.load(Ordering::SeqCst) {
        while let Some(Ok(_)) = ws.next().await {}
        return;
    }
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
    let symbol = v["data"]["symbol"].as_str().unwrap();
    assert!(matches!(
        symbol,
        "IMOEXF@RTSX" | "USDRUBF@RTSX" | "RIZ6@RTSX"
    ));
    assert!(v["token"].as_str().unwrap().starts_with("dummy-access-"));
    let mode = state.ws_mode.load(Ordering::SeqCst);
    if connection == 1 && matches!(mode, 1..=3) || mode == 4 && symbol == "IMOEXF@RTSX" {
        match mode {
            1=>ws.send(Message::Text(json!({"type":"EVENT","eventInfo":{"event":"CONNECTION_CLOSED"}}).to_string())).await.unwrap(),
            3=>ws.send(Message::Binary(b"private-binary-do-not-log".to_vec())).await.unwrap(),
            _=>ws.send(Message::Text(json!({"type":"ERROR","errorInfo":{"message":"private-provider-echo-do-not-log","code":14}}).to_string())).await.unwrap(),
        }
        return;
    }
    if state.night.enabled.load(Ordering::SeqCst)
        && (state.night.unavailable(symbol) || state.night.control_only.load(Ordering::SeqCst))
    {
        let _ = ws
            .send(Message::Text(
                json!({"type":"EVENT","eventInfo":{"event":"CONNECTION_CLOSED"}}).to_string(),
            ))
            .await;
        return;
    }
    let label = if state.night.enabled.load(Ordering::SeqCst) {
        (state.clock.now() - 1000).div_euclid(60000) * 60000 - 60000
    } else {
        state.cut - if connection == 1 { 120000 } else { 60000 }
    };
    let mut candle = bar(label);
    if symbol == "RIZ6@RTSX" {
        for (key, value) in [
            ("open", "2000"),
            ("high", "2020"),
            ("low", "1990"),
            ("close", "2010"),
        ] {
            candle[key]["value"] = value.into();
        }
    }
    let rows = if state.night.enabled.load(Ordering::SeqCst)
        && (!state.night.permits(label) || state.night.suppress_data.load(Ordering::SeqCst))
    {
        Vec::new()
    } else {
        vec![candle]
    };
    if !rows.is_empty() {
        ws.send(Message::Text(json!({"type":"DATA","subscriptionType":"BARS","subscriptionKey":format!("fixture-binding-{connection}"),
        "payload":{"symbol":symbol,"timeframe":"TIME_FRAME_M1","bars":rows}}).to_string())).await.unwrap();
    }
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut last_sent = if state.night.suppress_data.load(Ordering::SeqCst) {
        label - 60000
    } else {
        label
    };
    loop {
        tokio::select! {
            _=tick.tick(),if state.night.enabled.load(Ordering::SeqCst)=>{
                let through=(state.clock.now()-1000).div_euclid(60000)*60000-60000;
                if through>last_sent && !state.night.suppress_data.load(Ordering::SeqCst) {
                    let rows:Vec<_>=((last_sent+60000)..=through).step_by(60000).filter(|t|state.night.permits(*t)).map(|t|{let mut b=bar(t);if symbol=="RIZ6@RTSX"{for (k,v) in [("open","2000"),("high","2020"),("low","1990"),("close","2010")]{b[k]["value"]=v.into();}}b}).collect();
                    let frame=json!({"type":"DATA","subscriptionType":"BARS","subscriptionKey":format!("fixture-binding-{connection}"),"payload":{"symbol":symbol,"timeframe":"TIME_FRAME_M1","bars":rows}});
                    if !frame["payload"]["bars"].as_array().unwrap().is_empty() && ws.send(Message::Text(frame.to_string())).await.is_err(){return}last_sent=through;
                }
            },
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
        run_for_seconds: Some(60),
        continuous: None,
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
        && v["details"]["fresh_bar_observed"] == true));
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
        calendars: Default::default(),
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
            r.candidate_at_ms = now;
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
