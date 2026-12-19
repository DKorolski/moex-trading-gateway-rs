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
pub(crate) fn raw(p: &Plan, label: i64, minutes: &[i64]) -> ClosedM1SnapshotEvidenceV1 {
    let rows = minutes
        .iter()
        .enumerate()
        .map(|(n, m)| {
            json!({"timestamp":text(label+m*60000),
        "open":{"value":if n==0{"2000"}else if matches!(p.instrument, ShadowInstrument::Riz6 | ShadowInstrument::Rih7){"2010"}else{"2005"}},"high":{"value":"2020"},"low":{"value":"1990"},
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
fn rih7_schedule_projection_passes_real_admission_but_is_not_eod() {
    let i = ShadowInstrument::Rih7;
    let mut s = snapshot(i);
    // Sanitized capture projection; this is not the original HTTP body.
    let captured = DateTime::from_timestamp_millis(1797686085776).unwrap();
    s.requested_at = captured;
    s.received_at = captured;
    let projection: Value =
        serde_json::from_str(include_str!("rih7-schedule-projection.json")).unwrap();
    rewrite(&mut s, projection.clone());
    let now = captured.timestamp_millis();
    let cal = calendar::Calendar::admit(s.clone(), i, now).unwrap();
    let mut plans = cal.days.keys().map(|d| cal.plan(*d).unwrap().unwrap());
    for (first, last, count) in [
        ("2026-12-19T06:50:00Z", "2026-12-19T15:50:00Z", 55),
        ("2026-12-20T06:50:00Z", "2026-12-20T15:50:00Z", 55),
        ("2026-12-21T03:50:00Z", "2026-12-21T20:40:00Z", 102),
    ] {
        let timestamp = |v: &str| DateTime::parse_from_rfc3339(v).unwrap().timestamp_millis();
        let p = plans.next().unwrap();
        assert_eq!(p.instrument, i);
        assert_eq!(p.labels.len(), count);
        assert_eq!(p.labels.first(), Some(&timestamp(first)));
        assert_eq!(p.labels.last(), Some(&timestamp(last)));
        assert!(Eod::build(p, vec![], now).is_err());
    }
    assert!(plans.next().is_none());
    assert!(calendar::Calendar::admit(s.clone(), i, now + 86400001).is_err());
    assert!(calendar::Calendar::admit(s.clone(), ShadowInstrument::Riz6, now).is_err());
    let mut foreign = projection;
    foreign["symbol"] = "RIZ6@RTSX".into();
    rewrite(&mut s, foreign);
    assert!(calendar::Calendar::admit(s, i, now).is_err());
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
fn auth_generation_does_not_change_the_canonical_ws_proof() {
    let coverage = Coverage {
        generation: 1,
        from_ms: 60_000,
        through_ms: 660_000,
        observed_at_ms: 661_001,
        auth_generation: 19,
    };
    let wire = serde_json::to_string(&coverage).unwrap();
    assert_eq!(
        wire,
        r#"{"generation":1,"from_ms":60000,"through_ms":660000,"observed_at_ms":661001}"#
    );
    let restored: Coverage = serde_json::from_str(&wire).unwrap();
    assert_eq!(restored.auth_generation, 0);
    assert!(restored.covers(60_000));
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
            auth_generation: 0,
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
        auth_generation: 0,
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
    assert_eq!(
        empty.compare_candidate_known(&known.m1).err(),
        Some(Error::CandidateInputsChanged)
    );
    let mut corrupt = known.m1.clone();
    corrupt[0].schema = "corrupt-retained".into();
    assert_eq!(
        empty.compare_candidate_known(&corrupt).err(),
        Some(Error::CanonicalIntegrity)
    );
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
fn pending_inventory_is_bounded_exact_and_released_only_after_advance() {
    let p = plan();
    let make = |label, rows: Vec<crate::publication::Record>| {
        let tokens = rows
            .iter()
            .map(|r| {
                (
                    r.id(),
                    r.values_hash().unwrap(),
                    serde_json::to_string(r).unwrap(),
                )
            })
            .collect();
        crate::publication::Inventory {
            start: label,
            end: label + 600000,
            rows,
            tokens,
        }
    };
    let two = make(p.labels[0], slot(&p, 0, &[1, 8]).m1);
    let one = make(p.labels[0], two.rows[..1].to_vec());
    let mut pending = PendingInventory::default();
    pending.observe(&p, p.labels[0], &one).unwrap();
    pending.observe(&p, p.labels[0], &two).unwrap();
    assert_eq!(pending.tokens.len(), 2);
    assert_eq!(
        pending.observe(&p, p.labels[0], &one).err(),
        Some(Error::CanonicalIntegrity)
    );
    // Valid values hashes are insufficient: exact payload replacement is fatal.
    let mut changed = two.rows.clone();
    changed[0].connection_generation += 1;
    changed[0].validate(p.instrument).unwrap();
    let replacement = make(p.labels[0], changed);
    assert_eq!(replacement.tokens[0].1, two.tokens[0].1);
    assert_ne!(replacement.tokens[0].2, two.tokens[0].2);
    assert_eq!(
        pending.observe(&p, p.labels[0], &replacement).err(),
        Some(Error::CanonicalIntegrity)
    );
    pending.observe(&p, p.labels[0], &two).unwrap(); // failed observation never lowered the bound
    let next = make(p.labels[1], slot(&p, 1, &[1]).m1);
    assert_eq!(
        pending.observe(&p, p.labels[1], &next).err(),
        Some(Error::CanonicalIntegrity)
    );
    pending.advance(&p, 0).unwrap();
    assert_eq!(pending.tokens.len(), 2);
    pending.advance(&p, 1).unwrap(); // caller has already verified the store frontier
    assert!(pending.tokens.is_empty() && pending.slot.is_none());
    pending.observe(&p, p.labels[1], &next).unwrap();
    assert_eq!(
        pending.advance(&p, 0).err(),
        Some(Error::CanonicalIntegrity)
    );
    let mut other_plan = p.clone();
    other_plan.admitted_at_ms += 1;
    assert_eq!(
        pending.advance(&other_plan, 1).err(),
        Some(Error::CanonicalIntegrity)
    );
    let mut max = PendingInventory::default();
    let ten = make(p.labels[0], slot(&p, 0, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]).m1);
    max.observe(&p, p.labels[0], &ten).unwrap();
    let mut eleven = ten.clone();
    eleven.tokens.push(eleven.tokens[0].clone());
    assert_eq!(
        max.observe(&p, p.labels[0], &eleven).err(),
        Some(Error::CanonicalIntegrity)
    );
    assert_eq!(max.tokens.len(), 10);
}

#[test]
#[ignore = "requires explicit original public snapshot, no provider or Redis"]
fn original_overnight_snapshot_still_passes_strict_rust_validation() {
    let path =
        std::env::var("FINAM_MD_ACCEPTED_SNAPSHOT").expect("explicit original public snapshot");
    let raw = std::fs::read(path).unwrap();
    assert_eq!(
        crate::digest(&raw),
        "c3ebda34ccb18e85be30137da889a732a4772e65d6a6d55fef3ec426aeae4dee"
    );
    let snapshot: Value = serde_json::from_slice(&raw).unwrap();
    let mut totals = [0; 3];
    for instrument in [
        ShadowInstrument::Imoexf,
        ShadowInstrument::Usdrubf,
        ShadowInstrument::Riz6,
    ] {
        let key = format!(
            "finam_md_v1:md-gateway-overnight-20261130-r1:{}",
            instrument.symbol().to_ascii_lowercase()
        );
        let decode = |kind: &str| {
            snapshot["streams"][format!("{key}:{kind}")]
                .as_array()
                .unwrap()
                .clone()
        };
        let sessions = decode("sessions")
            .iter()
            .map(|r| serde_json::from_str::<Session>(r[1]["payload"].as_str().unwrap()).unwrap())
            .collect::<Vec<_>>();
        let plans = sessions
            .iter()
            .filter_map(|s| {
                if let Session::Plan(p) = s {
                    Some((p.day_start_ms, p.clone()))
                } else {
                    None
                }
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        let mut slots = Vec::new();
        for row in decode("m10") {
            let s: Slot = serde_json::from_str(row[1]["payload"].as_str().unwrap()).unwrap();
            s.validate(&plans[&s.day_start_ms]).unwrap();
            assert_eq!(s.fingerprint().unwrap(), row[1]["values_sha256"]);
            slots.push(s);
            totals[1] += 1;
        }
        for row in decode("m1") {
            let record: crate::publication::Record =
                serde_json::from_str(row[1]["payload"].as_str().unwrap()).unwrap();
            record.validate(instrument).unwrap();
            assert_eq!(record.values_hash().unwrap(), row[1]["values_sha256"]);
            totals[0] += 1;
        }
        for session in sessions {
            match session {
                Session::Plan(p) => p.validate().unwrap(),
                Session::Eod(e) => {
                    e.validate().unwrap();
                    let rows = slots
                        .iter()
                        .filter(|s| s.day_start_ms == e.plan.day_start_ms)
                        .cloned()
                        .collect();
                    assert_eq!(
                        Eod::build(e.plan.clone(), rows, e.completed_at_ms).unwrap(),
                        e
                    );
                }
            }
            totals[2] += 1;
        }
    }
    assert_eq!(totals, [2756, 358, 9]);
    println!(
        "ORIGINAL_SNAPSHOT_STRICT_RUST_PASS m1=2756 m10=358 sessions=9 unchanged=true finam=false"
    );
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

fn mixed_plan() -> Plan {
    let mut s = snapshot(ShadowInstrument::Imoexf);
    let mut v: Value = serde_json::from_str(&s.raw_body).unwrap();
    v["sessions"] = json!([
        {"type":"CLOSED","interval":{"start_time":text(base()),"end_time":text(base()+30000)}},
        {"type":"OPENING_AUCTION","interval":{"start_time":text(base()+30000),"end_time":text(base()+60000)}},
        {"type":"CLEARING","interval":{"start_time":text(base()+60000),"end_time":text(base()+600000)}},
        {"type":"CORE_TRADING","interval":{"start_time":text(base()+600000),"end_time":text(base()+1200000)}}
    ]);
    rewrite(&mut s, v);
    calendar::Calendar::admit(s, ShadowInstrument::Imoexf, Utc::now().timestamp_millis())
        .unwrap()
        .plan(calendar::day_start(base()).unwrap())
        .unwrap()
        .unwrap()
}
#[test]
fn each_m1_requires_positive_calendar_intersection_for_rest_ws_and_eod() {
    let p = mixed_plan();
    let valid = slot(&p, 0, &[0]);
    assert!(valid.bar.is_some());
    for minute in [1, 5, 9] {
        assert_eq!(
            Slot::rest(
                &p,
                p.labels[0],
                raw(&p, p.labels[0], &[minute]),
                Utc::now().timestamp_millis()
            )
            .err(),
            Some(Error::Calendar)
        );
    }
    let mut rows = valid.m1.clone();
    for r in &mut rows {
        r.source = Origin::WsObserved;
        r.connection_generation = 9;
    }
    let coverage = Coverage {
        auth_generation: 0,
        generation: 9,
        from_ms: p.labels[0],
        through_ms: p.close_ms(),
        observed_at_ms: Utc::now().timestamp_millis(),
    };
    Slot::build(
        &p,
        p.labels[0],
        rows,
        Proof::Ws(coverage.clone()),
        Utc::now().timestamp_millis(),
    )
    .unwrap();
    // Valid against another calendar, so the only changed invariant is membership.
    let broad = plan();
    let mut bad = slot(&broad, 0, &[5]);
    bad.plan_sha256 = p.fingerprint().unwrap();
    assert_eq!(bad.validate(&p).err(), Some(Error::Calendar));
    for r in &mut bad.m1 {
        r.source = Origin::WsObserved;
        r.connection_generation = 9;
    }
    bad.proof = Proof::Ws(coverage);
    assert_eq!(bad.validate(&p).err(), Some(Error::Calendar));
    let mut bad = slot(&broad, 0, &[5]);
    bad.plan_sha256 = p.fingerprint().unwrap();
    assert_eq!(
        Eod::build(
            p.clone(),
            vec![bad, slot(&p, 1, &[0])],
            Utc::now().timestamp_millis()
        )
        .err(),
        Some(Error::Calendar)
    );
}
#[test]
fn same_m10_labels_do_not_hide_changed_allowed_minute_inventory() {
    let p = mixed_plan();
    let mut raw = p.calendar.clone();
    let mut v: Value = serde_json::from_str(&raw.raw_body).unwrap();
    v["sessions"][0]["interval"]["end_time"] = json!(text(base() + 60000));
    v["sessions"][1]["interval"] =
        json!({"start_time":text(base()+60000),"end_time":text(base()+120000)});
    v["sessions"][2]["interval"]["start_time"] = json!(text(base() + 120000));
    rewrite(&mut raw, v);
    let current =
        calendar::Calendar::admit(raw, p.instrument, Utc::now().timestamp_millis()).unwrap();
    assert_eq!(current.days[&p.day_start_ms], p.labels);
    assert_eq!(
        p.check_current(&current, Utc::now().timestamp_millis())
            .err(),
        Some(Error::Calendar)
    );
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn m10_atomic_inventory_cas_prevents_contradictory_commit() {
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap();
    let i = ShadowInstrument::Imoexf;
    let p = plan();
    let prefix = format!("finam_md_v1:r1-cas-fixture-{}", std::process::id());
    let db = Store::new(
        Publisher::connect(&url, &prefix, i).await.unwrap(),
        &prefix,
        i,
    );
    db.append_session(&Session::Plan(p.clone())).await.unwrap();
    let witness = db
        .source
        .inventory(p.labels[0], p.labels[0] + 600000)
        .await
        .unwrap();
    let empty = slot(&p, 0, &[]);
    let correct = slot(&p, 0, &[1]);
    // A second actual Redis connection publishes AFTER the checked inventory.
    let writer = Publisher::connect(&url, &prefix, i).await.unwrap();
    writer.publish(&correct.m1[0]).await.unwrap();
    assert_eq!(
        db.commit_slot(&empty, &p, witness).await.err(),
        Some(Error::InventoryChanged)
    );
    assert!(db.slot_tail().await.unwrap().is_none());
    assert_eq!(db.next_index(&p).await.unwrap(), 0);
    assert_eq!(
        db.append_slot(&empty, &p).await.err(),
        Some(Error::CanonicalIntegrity)
    );
    assert_eq!(
        db.append_slot(&correct, &p).await.unwrap(),
        Published::Appended
    );
    assert_eq!(
        db.append_slot(&correct, &p).await.unwrap(),
        Published::ExactDuplicate
    );
    assert!(db.day_slots(&p).await.is_err());
    println!("R1_INVENTORY_CAS_PASS two_connections=true changed_inventory_no_append=true unchanged_sparse=true duplicate=true finam=false");
}
#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn m10_reopen_checks_interior_and_checkpoint_before_extension() {
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap();
    let i = ShadowInstrument::Imoexf;
    let mut s = snapshot(i);
    let mut v: Value = serde_json::from_str(&s.raw_body).unwrap();
    v["sessions"][0]["interval"]["end_time"] = json!(text(base() + 2400000));
    rewrite(&mut s, v);
    let p = calendar::Calendar::admit(s, i, Utc::now().timestamp_millis())
        .unwrap()
        .plan(calendar::day_start(base()).unwrap())
        .unwrap()
        .unwrap();
    for case in 0..3 {
        let prefix = format!(
            "finam_md_v1:r1-prefix-fixture-{}-{case}",
            std::process::id()
        );
        let db = Store::new(
            Publisher::connect(&url, &prefix, i).await.unwrap(),
            &prefix,
            i,
        );
        db.append_session(&Session::Plan(p.clone())).await.unwrap();
        let mut slots = Vec::new();
        for n in 0..3 {
            let s = slot(&p, n, &[0]);
            db.append_slot(&s, &p).await.unwrap();
            slots.push(s);
        }
        drop(db);
        let mut c = redis::Client::open(url.as_str())
            .unwrap()
            .get_multiplexed_async_connection()
            .await
            .unwrap();
        let key = format!("{prefix}:imoexf:m10");
        if case == 0 {
            let _: usize = redis::cmd("XDEL")
                .arg(&key)
                .arg(format!("{}-0", p.labels[1]))
                .query_async(&mut c)
                .await
                .unwrap();
        } else if case == 1 {
            let mut changed = slots[1].clone();
            changed.checked_at = Utc::now();
            changed.checked_at_ms = changed.checked_at.timestamp_millis();
            changed.validate(&p).unwrap();
            let _: usize = redis::cmd("XDEL")
                .arg(&key)
                .arg(format!("{}-0", p.labels[1]))
                .query_async(&mut c)
                .await
                .unwrap();
            // Redis Streams cannot reinsert the interior ID. Rebuild only the disposable
            // test key, preserving an intact tail and all value hashes.
            let _: usize = redis::cmd("DEL")
                .arg(&key)
                .query_async(&mut c)
                .await
                .unwrap();
            for (n, s) in slots.iter().enumerate() {
                let s = if n == 1 { &changed } else { s };
                let _: String = redis::cmd("XADD")
                    .arg(&key)
                    .arg(format!("{}-0", s.open_ms))
                    .arg("values_sha256")
                    .arg(s.fingerprint().unwrap())
                    .arg("payload")
                    .arg(serde_json::to_string(s).unwrap())
                    .query_async(&mut c)
                    .await
                    .unwrap();
            }
        } else {
            let _: usize = redis::cmd("DEL")
                .arg(&key)
                .query_async(&mut c)
                .await
                .unwrap();
        }
        let reopened = Store::new(
            Publisher::connect(&url, &prefix, i).await.unwrap(),
            &prefix,
            i,
        );
        assert_eq!(
            reopened.next_index(&p).await.err(),
            Some(Error::CanonicalIntegrity)
        );
        assert_eq!(
            reopened.append_slot(&slot(&p, 3, &[0]), &p).await.err(),
            Some(Error::CanonicalIntegrity)
        );
        let rows: redis::streams::StreamRangeReply = redis::cmd("XRANGE")
            .arg(&key)
            .arg(format!("{}-0", p.labels[3]))
            .arg(format!("{}-0", p.labels[3]))
            .query_async(&mut c)
            .await
            .unwrap();
        assert!(rows.ids.is_empty(), "invalid prefix was extended");
    }
    println!("R1_PREFIX_PASS missing_interior=true changed_metadata=true missing_entire_prefix=true no_extension=true finam=false");
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn m10_script_write_failure_never_exposes_uncheckpointed_slot() {
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap();
    let i = ShadowInstrument::Imoexf;
    let p = plan();
    let prefix = format!("finam_md_v1:r1-acl-fixture-{}", std::process::id());
    let good = Store::new(
        Publisher::connect(&url, &prefix, i).await.unwrap(),
        &prefix,
        i,
    );
    good.append_session(&Session::Plan(p.clone()))
        .await
        .unwrap();
    let user = format!("r1-acl-fixture-{}", std::process::id());
    let mut c = good.source.connection();
    let _: String = redis::cmd("ACL")
        .arg("SETUSER")
        .arg(&user)
        .arg("on")
        .arg(">fixture-only-password")
        .arg("resetkeys")
        .arg(format!("~{prefix}:*"))
        .arg("+@all")
        .arg("-xadd")
        .query_async(&mut c)
        .await
        .unwrap();
    let mut scoped = reqwest::Url::parse(&url).unwrap();
    scoped.set_username(&user).unwrap();
    scoped.set_password(Some("fixture-only-password")).unwrap();
    let denied = Store::new(
        Publisher::connect(scoped.as_str(), &prefix, i)
            .await
            .unwrap(),
        &prefix,
        i,
    );
    assert!(denied.append_slot(&slot(&p, 0, &[1]), &p).await.is_err());
    assert!(good.slot_tail().await.unwrap().is_none());
    // Lua has isolation, not rollback of earlier successful writes. A checkpoint
    // intent without its final XADD must HOLD, never look like a fresh empty plan.
    assert_eq!(
        good.next_index(&p).await.err(),
        Some(Error::CanonicalIntegrity)
    );
    println!("R1_WRITE_FAILURE_PASS append_denied=true no_visible_m10=true checkpoint_incomplete_hold=true finam=false");
}
#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn m10_redis_restore_prefix_terminal_and_eod_cross_validation() {
    assert_m10_redis_restore_prefix_terminal_and_eod(ShadowInstrument::Imoexf).await;
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn rih7_redis_restore_prefix_terminal_and_eod_cross_validation() {
    assert_m10_redis_restore_prefix_terminal_and_eod(ShadowInstrument::Rih7).await;
}

async fn assert_m10_redis_restore_prefix_terminal_and_eod(i: ShadowInstrument) {
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").unwrap();
    let lane = i.symbol().to_ascii_lowercase();
    let prefix = format!(
        "finam_md_v1:m10-store-{lane}-fixture-{}",
        std::process::id()
    );
    let source = Publisher::connect(&url, &prefix, i).await.unwrap();
    let db = Store::new(source, &prefix, i);
    let p = calendar::Calendar::admit(snapshot(i), i, Utc::now().timestamp_millis())
        .unwrap()
        .plan(calendar::day_start(base()).unwrap())
        .unwrap()
        .unwrap();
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
        .arg(format!("{prefix}:{lane}:m10"))
        .arg(format!("{}-0", p.labels[0]))
        .query_async(&mut c)
        .await
        .unwrap();
    assert_eq!(db.session().await.err(), Some(Error::CanonicalIntegrity));
    println!("M10_STORE_FIXTURE_PASS restore_prefix=true empty_not_bar=true terminal_rest=true eod_cross_validation=true finam=false");
}
