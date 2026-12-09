//! Deterministic sub-millisecond boundaries; no sleep, tolerance or retiming.
use super::*;
use crate::service::rest_resync::{self as diagnosed, Reason, SnapshotReason};
use broker_finam::sparse_m10::ClosedM1SnapshotError;

fn dt(value: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(value)
        .unwrap()
        .with_timezone(&Utc)
}
fn sample() -> (
    ClosedM1RequestPlan,
    ClosedM1SnapshotEvidenceV1,
    DateTime<Utc>,
) {
    let start = dt("2026-12-09T06:38:00Z");
    let end = dt("2026-12-09T06:39:00Z");
    let now = dt("2026-12-09T06:39:25.123900Z");
    let raw = json!({"symbol":"IMOEXF@RTSX","bars":[bar(start.timestamp_millis())]}).to_string();
    let plan = ClosedM1RequestPlan::new(start, end, vec![end]).unwrap();
    let e = ClosedM1SnapshotEvidenceV1 {
        policy: OBSERVED_M1_POLICY_V1.into(),
        start,
        end,
        parts: vec![ClosedM1RestPartV1 {
            method: "GET".into(),
            endpoint: "https://api.finam.ru/v1/instruments/IMOEXF@RTSX/bars".into(),
            symbol: "IMOEXF@RTSX".into(),
            timeframe: "TIME_FRAME_M1".into(),
            start,
            end,
            requested_at: dt("2026-12-09T06:39:25.123000Z"),
            received_at: dt("2026-12-09T06:39:25.123500Z"),
            status: 200,
            transport_complete: true,
            declared_body_bytes: Some(raw.len() as u64),
            response_sha256: crate::digest(raw.as_bytes()),
            raw_body: raw,
        }],
    };
    (plan, e, now)
}
fn admit(
    e: ClosedM1SnapshotEvidenceV1,
    plan: &ClosedM1RequestPlan,
    now: DateTime<Utc>,
) -> (Result<AdmittedClosedM1Snapshot>, Arc<Journal>) {
    let i = ShadowInstrument::Imoexf;
    let j = Arc::new(Journal::new("rest-precision".into(), i));
    let d = diagnosed::Diagnostic::snapshot(i, 1, 1, 1, plan, &e);
    (diagnosed::admit_at(i, e, plan, &j, d, now), j)
}

#[test]
fn same_millisecond_receipt_is_not_future_and_true_future_stays_closed() {
    let (plan, e, now) = sample();
    let original = e.clone();
    let (result, journal) = admit(e.clone(), &plan, now);
    assert!(result.is_ok());
    assert!(journal.fixture_lines().is_empty());
    assert_eq!(e, original); // collection evidence is never truncated or retimed
    assert!(admit(e.clone(), &plan, e.parts[0].received_at).0.is_ok());
    assert!(matches!(
        admit(
            e.clone(),
            &plan,
            e.parts[0].received_at - chrono::Duration::nanoseconds(1)
        )
        .0,
        Err(Error::Protocol)
    ));
    let rounded = DateTime::from_timestamp_millis(now.timestamp_millis()).unwrap();
    assert!(matches!(
        AdmittedClosedM1Snapshot::admit_for(ShadowInstrument::Imoexf, e.clone(), &plan, rounded),
        Err(ClosedM1SnapshotError::Freshness)
    ));
    let mut future = e.clone();
    future.parts[0].received_at = now + chrono::Duration::nanoseconds(1);
    let (result, journal) = admit(future, &plan, now);
    assert!(matches!(result, Err(Error::Protocol)));
    assert_eq!(
        journal.fixture_lines()[0]["details"]["rest_resync"]["reason"],
        serde_json::to_value(Reason::Snapshot(SnapshotReason::Freshness)).unwrap()
    );
    assert!(matches!(
        admit(e, &plan, now + chrono::Duration::days(1)).0,
        Err(Error::Protocol)
    ));
}

#[test]
fn same_millisecond_rejections_keep_identity_range_transport_body_bar_conflict_reasons() {
    let (plan, e, now) = sample();
    for (kind, expected) in [
        ("identity", SnapshotReason::Identity),
        ("range", SnapshotReason::Range),
        ("transport", SnapshotReason::Transport),
        ("body", SnapshotReason::Body),
        ("bar", SnapshotReason::Bar),
        ("conflict", SnapshotReason::Conflict),
    ] {
        let mut bad = e.clone();
        let p = &mut bad.parts[0];
        match kind {
            "identity" => p.symbol = "private-wrong-binding".into(),
            "range" => bad.start -= chrono::Duration::minutes(1),
            "transport" => p.transport_complete = false,
            "body" => p.response_sha256 = "0".repeat(64),
            "bar" | "conflict" => {
                let mut v: Value = serde_json::from_str(&p.raw_body).unwrap();
                if kind == "bar" {
                    v["bars"][0]["volume"]["value"] = "-1".into();
                } else {
                    let mut b = v["bars"][0].clone();
                    b["volume"]["value"] = "2".into();
                    v["bars"].as_array_mut().unwrap().push(b);
                }
                p.raw_body = v.to_string();
                p.declared_body_bytes = Some(p.raw_body.len() as u64);
                p.response_sha256 = crate::digest(p.raw_body.as_bytes());
            }
            _ => unreachable!(),
        }
        let (result, j) = admit(bad, &plan, now);
        assert!(matches!(result, Err(Error::Protocol)));
        let rows = j.fixture_lines();
        assert_eq!(rows.len(), 1);
        let d = &rows[0]["details"]["rest_resync"];
        assert_eq!(
            d["reason"],
            serde_json::to_value(Reason::Snapshot(expected)).unwrap()
        );
        assert_eq!(d["retryable"], false);
        assert!(!rows[0].to_string().contains("private-"));
    }
}

#[tokio::test]
#[ignore = "requires disposable local Redis; actual REST-resync caller"]
async fn actual_loopback_rest_resync_keeps_precise_receipts_and_historical_origin() {
    let f = Fixture::start().await;
    let i = ShadowInstrument::Imoexf;
    let c = config(
        std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap(),
        &format!("rest-precision-loopback-{}", std::process::id()),
    );
    let j = Arc::new(Journal::new(c.run_id.clone(), i));
    let p = Publisher::connect(&c.redis_url, &c.prefix(), i)
        .await
        .unwrap();
    let recovery = crate::recovery::Recovery::default();
    let subscription = crate::recovery::Recovery::default();
    let progress = AtomicBool::new(false);
    // The production resync function chooses the trusted time itself after its
    // actual HTTP fetch. No timestamp edits or sleeps are used to make it pass.
    tokio::time::timeout(
        Duration::from_secs(3),
        resync(
            &c,
            &f.upstream,
            &p,
            i,
            &j,
            1,
            (&progress, None, &recovery, &subscription),
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(j
        .fixture_lines()
        .iter()
        .any(|e| e["event"] == "RESYNC_COMPLETED"));
    assert!(!j
        .fixture_lines()
        .iter()
        .any(|e| e["event"] == "REST_RESYNC_REJECTED" || e["event"] == "READY"));
    let rows = p
        .known_range(f.state.cut - 180000, f.state.cut)
        .await
        .unwrap();
    assert!(!rows.is_empty());
    assert!(rows.iter().all(|r| r.source == Origin::RestRecovery));
    assert!(f.state.history_calls.load(Ordering::SeqCst) > 0);
}
