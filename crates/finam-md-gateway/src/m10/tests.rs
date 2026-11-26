use super::*;
use crate::publication::Origin;
use broker_finam::{
    sparse_m10::{ClosedM1RestPartV1, ClosedM1SnapshotEvidenceV1, OBSERVED_M1_POLICY_V1},
    PrimaryScheduleSnapshotV1,
};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
fn text(t: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(t)
        .unwrap()
        .to_rfc3339()
}
fn base() -> i64 {
    calendar::day_start(Utc::now().timestamp_millis()).unwrap() - 86400000 + 36000000
}
fn snapshot(i: ShadowInstrument) -> PrimaryScheduleSnapshotV1 {
    let t = Utc::now();
    let raw=json!({"symbol":i.venue_symbol(),"sessions":[{"type":"CORE_TRADING","interval":{"start_time":text(base()),"end_time":text(base()+1800000)}}]}).to_string();
    PrimaryScheduleSnapshotV1 {
        endpoint: format!(
            "https://api.finam.ru/v1/assets/{}/schedule",
            i.venue_symbol()
        ),
        symbol: i.venue_symbol().into(),
        requested_at: t,
        received_at: t,
        status: 200,
        transport_complete: true,
        declared_body_bytes: Some(raw.len() as u64),
        response_sha256: crate::digest(raw.as_bytes()),
        raw_body: raw,
    }
}
fn plan() -> Plan {
    calendar::Calendar::admit(
        snapshot(ShadowInstrument::Imoexf),
        ShadowInstrument::Imoexf,
        Utc::now().timestamp_millis(),
    )
    .unwrap()
    .plan(calendar::day_start(base()).unwrap())
    .unwrap()
    .unwrap()
}
fn raw(p: &Plan, label: i64, minutes: &[i64]) -> ClosedM1SnapshotEvidenceV1 {
    let rows = minutes
        .iter()
        .enumerate()
        .map(|(n, m)| {
            json!({"timestamp":text(label+m*60000),
        "open":{"value":if n==0{"2000"}else{"2005"}},"high":{"value":"2020"},"low":{"value":"1990"},
        "close":{"value":if n==0{"2000"}else{"2010"}},"volume":{"value":if n==0{"3"}else{"7"}}})
        })
        .collect::<Vec<_>>();
    let body = json!({"symbol":p.instrument.venue_symbol(),"bars":rows}).to_string();
    let now = Utc::now();
    let start = DateTime::from_timestamp_millis(label).unwrap();
    let end = start + chrono::Duration::minutes(10);
    ClosedM1SnapshotEvidenceV1 {
        policy: OBSERVED_M1_POLICY_V1.into(),
        start,
        end,
        parts: vec![ClosedM1RestPartV1 {
            method: "GET".into(),
            endpoint: format!(
                "https://api.finam.ru/v1/instruments/{}/bars",
                p.instrument.venue_symbol()
            ),
            symbol: p.instrument.venue_symbol().into(),
            timeframe: "TIME_FRAME_M1".into(),
            start,
            end,
            requested_at: now,
            received_at: now,
            status: 200,
            transport_complete: true,
            declared_body_bytes: Some(body.len() as u64),
            response_sha256: crate::digest(body.as_bytes()),
            raw_body: body,
        }],
    }
}
fn slot(p: &Plan, n: usize, minutes: &[i64]) -> Slot {
    Slot::rest(
        p,
        p.labels[n],
        raw(p, p.labels[n], minutes),
        Utc::now().timestamp_millis(),
    )
    .unwrap()
}
fn rewrite(s: &mut PrimaryScheduleSnapshotV1, value: Value) {
    s.raw_body = value.to_string();
    s.declared_body_bytes = Some(s.raw_body.len() as u64);
    s.response_sha256 = crate::digest(s.raw_body.as_bytes());
}
#[test]
fn sparse_m10_preserves_nominal_boundaries_and_decimal_math() {
    let p = plan();
    let s = slot(&p, 0, &[1, 8]);
    let b = s.bar.as_ref().unwrap();
    assert_eq!(s.minute_bitmap, (1 << 1) | (1 << 8));
    assert_eq!(b.open_ts.timestamp_millis(), p.labels[0]);
    assert_eq!(b.close_ts.timestamp_millis(), p.labels[0] + 600000);
    assert_eq!(
        (
            b.open.to_string(),
            b.high.to_string(),
            b.low.to_string(),
            b.close.to_string(),
            b.volume.to_string()
        ),
        (
            "2000".into(),
            "2020".into(),
            "1990".into(),
            "2010".into(),
            "10".into()
        )
    );
    assert_eq!(s.m1.len(), 2);
    s.validate(&p).unwrap();
}
#[test]
fn empty_range_is_a_rest_accounting_slot_never_a_bar() {
    let p = plan();
    let s = slot(&p, 1, &[]);
    assert!(s.bar.is_none());
    assert_eq!(s.minute_bitmap, 0);
    assert!(Slot::build(
        &p,
        p.labels[1],
        vec![],
        Proof::Ws(Coverage {
            generation: 1,
            from_ms: p.labels[0],
            through_ms: p.close_ms(),
            observed_at_ms: Utc::now().timestamp_millis()
        }),
        Utc::now().timestamp_millis()
    )
    .is_err());
    let mut raw = raw(&p, p.labels[1], &[]);
    raw.parts[0].raw_body = json!({"symbol":p.instrument.venue_symbol()}).to_string();
    raw.parts[0].declared_body_bytes = Some(raw.parts[0].raw_body.len() as u64);
    raw.parts[0].response_sha256 = crate::digest(raw.parts[0].raw_body.as_bytes());
    assert!(Slot::rest(&p, p.labels[1], raw, Utc::now().timestamp_millis()).is_err());
}
#[test]
fn slot_rejects_corruption_clock_and_unclosed_interval() {
    let p = plan();
    let original = slot(&p, 0, &[1, 8]);
    for mode in 0..6 {
        let mut s = original.clone();
        match mode {
            0 => s.minute_bitmap = 1023,
            1 => s.m1.reverse(),
            2 => s.checked_at_ms = s.close_ms + 999,
            3 => s.bar.as_mut().unwrap().volume += rust_decimal::Decimal::ONE,
            4 => s.m1[0].received_at_ms += 1,
            _ => s.plan_sha256 = "0".repeat(64),
        }
        assert!(s.validate(&p).is_err(), "mode={mode}");
    }
}
#[test]
fn ws_proof_needs_full_generation_coverage_and_terminal_uses_rest() {
    let p = plan();
    let r = slot(&p, 0, &[1, 8]);
    let mut rows = r.m1.clone();
    for row in &mut rows {
        row.source = Origin::WsObserved;
        row.connection_generation = 7;
    }
    let coverage = Coverage {
        generation: 7,
        from_ms: p.labels[0],
        through_ms: p.close_ms(),
        observed_at_ms: Utc::now().timestamp_millis(),
    };
    let s = Slot::build(
        &p,
        p.labels[0],
        rows.clone(),
        Proof::Ws(coverage.clone()),
        Utc::now().timestamp_millis(),
    )
    .unwrap();
    assert_eq!(
        s.bar.unwrap().source_kind,
        broker_core::MarketDataSourceKind::LiveStream
    );
    let mut insufficient = coverage.clone();
    insufficient.from_ms += 60000;
    assert!(Slot::build(
        &p,
        p.labels[0],
        rows.clone(),
        Proof::Ws(insufficient),
        Utc::now().timestamp_millis()
    )
    .is_err());
    let mut wrong = coverage.clone();
    wrong.generation = 8;
    assert!(Slot::build(
        &p,
        p.labels[0],
        rows,
        Proof::Ws(wrong),
        Utc::now().timestamp_millis()
    )
    .is_err());
    let mut terminal = slot(&p, 2, &[1, 8]);
    terminal.proof = Proof::Ws(coverage);
    assert!(terminal.validate(&p).is_err());
}
#[test]
fn calendar_is_not_a_strategy_weekday_or_start_time_gate() {
    for i in [
        ShadowInstrument::Imoexf,
        ShadowInstrument::Usdrubf,
        ShadowInstrument::Riz6,
    ] {
        let s = snapshot(i);
        let c = calendar::Calendar::admit(s, i, Utc::now().timestamp_millis()).unwrap();
        let p = c
            .plan(calendar::day_start(base()).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(p.labels, vec![base(), base() + 600000, base() + 1200000]);
        p.validate().unwrap();
    }
}
#[test]
fn calendar_unknown_overlap_missing_and_modified_raw_are_refused() {
    for mode in 0..7 {
        let mut s = snapshot(ShadowInstrument::Imoexf);
        let mut v: Value = serde_json::from_str(&s.raw_body).unwrap();
        match mode {
            0 => v["sessions"][0]["type"] = json!("UNKNOWN_SESSION"),
            1 => v["symbol"] = json!("OTHER@RTSX"),
            2 => {
                v.as_object_mut().unwrap().remove("sessions");
            }
            3 => {
                let mut row = v["sessions"][0].clone();
                row["type"] = json!("CLOSED");
                v["sessions"].as_array_mut().unwrap().push(row);
            }
            4 => v["sessions"][0]["interval"]["end_time"] = json!(text(base() + 123000)),
            5 => s.received_at = Utc::now() + chrono::Duration::days(2),
            _ => s.response_sha256 = "0".repeat(64),
        }
        if mode < 5 {
            rewrite(&mut s, v);
        }
        assert!(
            calendar::Calendar::admit(s, ShadowInstrument::Imoexf, Utc::now().timestamp_millis())
                .is_err(),
            "mode={mode}"
        );
    }
}
#[test]
fn eod_requires_exact_inventory_and_distinguishes_empty_from_complete_bars() {
    let p = plan();
    let slots = vec![slot(&p, 0, &[1, 8]), slot(&p, 1, &[]), slot(&p, 2, &[9])];
    assert!(store::Eod::build(
        p.clone(),
        slots[..2].to_vec(),
        Utc::now().timestamp_millis()
    )
    .is_err());
    let e = store::Eod::build(p.clone(), slots, Utc::now().timestamp_millis()).unwrap();
    assert!(!e.complete_bars);
    assert_eq!(e.empty_labels, vec![p.labels[1]]);
    assert_eq!(e.slot_count, 3);
    e.validate().unwrap();
}
#[test]
fn mandatory_rest_cannot_erase_known_m1_and_price_revision_is_explicit() {
    let p = plan();
    let known = slot(&p, 0, &[1, 8]);
    let empty = slot(&p, 0, &[]);
    assert!(empty.compare_known(&known.m1).is_err());
    let mut r = raw(&p, p.labels[0], &[1, 8]);
    let mut v: Value = serde_json::from_str(&r.parts[0].raw_body).unwrap();
    v["bars"][0]["close"]["value"] = json!("2005");
    r.parts[0].raw_body = v.to_string();
    r.parts[0].declared_body_bytes = Some(r.parts[0].raw_body.len() as u64);
    r.parts[0].response_sha256 = crate::digest(r.parts[0].raw_body.as_bytes());
    let revised = Slot::rest(&p, p.labels[0], r, Utc::now().timestamp_millis()).unwrap();
    assert_eq!(revised.compare_known(&known.m1).unwrap(), 1);
}
#[test]
fn closed_day_has_no_fake_inventory_and_weekend_trading_is_not_filtered() {
    let i = ShadowInstrument::Imoexf;
    let mut s = snapshot(i);
    let mut v: Value = serde_json::from_str(&s.raw_body).unwrap();
    v["sessions"][0]["type"] = json!("CLOSED");
    rewrite(&mut s, v);
    assert!(
        calendar::Calendar::admit(s, i, Utc::now().timestamp_millis())
            .unwrap()
            .days
            .is_empty()
    );
    let mut s = snapshot(i);
    let mut v: Value = serde_json::from_str(&s.raw_body).unwrap();
    let sunday = chrono::NaiveDate::from_ymd_opt(2026, 11, 22)
        .unwrap()
        .and_hms_opt(7, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp_millis();
    v["sessions"][0]["interval"] =
        json!({"start_time":text(sunday),"end_time":text(sunday+1800000)});
    rewrite(&mut s, v);
    let cal = calendar::Calendar::admit(s, i, Utc::now().timestamp_millis()).unwrap();
    assert_eq!(cal.days[&calendar::day_start(sunday).unwrap()].len(), 3);
}

#[test]
fn historical_plan_can_resume_when_fresh_schedule_omits_yesterday() {
    let p = plan();
    let mut s = snapshot(p.instrument);
    let mut v: Value = serde_json::from_str(&s.raw_body).unwrap();
    v["sessions"][0]["interval"] =
        json!({"start_time":text(base()+86400000),"end_time":text(base()+86400000+1800000)});
    rewrite(&mut s, v);
    let current =
        calendar::Calendar::admit(s, p.instrument, Utc::now().timestamp_millis()).unwrap();
    p.check_current(&current, Utc::now().timestamp_millis())
        .unwrap();
    let mut changed = snapshot(p.instrument);
    let mut v: Value = serde_json::from_str(&changed.raw_body).unwrap();
    v["sessions"][0]["interval"]["end_time"] = json!(text(base() + 1200000));
    rewrite(&mut changed, v);
    let known_change =
        calendar::Calendar::admit(changed, p.instrument, Utc::now().timestamp_millis()).unwrap();
    assert!(p
        .check_current(&known_change, Utc::now().timestamp_millis())
        .is_err());
}
#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn m10_redis_restore_prefix_terminal_and_eod_cross_validation() {
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap();
    let i = ShadowInstrument::Imoexf;
    let prefix = format!("finam_md_v1:m10-store-fixture-{}", std::process::id());
    let source = Publisher::connect(&url, &prefix, i).await.unwrap();
    let db = Store::new(source, &prefix, i);
    let p = plan();
    db.append_session(&Session::Plan(p.clone())).await.unwrap();
    let first = slot(&p, 0, &[1, 8]);
    db.append_slot(&first, &p).await.unwrap();
    let changed = slot(&p, 0, &[2, 8]);
    assert_eq!(
        db.append_slot(&changed, &p).await.err(),
        Some(Error::CanonicalIntegrity)
    );
    drop(db);
    let source = Publisher::connect(&url, &prefix, i).await.unwrap();
    let db = Store::new(source, &prefix, i);
    assert_eq!(db.slot_tail().await.unwrap().unwrap(), first);
    assert_eq!(
        db.append_slot(&first, &p).await.unwrap(),
        Published::ExactDuplicate
    );
    assert!(db.day_slots(&p).await.is_err());
    db.append_slot(&slot(&p, 1, &[]), &p).await.unwrap();
    db.append_slot(&slot(&p, 2, &[9]), &p).await.unwrap();
    let eod = Eod::build(
        p.clone(),
        db.day_slots(&p).await.unwrap(),
        Utc::now().timestamp_millis(),
    )
    .unwrap();
    let mut forged = eod.clone();
    forged.slots_sha256 = "0".repeat(64);
    assert_eq!(
        db.append_session(&Session::Eod(forged)).await.err(),
        Some(Error::CanonicalIntegrity)
    );
    assert!(matches!(
        db.session().await.unwrap(),
        Some(Session::Plan(_))
    ));
    db.append_session(&Session::Eod(eod.clone())).await.unwrap();
    assert_eq!(db.session().await.unwrap(), Some(Session::Eod(eod)));
    let mut c = db.source.connection();
    let _: usize = redis::cmd("XDEL")
        .arg(format!("{prefix}:imoexf:m10"))
        .arg(format!("{}-0", p.labels[0]))
        .query_async(&mut c)
        .await
        .unwrap();
    assert_eq!(db.session().await.err(), Some(Error::CanonicalIntegrity));
    println!("M10_STORE_FIXTURE_PASS restore_prefix=true empty_not_bar=true terminal_rest=true eod_cross_validation=true finam=false");
}
