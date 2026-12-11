//! Locally supplied reviewer-accepted fixtures; no broker/SQLite/Redis runtime.
use chrono::{DateTime, Duration, NaiveDate};
use finam_shadow_consumer::{
    adapter::{Binding, DayExport, Entry},
    digest,
    standalone::{usd_profile, Riz6HistoricalDay, UsdrubfDay},
};
use finam_shadow_models::{usdrubf, DataOrigin};
use serde_json::{json, Value};
use std::{fs, path::PathBuf};

fn accepted() -> (Vec<Value>, Value) {
    let dir = PathBuf::from(std::env::var("FINAM_REFERENCE_PREP_FIXTURES").unwrap());
    let raw = fs::read(dir.join("CONTEXT_1796980457810.jsonl")).unwrap();
    let expected: Value =
        serde_json::from_slice(&fs::read(dir.join("EXPECTED_PROJECTION.json")).unwrap()).unwrap();
    assert_eq!(expected["input_sha256"], digest(&raw));
    let frames = raw
        .split(|c| *c == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_slice::<Value>(l).unwrap())
        .filter(|v| v["stage"] == "CANONICAL_DAY")
        .map(|v| v["data"].clone())
        .collect();
    (frames, expected)
}

fn wire(day: &Value) -> (Binding, DayExport) {
    // Live descriptor not exported. A fixture-only descriptor explicitly
    // bounds these real immutable Plan/slot/EOD bytes to disposable identity.
    let owner = Binding {
        dataset: "standalone-adapter-fixtures".into(),
        binding_sha256: "1".repeat(64),
        nonce: "e".repeat(64),
        descriptor_sha256: String::new(),
    };
    let d = json!({"schema":"finam.md.dataset.v1","dataset":owner.dataset,
        "binding":owner.binding_sha256,"nonce":owner.nonce})
    .to_string();
    let binding = Binding {
        descriptor_sha256: digest(d.as_bytes()),
        ..owner
    };
    let unpack = |r: &Value| {
        let fields = r[1].as_array().unwrap();
        let value = |name| {
            fields.chunks_exact(2).find(|kv| kv[0] == name).unwrap()[1]
                .as_str()
                .unwrap()
                .to_string()
        };
        Entry {
            id: r[0].as_str().unwrap().into(),
            values_sha256: value("values_sha256"),
            payload: value("payload"),
        }
    };
    let slots: Vec<_> = day["m10"].as_array().unwrap().iter().map(unpack).collect();
    let sessions: Vec<_> = day["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(unpack)
        .collect();
    let tail = slots.last().unwrap().clone();
    let mut chain = digest(b"finam.md.m10-prefix.v1");
    for row in &slots {
        chain = digest(
            &serde_json::to_vec(&(
                &chain,
                &row.id,
                &row.values_sha256,
                digest(row.payload.as_bytes()),
            ))
            .unwrap(),
        );
    }
    let frontier =
        json!({"plan":sessions[0].values_sha256,"count":slots.len(),"tail":tail.id,"chain":chain});
    let raw = DayExport {
        descriptor_payload: d,
        started: binding.nonce.clone(),
        sessions,
        slots,
        frontier: Some(frontier.to_string()),
        latest_m10_tail: Some(tail),
    };
    (binding, raw)
}

fn control(day: &Value) -> Vec<usdrubf::Bar> {
    day["expected_inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            let v = |n: usize| b["ohlcv"][n].as_str().unwrap().parse::<f64>().unwrap();
            usdrubf::Bar {
                ts_local: DateTime::from_timestamp_millis(b["open_ms"].as_i64().unwrap())
                    .unwrap()
                    .naive_utc()
                    + Duration::hours(3),
                open: v(0),
                high: v(1),
                low: v(2),
                close: v(3),
                volume: v(4),
            }
        })
        .collect()
}

fn trace(bars: &[usdrubf::Bar]) -> (Vec<Value>, Value) {
    let mut engine = usdrubf::Engine::new(usd_profile());
    let mut steps = Vec::new();
    engine
        .replay(bars, |step, e, b| {
            steps.push(json!([step, b.ts_local.to_string(), e]));
            Ok(())
        })
        .unwrap();
    (steps, serde_json::to_value(engine).unwrap())
}

#[test]
#[ignore = "requires exact accepted offline captures"]
fn usd_canonical_adapter_matches_independent_same_input_trace() {
    let (days, expected) = accepted();
    let (a, raw) = wire(&days[0]);
    let older = UsdrubfDay::from_sealed(&a, raw).unwrap();
    let (b, raw) = wire(&days[1]);
    let newer = UsdrubfDay::from_sealed(&b, raw).unwrap();
    let dates = [older.authority().day, newer.authority().day];
    let target = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
    assert!(UsdrubfDay::anchors(dates, target, &older, &newer).is_ok());
    assert!(UsdrubfDay::anchors([dates[0], target], target, &older, &newer).is_err());
    assert_eq!((older.bars().len(), newer.bars().len()), (101, 101));
    let mut actual = [older.bars(), newer.bars()].concat();
    let mut independent = [control(&expected["days"][0]), control(&expected["days"][1])].concat();
    // A separate synthetic third day allows the same frozen kernel to consume
    // both prior anchors. The synthetic rows are never admitted by the adapter.
    let mut third = control(&expected["days"][1]);
    for bar in &mut third {
        bar.ts_local += Duration::days(1);
    }
    actual.extend_from_slice(&third);
    independent.extend_from_slice(&third);
    let (observed, final_state) = trace(&actual);
    let (expected_trace, expected_final) = trace(&independent);
    assert!(observed.len() >= 606);
    assert_eq!(observed, expected_trace);
    assert_eq!(final_state, expected_final);
}

#[test]
#[ignore = "requires exact accepted offline captures"]
fn riz6_projection_preserves_labels_without_minting_receipts() {
    let (days, expected) = accepted();
    for idx in 2..4 {
        let (binding, raw) = wire(&days[idx]);
        let d = Riz6HistoricalDay::from_sealed(&binding, raw).unwrap();
        let rows = &expected["days"][idx]["expected_inputs"];
        assert_eq!(d.bars().len(), rows.as_array().unwrap().len());
        for (r, e) in d.bars().iter().zip(rows.as_array().unwrap()) {
            assert_eq!(r.symbol, "RIZ6");
            assert_eq!(r.close_time_utc * 1000, e["open_ms"].as_i64().unwrap());
            assert_eq!(r.origin, DataOrigin::History);
            assert_eq!(
                [r.o, r.h, r.l, r.close, r.v],
                std::array::from_fn(|i| e["ohlcv"][i].as_str().unwrap().parse::<f64>().unwrap())
            );
        }
    }
}

#[test]
#[ignore = "requires exact accepted offline captures"]
fn standalone_consumers_reject_foreign_unsealed_or_corrupt_input() {
    let (days, _) = accepted();
    let (b, usd) = wire(&days[0]);
    let (_, riz) = wire(&days[2]);
    assert!(UsdrubfDay::from_sealed(&b, riz).is_err());
    assert!(Riz6HistoricalDay::from_sealed(&b, usd.clone()).is_err());
    let mut changed = usd.clone();
    changed.sessions.pop().unwrap();
    assert!(UsdrubfDay::from_sealed(&b, changed).is_err());
    let mut changed = usd;
    changed.slots[2].values_sha256 = "0".repeat(64);
    assert!(UsdrubfDay::from_sealed(&b, changed).is_err());
}
