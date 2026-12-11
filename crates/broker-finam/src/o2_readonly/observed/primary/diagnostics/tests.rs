use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn request(raw: Vec<u8>) -> (reqwest::RequestBuilder, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut b = [0u8; 2048];
        let _ = s.read(&mut b).await.unwrap();
        let _ = s.write_all(&raw).await;
        let _ = s.shutdown().await;
    });
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    (client.get(format!("http://{address}/fixture")), task)
}
#[tokio::test]
async fn diagnosed_real_http_status_has_exact_closed_retry_allowlist() {
    for code in [
        200, 204, 206, 302, 400, 401, 403, 404, 408, 429, 500, 501, 502, 503, 504, 599,
    ] {
        let body = b"private-error-echo-never-log";
        let mut raw = format!(
            "HTTP/1.1 {code} fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(body);
        let (req, task) = request(raw).await;
        let mut meta = PrimaryGetMetadata::default();
        let attempts = AtomicU64::new(0);
        let result = complete_diagnosed(req, &attempts, 1024, &mut meta).await;
        task.await.unwrap();
        assert_eq!(attempts.load(Ordering::SeqCst), 1);
        assert_eq!(meta.http_status, Some(code));
        if code == 200 {
            assert_eq!(result.unwrap().as_bytes(), body);
            continue;
        }
        let e = result.unwrap_err();
        assert_eq!(e.reason, PrimaryGetReason::HttpStatus);
        assert_eq!(
            e.retryable(),
            matches!(code, 408 | 429 | 500 | 502 | 503 | 504)
        );
        assert_eq!(
            e.failure,
            if matches!(code, 401 | 403) {
                PrimaryGetFailure::Authentication
            } else if matches!(code, 408 | 429 | 500..=599) {
                PrimaryGetFailure::Unavailable
            } else {
                PrimaryGetFailure::Integrity
            }
        );
        let json = serde_json::to_string(&e).unwrap();
        assert!(json.len() < 650 && !json.contains("private-error-echo"));
        assert_eq!(e.metadata.response_sha256, None); // failure body deliberately not consumed
    }
}
#[tokio::test]
async fn diagnosed_real_body_truncation_limit_utf8_and_hash_remain_strict() {
    for (raw,reason,complete,bytes) in [
        (b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nx".to_vec(),PrimaryGetReason::BodyRead,false,1),
        (b"HTTP/1.1 200 OK\r\nContent-Length: 500\r\nConnection: close\r\n\r\nx".to_vec(),PrimaryGetReason::BodyLimit,false,0),
        (b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\n\xff".to_vec(),PrimaryGetReason::BodyDecode,true,1),
        (b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),PrimaryGetReason::BodyLength,true,0),
        (b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nabcde\r\n0\r\n\r\n".to_vec(),PrimaryGetReason::BodyLimit,false,5),
    ]{
        let (req,task)=request(raw).await;let mut meta=PrimaryGetMetadata::default();
        let e=complete_diagnosed(req,&AtomicU64::new(0),4,&mut meta).await.unwrap_err();task.await.unwrap();
        assert_eq!(e.reason,reason);assert_eq!(e.metadata.transport_complete,complete);
        assert_eq!(e.metadata.observed_body_bytes,bytes);assert!(!e.retryable());
        assert_eq!(e.metadata.response_sha256.is_some(),complete);
    }
}
#[tokio::test]
async fn diagnosed_deadline_retains_received_headers_and_never_calls_partial_body_complete() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut b = [0; 2048];
        s.read(&mut b).await.unwrap();
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nx")
            .await
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
    });
    let request = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .get(format!("http://{address}/fixture"));
    let mut meta = PrimaryGetMetadata::default();
    let attempts = AtomicU64::new(0);
    assert!(tokio::time::timeout(
        std::time::Duration::from_millis(100),
        complete_diagnosed(request, &attempts, 1024, &mut meta)
    )
    .await
    .is_err());
    let rejection = PrimaryGetRejection::new(
        PrimaryGetFailure::Timeout,
        PrimaryGetReason::Deadline,
        &meta,
    );
    assert_eq!(rejection.metadata.http_status, Some(200));
    assert_eq!(rejection.metadata.declared_body_bytes, Some(100));
    assert_eq!(rejection.metadata.observed_body_bytes, 1);
    assert!(!rejection.metadata.transport_complete);
    assert!(rejection.metadata.response_sha256.is_none());
    assert!(!rejection.retryable());
    let empty = PrimaryGetRejection::new(
        PrimaryGetFailure::Timeout,
        PrimaryGetReason::Deadline,
        &PrimaryGetMetadata::default(),
    );
    assert!(empty.retryable());
    task.abort();
    let _ = task.await;
}
#[test]
fn diagnosed_unknown_and_every_validation_reason_are_non_retryable() {
    for reason in [
        PrimaryGetReason::MissingToken,
        PrimaryGetReason::RequestPreflight,
        PrimaryGetReason::RequestParts,
        PrimaryGetReason::Route,
        PrimaryGetReason::Clock,
        PrimaryGetReason::UnknownTransport,
        PrimaryGetReason::BodyRead,
        PrimaryGetReason::BodyLimit,
        PrimaryGetReason::BodyLength,
        PrimaryGetReason::BodyDecode,
    ] {
        let e = PrimaryGetRejection::new(
            PrimaryGetFailure::Unknown,
            reason,
            &PrimaryGetMetadata::default(),
        );
        assert!(!e.retryable());
    }
}

#[tokio::test]
async fn safe_transport_diagnostics_distinguish_refused_tls_and_unknown_without_text() {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(2))
        .build()
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let e = client
        .get(format!("http://{address}/private-credential-sentinel"))
        .send()
        .await
        .unwrap_err();
    let r = PrimaryGetRejection::transport(e, false, &Default::default());
    assert!(r.retryable());
    assert_eq!(r.reason, PrimaryGetReason::Connect);
    assert!(r
        .metadata
        .transport
        .as_ref()
        .unwrap()
        .io
        .iter()
        .any(|e| e.kind == "ConnectionRefused"));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let peer = tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut b = [0; 4096];
        let _ = s.read(&mut b).await;
        let _ = s
            .write_all(b"not a TLS handshake private-credential-sentinel")
            .await;
    });
    let e = client
        .get(format!("https://{address}/private-credential-sentinel"))
        .send()
        .await
        .unwrap_err();
    peer.await.unwrap();
    let tls = PrimaryGetRejection::transport(e, false, &Default::default());
    assert!(!tls.retryable());
    assert_eq!(tls.reason, PrimaryGetReason::UnknownTransport);
    assert!(tls.metadata.transport.as_ref().unwrap().tls_error, "{:?}", tls.metadata);
    assert!(!tls.opaque_connect_without_response());
    let e = client
        .get("not a url private-credential-sentinel")
        .send()
        .await
        .unwrap_err();
    let unknown = PrimaryGetRejection::transport(e, false, &Default::default());
    assert!(!unknown.retryable());
    for r in [r, tls, unknown] {
        let json = serde_json::to_string(&r).unwrap();
        assert!(!json.contains("private-credential-sentinel"));
        assert!(json.len() < 1400);
        let t = r.metadata.transport.unwrap();
        assert!(t.io.len() <= 8 && t.source_depth <= 8);
    }
}

#[test]
fn opaque_connect_policy_does_not_demote_security_or_response_failures() {
    let mut m = PrimaryGetMetadata {
        transport: Some(TransportDiagnostic {
            is_timeout: false,
            is_connect: true,
            is_request: true,
            is_body: false,
            is_decode: false,
            tls_error: false,
            io: vec![IoDiagnostic { kind: "Other".into(), raw_os_error: None }],
            source_depth: 2,
            source_truncated: false,
        }),
        ..Default::default()
    };
    let check = |m: &PrimaryGetMetadata| {
        PrimaryGetRejection::new(PrimaryGetFailure::Unavailable, PrimaryGetReason::UnknownTransport, m)
            .opaque_connect_without_response()
    };
    assert!(check(&m));
    for edit in [
        |t: &mut TransportDiagnostic| t.tls_error = true,
        |t: &mut TransportDiagnostic| t.is_connect = false,
        |t: &mut TransportDiagnostic| t.is_request = false,
        |t: &mut TransportDiagnostic| t.is_body = true,
        |t: &mut TransportDiagnostic| t.is_decode = true,
        |t: &mut TransportDiagnostic| t.source_truncated = true,
        |t: &mut TransportDiagnostic| t.io[0].raw_os_error = Some(13),
        |t: &mut TransportDiagnostic| t.io.clear(),
    ] as [fn(&mut TransportDiagnostic); 8] {
        let mut rejected = m.clone();
        edit(rejected.transport.as_mut().unwrap());
        assert!(!check(&rejected));
    }
    let mut rejected = m.clone();
    rejected.http_status = Some(200);
    assert!(!check(&rejected));
    m.observed_body_bytes = 1;
    assert!(!check(&m));
}
