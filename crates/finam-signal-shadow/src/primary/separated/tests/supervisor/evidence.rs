//! OS subprocess boundary; no live FINAM or native-systemd qualification.
use super::*;
use crate::primary::separated::{
    entry,
    evidence::{self, Capture, CaptureKind},
    inputs::InputReceipt,
};
use std::{
    io::Write,
    process::{Command, Stdio},
};
const PREFIX: &str = "primary::separated::tests::supervisor::evidence::";
pub(super) fn fixture_inputs(group: &mut Separated) {
    // Declared synthetic fixture bytes, NOT a production account-bearing Frozen.
    let bytes = serde_json::to_vec(&group.shared.manifest).unwrap();
    let hash = crate::seed::digest(&bytes);
    group.record_entry_inputs(InputReceipt::new([("frozen_input".into(),hash.clone())].into(),
        json!({"input_sha256":hash,"history_sha256":hash,"declared_synthetic_fixture":true})).unwrap()).unwrap();
}
#[test]
fn producer_process() {
    if std::env::var_os("FINAM_ENTRY_CHILD_OUTPUT").is_none() {
        return;
    }
    if std::env::var("FINAM_ENTRY_CHILD_MODE").unwrap() == "unqualified" {
        super::r1::produce_unqualified_child();
    } else {
        super::supervised_case(
            false,
            false,
            std::env::var("FINAM_ENTRY_CHILD_MODE").unwrap() == "eod",
        );
    }
    std::io::stdout().flush().unwrap();
    std::process::exit(2);
}
#[test]
fn verifier_process() {
    let Some(output) = std::env::var_os("FINAM_ENTRY_VERIFY_OUTPUT") else {
        return;
    };
    let cap = std::env::var_os("FINAM_ENTRY_VERIFY_CAPTURE").unwrap();
    let sha = std::env::var("FINAM_ENTRY_VERIFY_SHA").unwrap();
    let result = evidence::inspect(Path::new(&output), Path::new(&cap), &sha).unwrap();
    let code = if result["all_lanes_qualified_prefix"] == true {
        0
    } else {
        2
    };
    println!("{result}");
    std::io::stdout().flush().unwrap();
    std::process::exit(code);
}
fn json_line(bytes: &[u8], schema: &str) -> Value {
    let values = std::str::from_utf8(bytes)
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v["schema"] == schema)
        .collect::<Vec<_>>();
    assert_eq!(values.len(), 1, "{}", String::from_utf8_lossy(bytes));
    values.into_iter().next().unwrap()
}
fn run_child(selector: &str) -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args([
        "--exact",
        &format!("{PREFIX}{selector}"),
        "--nocapture",
        "--format=terse",
        "--test-threads=1",
    ]);
    c
}
fn capture(path: &Path, mode: &str) -> Capture {
    let expected = with_fixture_clock(usd::T, || {
        let d = Dir::new();
        let mut group = (if mode == "eod" {
            usd::prepared_eod()
        } else {
            usd::prepared()
        })
        .into_separated(&d.0.join("independent-preflight"), StopHandle::default())
        .unwrap();
        fixture_inputs(&mut group);
        entry::context(&group).unwrap()["identity"].clone()
    });
    let child = run_child("producer_process")
        .env("FINAM_ENTRY_CHILD_OUTPUT", path)
        .env("FINAM_ENTRY_CHILD_MODE", mode)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id();
    let result = child.wait_with_output().unwrap();
    assert_eq!(
        result.status.code(),
        Some(2),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let report = json_line(&result.stdout, "finam.shadow.separated-entry-result.v1");
    let stop = report["stop"]["joined_at_ms"].as_i64().unwrap();
    Capture {
        schema: "finam.shadow.separated-external-capture.v1".into(),
        kind: CaptureKind::SyntheticSubprocess,
        expected_identity: expected,
        observer_pid: pid,
        observer_uid: 1,
        collector_uid: 1,
        collector_sha256: evidence::collector_sha256(),
        unit: "declared-fixture-no-native-cgroup".into(),
        invocation_id: String::new(),
        boot_id: String::new(),
        actual_exit: result.status.code().unwrap(),
        signal: None,
        cgroup_empty: true,
        // Declared fixture UTC, not a real Linux exit timestamp/cgroup proof.
        exited_at_ms: stop,
        hard_exit_deadline_ms: stop + 1000,
        stdout: format!("{report}\n"),
    }
}
fn persist(cap: &Capture, path: &Path) -> String {
    let bytes = serde_json::to_vec(cap).unwrap();
    std::fs::write(path, &bytes).unwrap();
    crate::seed::digest(&bytes)
}
fn separate_verify(output: &Path, cap: &Capture) -> Value {
    let file = output
        .parent()
        .unwrap()
        .join(format!("capture-{}.json", cap.observer_pid));
    let sha = persist(cap, &file);
    let result = if let Some(exe) = std::env::var_os("FINAM_SEPARATED_VERIFIER_EXE") {
        Command::new(exe)
            .arg("verify-separated-evidence")
            .arg(output)
            .arg(&file)
            .arg(&sha)
            .output()
            .unwrap()
    } else {
        run_child("verifier_process")
            .env("FINAM_ENTRY_VERIFY_OUTPUT", output)
            .env("FINAM_ENTRY_VERIFY_CAPTURE", &file)
            .env("FINAM_ENTRY_VERIFY_SHA", sha)
            .output()
            .unwrap()
    };
    assert!(
        matches!(result.status.code(), Some(0 | 2)),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let proof = json_line(
        &result.stdout,
        "finam.shadow.separated-attested-readback.v1",
    );
    assert_eq!(proof["native_authority"], false);
    assert_eq!(proof["native_exit_cgroup_evidence"], false);
    assert_eq!(proof["observed_clean_session"], false);
    assert_eq!(proof["orders"], false);
    proof
}
#[test]
fn exited_prefix_producer_then_separate_verifier_and_tamper_controls() {
    let d = Dir::new();
    let output = d.0.join("observed-prefix");
    let cap = capture(&output, "prefix");
    let proof = separate_verify(&output, &cap);
    assert_eq!(proof["all_lanes_qualified_prefix"], true);
    assert_eq!(proof["all_arms_semantic_eod"], false);
    let capfile = d.0.join("controls.json");
    for change in 0..8 {
        let mut bad = cap.clone();
        match change {
            0 => bad.stdout.clear(),
            1 => bad.actual_exit = 0,
            2 => bad.cgroup_empty = false,
            3 => bad.expected_identity["generation"] = json!("swapped-run"),
            4 => bad.observer_pid += 1,
            5 => bad.expected_identity["elf_sha256"] = json!("0".repeat(64)),
            6 => bad.signal = Some(9),
            _ => bad.kind = CaptureKind::NativeSystemd,
        };
        let sha = persist(&bad, &capfile);
        assert!(
            evidence::inspect(&output, &capfile, &sha).is_err(),
            "bad capture {change}"
        );
    }
    let sha = persist(&cap, &capfile);
    assert!(evidence::inspect(&output, &capfile, &"0".repeat(64)).is_err());
    for name in [
        "parent-result.candidate.json",
        "completion.candidate.json",
        "models.sqlite",
        "canonical.sqlite",
        "separated-control.jsonl",
    ] {
        let path = output.join(name);
        let original = std::fs::read(&path).unwrap();
        let mut changed = original.clone();
        changed[0] ^= 1;
        std::fs::write(&path, changed).unwrap();
        assert!(
            evidence::inspect(&output, &capfile, &sha).is_err(),
            "tampered {name}"
        );
        std::fs::write(path, original).unwrap();
    }
    let mut receipt = json_line(
        cap.stdout.as_bytes(),
        "finam.shadow.separated-entry-result.v1",
    );
    receipt["parent_record_sha256"] = json!("0".repeat(64));
    let mut bad = cap.clone();
    bad.stdout = format!("{receipt}\n");
    let wrong = persist(&bad, &capfile);
    assert!(evidence::inspect(&output, &capfile, &wrong).is_err());
    input_receipt_swap(&output, &cap, &capfile);
    separate_verify(&output, &cap);
}
fn input_receipt_swap(output: &Path, cap: &Capture, capfile: &Path) {
    let names = [
        "separated-control.jsonl",
        "completion.candidate.json",
        "parent-result.candidate.json",
    ];
    let originals = names.map(|n| std::fs::read(output.join(n)).unwrap());
    let mut rows = std::str::from_utf8(&originals[0])
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap()["payload"].clone())
        .collect::<Vec<_>>();
    let row = rows
        .iter_mut()
        .find(|r| r["kind"] == "entry_input_receipt")
        .unwrap();
    row["data"]["inputs"]["frozen_input"] = json!("0".repeat(64));
    row["data"]["admission"]["input_sha256"] = json!("0".repeat(64));
    let receipt: InputReceipt = serde_json::from_value(row["data"].clone()).unwrap();
    let mut bytes = Vec::new();
    let mut head = "0".repeat(64);
    for (i, r) in rows.iter_mut().enumerate() {
        r["sequence"] = json!(i);
        r["previous_sha256"] = json!(head);
        head = crate::seed::digest(&serde_json::to_vec(r).unwrap());
        serde_json::to_writer(&mut bytes, &json!({"payload":r,"sha256":head})).unwrap();
        bytes.push(b'\n');
    }
    std::fs::write(output.join(names[0]), bytes).unwrap();
    let mut done: Value = serde_json::from_slice(&originals[1]).unwrap();
    done["files"] = reader::file_pins(output).unwrap();
    let done = serde_json::to_vec(&done).unwrap();
    std::fs::write(output.join(names[1]), &done).unwrap();
    let mut parent: Value = serde_json::from_slice(&originals[2]).unwrap();
    parent["parent_witness"]["sha256"] = json!(crate::seed::digest(&done));
    parent["parent_witness"]["bytes"] = json!(done.len());
    parent["context"]["input_receipt_sha256"] = json!(receipt.sha256().unwrap());
    let parent = serde_json::to_vec(&parent).unwrap();
    std::fs::write(output.join(names[2]), &parent).unwrap();
    let mut bad = cap.clone();
    let mut out = json_line(
        cap.stdout.as_bytes(),
        "finam.shadow.separated-entry-result.v1",
    );
    out["parent_record_sha256"] = json!(crate::seed::digest(&parent));
    out["parent_record_bytes"] = json!(parent.len());
    bad.stdout = format!("{out}\n");
    let sha = persist(&bad, capfile);
    let err = evidence::inspect(output, capfile, &sha)
        .unwrap_err()
        .to_string();
    assert!(err.contains("exact input/admission receipt"), "{err}");
    for (n, b) in names.iter().zip(originals) {
        std::fs::write(output.join(n), b).unwrap();
    }
}
#[test]
fn exited_full_eod_producer_then_separate_verifier() {
    let d = Dir::new();
    let output = d.0.join("observed-eod");
    let cap = capture(&output, "eod");
    let proof = separate_verify(&output, &cap);
    assert_eq!(proof["all_arms_semantic_eod"], true);
    assert!(proof["readback"]["lanes"]
        .as_array()
        .unwrap()
        .iter()
        .all(|l| l["qualified_consumer_slots"] == 101));
}
#[test]
fn actual_unqualified_ack_remains_partial_after_process_exit_and_verification() {
    let d = Dir::new();
    let output = d.0.join("unqualified");
    let cap = capture(&output, "unqualified");
    let proof = separate_verify(&output, &cap);
    assert_eq!(proof["all_lanes_qualified_prefix"], false);
    assert_eq!(proof["all_arms_semantic_eod"], false);
    let lanes = proof["readback"]["lanes"].as_array().unwrap();
    assert_eq!(
        lanes.iter().find(|l| l["instrument"] == "riz6").unwrap()["qualified_consumer_slots"],
        0
    );
    assert_eq!(
        lanes.iter().find(|l| l["instrument"] == "usdrubf").unwrap()["qualified_consumer_slots"],
        1
    );
    let other = d.0.join("other-run");
    let other_cap = capture(&other, "prefix");
    let file = d.0.join("swapped-capture.json");
    let sha = persist(&other_cap, &file);
    assert!(
        evidence::inspect(&output, &file, &sha).is_err(),
        "another exited invocation cannot attest this run"
    );
}
