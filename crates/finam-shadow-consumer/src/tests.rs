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
    let (b, descriptor) = binding();
    let instrument = ShadowInstrument::Imoexf;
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
        let bars = if empty == Some(index) {
            vec![]
        } else {
            vec![
                json!({"timestamp":dt(*label+60000).to_rfc3339(),"open":{"value":"100"},"high":{"value":"102"},"low":{"value":"98"},"close":{"value":"100"},"volume":{"value":"1"}}),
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
