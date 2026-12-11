//! Synthetic historical timestamps only; no FINAM, Redis or LIVE witness.
use crate::{
    adapter::*,
    contract::{
        calendar::Calendar,
        session::{Eod, Session},
        Slot,
    },
    digest,
    journal::{BindingError, Identity, Journal},
};
use broker_finam::{
    sparse_m10::{ClosedM1RestPartV1, ClosedM1SnapshotEvidenceV1, OBSERVED_M1_POLICY_V1},
    PrimaryScheduleSnapshotV1, ShadowInstrument,
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use finam_shadow_models::reference::PROFILE_SHA256;
use serde_json::json;
use std::{
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

#[path = "tests/redis.rs"]
mod redis_tests;
#[path = "tests/usd_reference.rs"]
mod usd_reference_tests;

#[test]
fn restart_requires_exact_context_and_preserves_accepted_eod() {
    for change in 0..3 {
        let dir = Directory::new();
        let id = identity(Profile::WeekdayOnly);
        let mut journal = Journal::create(&dir.state(), id.clone()).unwrap();
        journal.start().unwrap();
        let raw = export(target(), 3, false, None);
        journal
            .consume_export(raw.clone(), &expected(), &contexts())
            .unwrap();
        drop(journal);
        let mut reopened = Journal::open(&dir.state(), id.clone()).unwrap();
        reopened.start().unwrap();
        let mut deps = contexts();
        match change {
            0 => deps.clear(),
            1 => {
                let raw = export_prices(
                    date("2026-11-30"),
                    102,
                    true,
                    None,
                    Some(&vec!["100.5"; 102]),
                );
                deps[1] = VerifiedDay::validate(&id.binding, raw).unwrap();
            }
            _ => {
                let mut raw = export(date("2026-11-30"), 102, true, None);
                raw.sessions.truncate(1);
                deps[1] = VerifiedDay::validate(&id.binding, raw).unwrap();
            }
        }
        assert!(
            reopened.consume_export(raw, &expected(), &deps).is_err(),
            "change={change}"
        );
        drop(reopened);
        assert!(Journal::open(&dir.state(), id).is_err());
    }
}

#[test]
fn sealed_state_regression_and_checkpoint_context_tamper_never_resume() {
    for fault in 0..2 {
        let dir = Directory::new();
        let id = identity(Profile::WeekdayOnly);
        let mut journal = Journal::create(&dir.state(), id.clone()).unwrap();
        journal.start().unwrap();
        journal
            .consume_export(export(target(), 102, true, None), &expected(), &contexts())
            .unwrap();
        drop(journal);
        if fault == 0 {
            let mut j = Journal::open(&dir.state(), id.clone()).unwrap();
            j.start().unwrap();
            let mut raw = export(target(), 102, true, None);
            raw.sessions.truncate(1);
            assert!(j.consume_export(raw, &expected(), &contexts()).is_err());
            drop(j);
        } else {
            let db = rusqlite::Connection::open(dir.state()).unwrap();
            let raw: String = db
                .query_row("SELECT contexts FROM sessions", [], |r| r.get(0))
                .unwrap();
            let mut deps: serde_json::Value = serde_json::from_str(&raw).unwrap();
            deps[0]["canonical_sha256"] = json!("0".repeat(64));
            db.execute("UPDATE sessions SET contexts=?1", [deps.to_string()])
                .unwrap();
            drop(db);
        }
        assert!(Journal::open(&dir.state(), id).is_err());
    }
}

#[test]
fn calendar_extension_and_log_key_keep_accepted_past_immutable() {
    let dir = Directory::new();
    let id = identity(Profile::WeekdayOnly);
    let mut journal = Journal::create(&dir.state(), id).unwrap();
    journal.start().unwrap();
    let raw = export(target(), 3, false, None);
    journal
        .consume_export(raw.clone(), &expected(), &contexts())
        .unwrap();
    let before = journal.session_state(target()).unwrap();
    let mut extended = expected();
    extended.push(target() + Duration::days(1));
    assert_eq!(
        journal
            .consume_export(raw.clone(), &extended, &[])
            .unwrap()
            .committed,
        0
    );
    assert_eq!(before, journal.session_state(target()).unwrap());
    let key = crate::runtime::status_key(
        &json!({"readiness":"REFERENCE_CAUGHT_UP_TO_RETAINED","polled_at_ms":1,"source_last_close_ms":42}),
    );
    for at in 2..102 {
        assert_eq!(
            key,
            crate::runtime::status_key(
                &json!({"readiness":"REFERENCE_CAUGHT_UP_TO_RETAINED","polled_at_ms":at,"source_last_close_ms":42})
            )
        );
    }
    extended.remove(0);
    assert!(journal.consume_export(raw, &extended, &[]).is_err());
}

#[test]
#[ignore = "synthetic payload helper for isolated native service qualification only"]
fn consumer_native_service_fixture() {
    let path = std::env::var("FINAM_CONSUMER_NATIVE_FIXTURE").expect("owned output path");
    assert!(std::path::Path::new(&path).is_absolute());
    let days: Vec<_> = expected()
        .into_iter()
        .map(|d| export(d, 102, true, None))
        .collect();
    let body = json!({"synthetic":true,"identity":identity(Profile::WeekdayOnly),
        "expected_sessions":expected(),"first_model_day":target(),"days":days,
        "live_credit":false,"orders":false});
    std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .and_then(|mut f| {
            use std::io::Write;
            f.write_all(&serde_json::to_vec(&body).unwrap())
        })
        .unwrap();
}

#[test]
fn selected_warmup_cannot_rebind_after_cached_authority_check() {
    let dir = Directory::new();
    let id = identity(Profile::WeekdayOnly);
    let mut j = Journal::create(&dir.state(), id.clone()).unwrap();
    j.start().unwrap();
    let mut deps = contexts();
    let raw = export(target(), 102, true, None);
    j.consume_export(raw.clone(), &expected(), &deps).unwrap();
    deps.push(VerifiedDay::validate(&id.binding, raw).unwrap());
    j.accept_authorities(&deps, 17).unwrap();
    assert!(!j.authority_check_due(17));
    let before = j.session_state(target()).unwrap();
    let next = target() + Duration::days(1);
    let mut calendar = expected();
    calendar.push(next);
    deps[1] = VerifiedDay::validate(
        &id.binding,
        export_prices(
            date("2026-11-30"),
            102,
            true,
            None,
            Some(&vec!["100.5"; 102]),
        ),
    )
    .unwrap();
    assert!(j
        .consume_export(export(next, 2, false, None), &calendar, &deps)
        .is_err());
    assert!(!j.contains_day(next).unwrap());
    assert_eq!(j.session_state(target()).unwrap(), before);
    drop(j);
    assert!(Journal::open(&dir.state(), id).is_err());
}

#[test]
fn multi_session_checkpoint_replay_capacity_and_poll_cost_are_measured() {
    let dates: Vec<_> = [
        "2026-10-12",
        "2026-10-13",
        "2026-10-14",
        "2026-10-15",
        "2026-10-16",
        "2026-10-19",
        "2026-10-20",
        "2026-10-21",
        "2026-10-22",
        "2026-10-23",
        "2026-10-26",
        "2026-10-27",
        "2026-10-28",
        "2026-10-29",
    ]
    .iter()
    .map(|s| date(s))
    .collect();
    let id = identity(Profile::WeekdayOnly);
    let dir = Directory::new();
    let mut j = Journal::create(&dir.state(), id.clone()).unwrap();
    j.start().unwrap();
    let mut deps: Vec<_> = dates[..2]
        .iter()
        .map(|d| VerifiedDay::validate(&id.binding, export(*d, 102, true, None)).unwrap())
        .collect();
    for d in &dates[2..] {
        let raw = export(*d, 102, true, None);
        j.consume_export(raw.clone(), &dates, &deps).unwrap();
        deps.push(VerifiedDay::validate(&id.binding, raw).unwrap());
    }
    drop(j);
    let started = std::time::Instant::now();
    let mut j = Journal::open(&dir.state(), id).unwrap();
    j.start().unwrap();
    let reopen_ms = started.elapsed().as_secs_f64() * 1000.;
    j.accept_authorities(&deps, 0).unwrap();
    let mut times = vec![];
    for _ in 0..10 {
        let started = std::time::Instant::now();
        assert_eq!(
            j.consume_export(export(*dates.last().unwrap(), 102, true, None), &dates, &[])
                .unwrap()
                .committed,
            0
        );
        times.push(started.elapsed().as_secs_f64() * 1000.);
    }
    times.sort_by(f64::total_cmp);
    let bytes = std::fs::metadata(dir.state()).unwrap().len();
    assert!(bytes < 16 * 1024 * 1024);
    println!(
        "R2_CONSUMER_COST {}",
        json!({"scope":"SYNTHETIC_NOT_DEPLOYMENT_LIMITS","sessions":12,"warmup_sessions":2,"model_steps":1212,"sqlite_bytes":bytes,"reopen_and_start_ms":reopen_ms,"ten_same_day_polls_p50_ms":times[5],"ten_same_day_polls_max_ms":times[9],"historical_checkpoint_replay_each_poll":false,"retention_trim":false})
    );
}

/// Independent old frozen-context/NumericalSession path on exactly the projected
/// rows. Fixture clocks remain synthetic; no production LIVE evidence is made.
fn legacy_numerical_oracle(raw: &DayExport) -> serde_json::Value {
    legacy_numerical_trace(raw).pop().unwrap()
}
fn legacy_numerical_trace(raw: &DayExport) -> Vec<serde_json::Value> {
    use finam_shadow_models::{
        context::{self, Barrier, Receipt, Store},
        session::{Config, NumericalSession},
        BarEvent, DataOrigin,
    };
    let profile: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../finam-shadow-models/profiles/imoexf.json"
    ))
    .unwrap();
    let config: Config = serde_json::from_value(profile["config"].clone()).unwrap();
    let id = context::Identity {
        profile: context::Profile::ImoexfReaction07,
        symbol: "IMOEXF".into(),
        model_config_sha256: config.fingerprint().unwrap(),
        receipt_stream: "explicit-synthetic-comparison".into(),
        policy: context::Policy::WeekdayOnly,
        excluded_dates: Default::default(),
    };
    let mut store = Store::new(id.clone()).unwrap();
    let mut sequence = 0;
    for day in contexts() {
        for i in 1..day.len() {
            if let finam_shadow_models::reference::Input::Bar { bar } = day.model_input(i).unwrap()
            {
                sequence += 1;
                let ts = (bar.ts_local - Duration::hours(3)).and_utc().timestamp();
                let event = BarEvent {
                    symbol: "IMOEXF".into(),
                    close_time_utc: ts,
                    o: bar.open,
                    h: bar.high,
                    l: bar.low,
                    close: bar.close,
                    v: bar.volume,
                    origin: DataOrigin::History,
                };
                store
                    .ingest(
                        Receipt {
                            sequence,
                            source_id: format!("synthetic-context-{sequence}"),
                            bar: event,
                            received_at_utc: Some(ts + 600),
                            durable_at_utc: Some(ts + 600),
                        },
                        ts + 600,
                    )
                    .unwrap();
            }
        }
    }
    let cutoff = id.cutoff(target());
    let barrier = Barrier {
        receipt_stream: id.receipt_stream.clone(),
        through_utc: cutoff,
        last_sequence: sequence,
        ingress_sha256: store.ingress_sha256().unwrap(),
        attested_at_utc: cutoff,
    };
    store.freeze(target(), cutoff, &barrier).unwrap();
    let mut model = NumericalSession::new(&store, target(), config).unwrap();
    let verified = VerifiedDay::validate(&binding().0, raw.clone()).unwrap();
    let mut trace = vec![];
    for i in 1..verified.len() {
        if let finam_shadow_models::reference::Input::Bar { bar } = verified.model_input(i).unwrap()
        {
            let ts = (bar.ts_local - Duration::hours(3)).and_utc().timestamp();
            model
                .observe(
                    BarEvent {
                        symbol: "IMOEXF".into(),
                        close_time_utc: ts,
                        o: bar.open,
                        h: bar.high,
                        l: bar.low,
                        close: bar.close,
                        v: bar.volume,
                        origin: DataOrigin::Replay,
                    },
                    ts + 600,
                )
                .unwrap();
            trace.push(model.state().unwrap()["model"]["state"].clone());
        }
    }
    model.complete().unwrap();
    trace
}

#[test]
fn canonical_plan_adapter_matches_old_numerical_state_and_trades_on_same_rows() {
    let prices: Vec<_> = (0..102)
        .map(|i| {
            if i < 12 {
                "100.5"
            } else if i < 25 {
                "99.5"
            } else {
                "100"
            }
        })
        .collect();
    let raw = export_prices(target(), 102, true, None, Some(&prices));
    let trace = legacy_numerical_trace(&raw);
    let dir = Directory::new();
    let mut journal = Journal::create(&dir.state(), identity(Profile::WeekdayOnly)).unwrap();
    journal.start().unwrap();
    let contexts = contexts();
    for count in 2..=102 {
        let mut prefix = raw.clone();
        prefix.slots.truncate(count);
        if count < 102 {
            prefix.sessions.truncate(1);
        }
        prefix.latest_m10_tail = prefix.slots.last().cloned();
        let mut marker: serde_json::Value =
            serde_json::from_str(prefix.frontier.as_ref().unwrap()).unwrap();
        let mut chain = digest(b"finam.md.m10-prefix.v1");
        for e in &prefix.slots {
            chain = digest(
                &serde_json::to_vec(&(
                    &chain,
                    &e.id,
                    &e.values_sha256,
                    digest(e.payload.as_bytes()),
                ))
                .unwrap(),
            );
        }
        marker["count"] = json!(count);
        marker["chain"] = json!(chain);
        marker["tail"] = json!(prefix.slots.last().unwrap().id);
        prefix.frontier = Some(marker.to_string());
        journal
            .consume_export(prefix, &expected(), &contexts)
            .unwrap();
        assert_eq!(
            journal.session_state(target()).unwrap()["model"],
            trace[count - 2],
            "canonical model transition={}",
            count - 2
        );
    }
    let state = journal.session_state(target()).unwrap();
    assert_eq!(state["model"], *trace.last().unwrap());
    assert!(!state["model"]["trades"].as_array().unwrap().is_empty());
}

#[test]
fn empty_pending_is_policy_wait_not_durable_corruption_or_retimed_fill() {
    let dir = Directory::new();
    let id = identity(Profile::WeekdayOnly);
    let mut journal = Journal::create(&dir.state(), id.clone()).unwrap();
    journal.start().unwrap();
    let prices = ["100.5"; 4];
    let raw = export_prices(target(), 4, false, Some(2), Some(&prices));
    let error = journal
        .consume_export(raw, &expected(), &contexts())
        .unwrap_err();
    assert!(error
        .downcast_ref::<finam_shadow_models::reference::ModelPolicyWait>()
        .is_some());
    let before = journal.session_state(target()).unwrap();
    assert!(!before["model"]["pending"].is_null());
    assert!(before["model"]["events"].as_array().unwrap().is_empty());
    drop(journal);
    let mut reopened = Journal::open(&dir.state(), id).unwrap();
    reopened.start().unwrap();
    let error = reopened
        .consume_export(
            export_prices(target(), 4, false, Some(2), Some(&prices)),
            &expected(),
            &contexts(),
        )
        .unwrap_err();
    assert!(error
        .downcast_ref::<finam_shadow_models::reference::ModelPolicyWait>()
        .is_some());
    assert_eq!(reopened.session_state(target()).unwrap(), before);
}

fn date(s: &str) -> NaiveDate {
    s.parse().unwrap()
}
fn dt(ms: i64) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(ms).unwrap()
}
fn ms(day: NaiveDate, h: u32, m: u32) -> i64 {
    (day.and_hms_opt(h, m, 0).unwrap() - Duration::hours(3))
        .and_utc()
        .timestamp_millis()
}
fn binding() -> (Binding, String) {
    let descriptor=json!({"schema":"finam.md.dataset.v1","dataset":"fixture-reference-v1","binding":"a".repeat(64),"nonce":"b".repeat(64)}).to_string();
    (
        Binding {
            dataset: "fixture-reference-v1".into(),
            binding_sha256: "a".repeat(64),
            nonce: "b".repeat(64),
            descriptor_sha256: digest(descriptor.as_bytes()),
        },
        descriptor,
    )
}
fn entry(session: Session) -> Entry {
    Entry {
        id: session.id(),
        values_sha256: session.fingerprint().unwrap(),
        payload: serde_json::to_string(&session).unwrap(),
    }
}
fn export(day: NaiveDate, count: usize, sealed: bool, empty: Option<usize>) -> DayExport {
    export_prices(day, count, sealed, empty, None)
}
fn export_prices(
    day: NaiveDate,
    count: usize,
    sealed: bool,
    empty: Option<usize>,
    prices: Option<&[&str]>,
) -> DayExport {
    export_lane(ShadowInstrument::Imoexf, day, count, sealed, empty, prices)
}
fn export_lane(
    instrument: ShadowInstrument,
    day: NaiveDate,
    count: usize,
    sealed: bool,
    empty: Option<usize>,
    prices: Option<&[&str]>,
) -> DayExport {
    let (b, descriptor) = binding();
    let received = dt(ms(day, 6, 40));
    let body=json!({"symbol":instrument.venue_symbol(),"sessions":[
        {"type":"OPENING_AUCTION","interval":{"start_time":dt(ms(day,6,50)).to_rfc3339(),"end_time":dt(ms(day,7,0)).to_rfc3339()}},
        {"type":"CORE_TRADING","interval":{"start_time":dt(ms(day,7,0)).to_rfc3339(),"end_time":dt(ms(day,23,50)).to_rfc3339()}}
    ]}).to_string();
    let calendar = PrimaryScheduleSnapshotV1 {
        endpoint: format!(
            "https://api.finam.ru/v1/assets/{}/schedule",
            instrument.venue_symbol()
        ),
        symbol: instrument.venue_symbol().into(),
        requested_at: received,
        received_at: received,
        status: 200,
        transport_complete: true,
        declared_body_bytes: Some(body.len() as u64),
        response_sha256: digest(body.as_bytes()),
        raw_body: body,
    };
    let plan = Calendar::admit(calendar, instrument, received.timestamp_millis())
        .unwrap()
        .plan(ms(day, 0, 0))
        .unwrap()
        .unwrap();
    assert_eq!(plan.labels.len(), 102);
    let mut slots = vec![];
    for (index, label) in plan.labels.iter().take(count).enumerate() {
        let price = prices.and_then(|p| p.get(index).copied()).unwrap_or("100");
        let (high, low) = if prices.is_some() {
            (price, price)
        } else {
            ("102", "98")
        };
        let bars = if empty == Some(index) {
            vec![]
        } else {
            vec![
                json!({"timestamp":dt(*label+60000).to_rfc3339(),"open":{"value":price},"high":{"value":high},"low":{"value":low},"close":{"value":price},"volume":{"value":"1"}}),
            ]
        };
        let body = json!({"symbol":instrument.venue_symbol(),"bars":bars}).to_string();
        let start = dt(*label);
        let end = dt(*label + 600000);
        let at = dt(*label + 601001);
        let raw = ClosedM1SnapshotEvidenceV1 {
            policy: OBSERVED_M1_POLICY_V1.into(),
            start,
            end,
            parts: vec![ClosedM1RestPartV1 {
                method: "GET".into(),
                endpoint: format!(
                    "https://api.finam.ru/v1/instruments/{}/bars",
                    instrument.venue_symbol()
                ),
                symbol: instrument.venue_symbol().into(),
                timeframe: "TIME_FRAME_M1".into(),
                start,
                end,
                requested_at: at,
                received_at: at,
                status: 200,
                transport_complete: true,
                declared_body_bytes: Some(body.len() as u64),
                response_sha256: digest(body.as_bytes()),
                raw_body: body,
            }],
        };
        slots.push(Slot::historical_fixture(&plan, *label, raw));
    }
    let mut sessions = vec![entry(Session::Plan(plan.clone()))];
    if sealed {
        sessions.push(entry(Session::Eod(
            Eod::build(plan.clone(), slots.clone(), ms(day, 23, 51)).unwrap(),
        )));
    }
    let entries: Vec<_> = slots
        .iter()
        .map(|s| Entry {
            id: format!("{}-0", s.open_ms),
            values_sha256: s.fingerprint().unwrap(),
            payload: serde_json::to_string(s).unwrap(),
        })
        .collect();
    let mut chain = digest(b"finam.md.m10-prefix.v1");
    for e in &entries {
        chain = digest(
            &serde_json::to_vec(&(
                &chain,
                &e.id,
                &e.values_sha256,
                digest(e.payload.as_bytes()),
            ))
            .unwrap(),
        );
    }
    let frontier = entries.last().map(|last| {
        json!({"plan":plan.fingerprint().unwrap(),"count":count,"tail":last.id,"chain":chain})
            .to_string()
    });
    DayExport {
        descriptor_payload: descriptor,
        started: b.nonce,
        sessions,
        latest_m10_tail: entries.last().cloned(),
        frontier,
        slots: entries,
    }
}
fn contexts() -> Vec<VerifiedDay> {
    let (b, _) = binding();
    ["2026-11-27", "2026-11-30"]
        .iter()
        .map(|d| VerifiedDay::validate(&b, export(date(d), 102, true, None)).unwrap())
        .collect()
}
fn expected() -> Vec<NaiveDate> {
    ["2026-11-27", "2026-11-30", "2026-12-01"]
        .iter()
        .map(|d| date(d))
        .collect()
}
fn target() -> NaiveDate {
    date("2026-12-01")
}
fn identity(profile: Profile) -> Identity {
    Identity {
        binding: binding().0,
        profile,
        model_profile_sha256: PROFILE_SHA256.into(),
        adapter_version: "imoexf-reference-v1".into(),
    }
}
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "finam-reference-fixture-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        Self(path)
    }
    fn state(&self) -> PathBuf {
        self.0.join("state.sqlite")
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn auction_plus_101_regular_slots_and_explicit_eod_validate_without_fake_bar() {
    let (b, _) = binding();
    let d = VerifiedDay::validate(&b, export(date("2026-12-04"), 102, true, Some(1))).unwrap();
    assert!(d.is_sealed());
    assert_eq!(d.len(), 102);
    assert_eq!(
        d.role(0, Profile::WeekdayOnly).unwrap(),
        Role::PreopenContext
    );
    for index in 1..102 {
        assert_eq!(d.role(index, Profile::WeekdayOnly).unwrap(), Role::Regular);
    }
    assert!(matches!(
        d.model_input(1).unwrap(),
        finam_shadow_models::reference::Input::ConfirmedEmpty { .. }
    ));
}
#[test]
fn source_corruption_missing_hash_order_and_malformed_are_rejected() {
    let (b, _) = binding();
    let good = export(date("2026-12-04"), 3, false, None);
    for mode in 0..9 {
        let mut bad = good.clone();
        match mode {
            0 => bad.slots[0].values_sha256 = "0".repeat(64),
            1 => bad.slots.swap(0, 1),
            2 => bad.frontier = None,
            3 => bad.slots.pop().map(|_| ()).unwrap(),
            4 => bad.started = "0".repeat(64),
            5 => bad.slots[0].payload = "{\"close_ms\":1,\"close_ms\":2}".into(),
            6 => bad.sessions[0].id = "0-0".into(),
            7 => bad.latest_m10_tail.as_mut().unwrap().id = "0-0".into(),
            _ => bad.slots[0].payload = "{}".into(),
        }
        assert!(VerifiedDay::validate(&b, bad).is_err(), "mode={mode}");
    }
}
#[test]
fn missing_latest_context_never_falls_back_and_profiles_choose_different_sessions() {
    let (b, _) = binding();
    let days: Vec<_> = ["2026-12-03", "2026-12-04", "2026-12-06"]
        .iter()
        .map(|s| VerifiedDay::validate(&b, export(date(s), 102, true, None)).unwrap())
        .collect();
    let expected: Vec<_> = ["2026-12-03", "2026-12-04", "2026-12-06", "2026-12-07"]
        .iter()
        .map(|s| date(s))
        .collect();
    assert_eq!(
        context_anchors(date("2026-12-07"), Profile::WeekdayOnly, &expected, &days)
            .unwrap()
            .0
            .day,
        date("2026-12-04")
    );
    assert_eq!(
        context_anchors(date("2026-12-07"), Profile::DsvdAware, &expected, &days)
            .unwrap()
            .0
            .day,
        date("2026-12-06")
    );
    assert!(context_anchors(
        date("2026-12-07"),
        Profile::DsvdAware,
        &expected,
        &days[..2]
    )
    .is_err());
    assert!(context_anchors(
        date("2026-12-07"),
        Profile::WeekdayOnly,
        &expected,
        &days[..1]
    )
    .is_err());
    assert!(context_anchors(date("2026-12-08"), Profile::WeekdayOnly, &expected, &days).is_err());
}
#[test]
fn journal_atomic_state_dedup_reopen_and_new_start_generation() {
    let dir = Directory::new();
    let id = identity(Profile::WeekdayOnly);
    let path = dir.state();
    let contexts = contexts();
    let expected = expected();
    let day = target();
    let mut journal = Journal::create(&path, id.clone()).unwrap();
    assert_eq!(journal.start().unwrap(), 1);
    let first = journal
        .consume_export(export(day, 2, false, None), &expected, &contexts)
        .unwrap();
    assert_eq!(first.committed, 2);
    assert!(!first.live_credit);
    assert_eq!(
        journal.session_state(day).unwrap()["regular_slots_accounted"],
        1
    );
    assert_eq!(
        journal
            .consume_export(export(day, 2, false, None), &expected, &contexts)
            .unwrap()
            .committed,
        0
    );
    assert!(Journal::open(&path, id.clone()).is_err());
    drop(journal);
    let mut journal = Journal::open(&path, id.clone()).unwrap();
    assert!(journal
        .consume_export(export(day, 2, false, None), &expected, &contexts)
        .is_err());
    assert_eq!(journal.start().unwrap(), 2);
    let next = journal
        .consume_export(export(day, 3, false, None), &expected, &contexts)
        .unwrap();
    assert_eq!(next.committed, 1);
    assert_eq!(next.already_committed, 2);
    assert_eq!(next.generation, 2);
    assert_eq!(
        journal.session_state(day).unwrap()["regular_slots_accounted"],
        2
    );
}
#[test]
fn full_reference_eod_seals_102_plan_slots_but_only_101_model_steps() {
    let dir = Directory::new();
    let mut journal = Journal::create(&dir.state(), identity(Profile::WeekdayOnly)).unwrap();
    journal.start().unwrap();
    let done = journal
        .consume_export(export(target(), 102, true, None), &expected(), &contexts())
        .unwrap();
    assert_eq!(done.committed, 102);
    assert!(done.sealed);
    let state = journal.session_state(target()).unwrap();
    assert_eq!(state["regular_slots_accounted"], 101);
    assert_eq!(state["live_credit"], false);
    assert_eq!(state["order_emission_allowed"], false);
}
#[test]
fn malformed_binding_latches_even_if_caller_catches_error() {
    let dir = Directory::new();
    let id = identity(Profile::WeekdayOnly);
    let mut journal = Journal::create(&dir.state(), id.clone()).unwrap();
    journal.start().unwrap();
    let mut raw = export(target(), 2, false, None);
    raw.slots[1].payload = "{}".into();
    assert!(journal
        .consume_export(raw, &expected(), &contexts())
        .unwrap_err()
        .downcast_ref::<BindingError>()
        .is_some());
    assert!(journal
        .consume_export(export(target(), 2, false, None), &expected(), &contexts())
        .is_err());
    drop(journal);
    assert!(Journal::open(&dir.state(), id).is_err());
}
#[test]
fn valid_but_changed_retained_prefix_also_latches() {
    let dir = Directory::new();
    let id = identity(Profile::WeekdayOnly);
    let mut journal = Journal::create(&dir.state(), id.clone()).unwrap();
    journal.start().unwrap();
    let day = target();
    journal
        .consume_export(export(day, 2, false, None), &expected(), &contexts())
        .unwrap();
    // A structurally valid, different previously-committed slot, not malformed JSON.
    let other = export(day, 2, false, Some(1));
    assert!(VerifiedDay::validate(&id.binding, other.clone()).is_ok());
    assert!(journal
        .consume_export(other, &expected(), &contexts())
        .unwrap_err()
        .downcast_ref::<BindingError>()
        .is_some());
    assert!(journal.start().is_err());
    drop(journal);
    assert!(Journal::open(&dir.state(), id).is_err());
}
#[test]
fn crash_before_commit_rolls_back_and_lost_reply_after_commit_does_not_replay_step() {
    for stage in ["before_commit", "after_commit"] {
        let dir = Directory::new();
        let id = identity(Profile::WeekdayOnly);
        let mut journal = Journal::create(&dir.state(), id.clone()).unwrap();
        journal.start().unwrap();
        journal.crash_at = Some(stage);
        let contexts = contexts();
        let expected = expected();
        let day = target();
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| journal.consume_export(
                export(day, 2, false, None),
                &expected,
                &contexts
            )))
            .is_err()
        );
        drop(journal);
        let mut reopened = Journal::open(&dir.state(), id).unwrap();
        reopened.start().unwrap();
        let result = reopened
            .consume_export(export(day, 2, false, None), &expected, &contexts)
            .unwrap();
        assert_eq!(
            result.already_committed,
            usize::from(stage == "after_commit")
        );
        assert_eq!(
            result.committed,
            if stage == "after_commit" { 1 } else { 2 }
        );
        assert_eq!(
            reopened.session_state(day).unwrap()["regular_slots_accounted"],
            1
        );
    }
}
#[test]
fn reopen_rejects_checkpoint_cursor_divergence() {
    let dir = Directory::new();
    let id = identity(Profile::WeekdayOnly);
    let mut journal = Journal::create(&dir.state(), id.clone()).unwrap();
    journal.start().unwrap();
    journal
        .consume_export(export(target(), 2, false, None), &expected(), &contexts())
        .unwrap();
    drop(journal);
    let db = rusqlite::Connection::open(dir.state()).unwrap();
    db.execute("UPDATE sessions SET cursor=cursor+1", [])
        .unwrap();
    drop(db);
    assert!(Journal::open(&dir.state(), id).is_err());
}

#[test]
fn one_profile_context_hold_does_not_stop_another_reference_binding() {
    let dir_a = Directory::new();
    let dir_b = Directory::new();
    let mut a = Journal::create(&dir_a.state(), identity(Profile::WeekdayOnly)).unwrap();
    let mut b = Journal::create(&dir_b.state(), identity(Profile::DsvdAware)).unwrap();
    a.start().unwrap();
    b.start().unwrap();
    let supplied = contexts();
    assert!(a
        .consume_export(
            export(target(), 2, false, None),
            &expected(),
            &supplied[..1]
        )
        .is_err());
    assert_eq!(
        b.consume_export(export(target(), 2, false, None), &expected(), &supplied)
            .unwrap()
            .committed,
        2
    );
    assert!(a.start().is_err());
    assert_eq!(
        b.session_state(target()).unwrap()["regular_slots_accounted"],
        1
    );
}

#[test]
fn identity_rebind_and_nonprivate_state_are_rejected_without_reset() {
    let dir = Directory::new();
    let id = identity(Profile::WeekdayOnly);
    let journal = Journal::create(&dir.state(), id.clone()).unwrap();
    drop(journal);
    let other = identity(Profile::DsvdAware);
    assert!(Journal::open(&dir.state(), other).is_err());
    assert!(Journal::create(&dir.state(), id.clone()).is_err());
    std::fs::set_permissions(dir.state(), std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(Journal::open(&dir.state(), id).is_err());
}

#[test]
#[ignore = "owned child process helper only"]
fn consumer_sqlite_crash_child() {
    let path = PathBuf::from(std::env::var("FINAM_CONSUMER_CRASH_DB").unwrap());
    let stage = std::env::var("FINAM_CONSUMER_CRASH_STAGE").unwrap();
    let mut journal = Journal::create(&path, identity(Profile::WeekdayOnly)).unwrap();
    journal.start().unwrap();
    journal.crash_at = Some(if stage == "before_commit" {
        "before_commit"
    } else {
        "after_commit"
    });
    let prices = ["100.5"; 4];
    journal
        .consume_export(
            export_prices(target(), 4, false, None, Some(&prices)),
            &expected(),
            &contexts(),
        )
        .unwrap();
    panic!("child must pause at exact SQLite boundary");
}

#[test]
fn actual_sigkill_sqlite_boundaries_preserve_pending_fill_and_dedup() {
    use std::os::unix::process::ExitStatusExt;
    for stage in ["before_commit", "after_commit"] {
        let dir = Directory::new();
        let ready = dir.0.join("ready");
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["tests::consumer_sqlite_crash_child", "--exact", "--ignored"])
            .env("FINAM_CONSUMER_CRASH_DB", dir.state())
            .env("FINAM_CONSUMER_CRASH_STAGE", stage)
            .env("FINAM_CONSUMER_CRASH_READY", &ready)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !ready.exists() {
            assert!(std::time::Instant::now() < deadline);
            assert!(child.try_wait().unwrap().is_none());
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        child.kill().unwrap();
        assert_eq!(child.wait().unwrap().signal(), Some(9));
        let mut reopened = Journal::open(&dir.state(), identity(Profile::WeekdayOnly)).unwrap();
        reopened.start().unwrap();
        let prices = ["100.5"; 4];
        let raw = export_prices(target(), 4, false, None, Some(&prices));
        let result = reopened
            .consume_export(raw.clone(), &expected(), &contexts())
            .unwrap();
        assert_eq!(
            result.already_committed,
            if stage == "after_commit" { 3 } else { 2 }
        );
        assert_eq!(
            reopened
                .consume_export(raw, &expected(), &contexts())
                .unwrap()
                .committed,
            0
        );
        let after = reopened.session_state(target()).unwrap();
        assert_eq!(after["regular_slots_accounted"], 3);
        assert_eq!(
            after["model"]["events"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|v| v["role"] == "entry")
                .count(),
            1
        );
    }
}
