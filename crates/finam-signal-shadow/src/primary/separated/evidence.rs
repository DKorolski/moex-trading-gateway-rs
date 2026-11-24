//! File-only semantic evidence, NOT native capability or restart authority.
//! The caller must independently trust/pin a collector-owned capture, never
//! derive the expected digest from an observer-controlled copy.
use super::*;
use serde::Deserialize;
use supervisor::StopWitness;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CaptureKind {
    NativeSystemd,
    SyntheticSubprocess,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capture {
    pub schema: String,
    pub kind: CaptureKind,
    pub expected_identity: Value,
    pub observer_pid: u32,
    pub observer_uid: u32,
    pub collector_uid: u32,
    pub collector_sha256: String,
    pub unit: String,
    pub invocation_id: String,
    pub boot_id: String,
    pub actual_exit: i32,
    pub signal: Option<i32>,
    pub cgroup_empty: bool,
    pub exited_at_ms: i64,
    pub hard_exit_deadline_ms: i64,
    pub stdout: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordedFacts {
    sha256: String,
    bytes: u64,
    stop: StopWitness,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ParentRecord {
    schema: String,
    publication: String,
    context: Value,
    parent_witness: RecordedFacts,
    matching_readback_performed: bool,
    intended_exit_code: u8,
    observed_clean_session: bool,
    current_alor_parity: bool,
    real_orders: bool,
}
pub fn collector_sha256() -> String {
    crate::seed::digest(include_bytes!(
        "../../../../../scripts/finam_separated_capture.py"
    ))
}
fn parse<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> anyhow::Result<T> {
    Ok(serde_json::from_value(crate::primary::json::parse(
        std::str::from_utf8(bytes)?,
    )?)?)
}
pub fn inspect(
    output: &Path,
    capture_file: &Path,
    expected_capture_sha256: &str,
) -> anyhow::Result<Value> {
    let bytes = reader::read(capture_file, 2 * 1024 * 1024)?;
    ensure!(
        inputs::sha(expected_capture_sha256)
            && crate::seed::digest(&bytes) == expected_capture_sha256,
        "independently retained capture pin"
    );
    let capture: Capture = parse(&bytes)?;
    ensure!(
        capture.schema == "finam.shadow.separated-external-capture.v1"
            && capture.collector_sha256 == collector_sha256()
            && capture.actual_exit == 2
            && capture.signal.is_none()
            && capture.cgroup_empty
            && capture.observer_pid > 0
            && capture.exited_at_ms <= capture.hard_exit_deadline_ms,
        "actual process exit/cgroup/deadline"
    );
    if capture.kind == CaptureKind::NativeSystemd {
        ensure!(
            capture.collector_uid == 0
                && capture.observer_uid > 0
                && capture.unit.ends_with(".service")
                && capture.unit.len() <= 128
                && capture.invocation_id.len() == 32
                && capture.invocation_id.bytes().all(|c| c.is_ascii_hexdigit())
                && capture.invocation_id.bytes().any(|b| b != b'0')
                && capture.boot_id.len() == 36,
            "native collector identity"
        );
    }
    let identity = &capture.expected_identity;
    ensure!(
        identity["collector_sha256"] == capture.collector_sha256,
        "expected collector version"
    );
    ensure!(
        identity["capture_kind"] == serde_json::to_value(&capture.kind)?,
        "capture provenance class"
    );
    ensure!(
        identity["schema"] == "finam.shadow.separated-run-identity.v1"
            && identity["mode"] == "separated_md_model_v1"
            && identity["elf_sha256"].as_str().is_some_and(inputs::sha)
            && identity["manifest_sha256"]
                .as_str()
                .is_some_and(inputs::sha)
            && identity["generation"]
                .as_str()
                .is_some_and(|s| !s.is_empty() && s.len() <= 128),
        "expected execution identity"
    );
    let run_id = crate::seed::digest(&serde_json::to_vec(identity)?);
    let stdout = capture.stdout.as_bytes();
    ensure!(
        stdout.len() <= 16384
            && stdout.last() == Some(&b'\n')
            && stdout.iter().filter(|b| **b == b'\n').count() == 1,
        "one retained stdout receipt"
    );
    let receipt: Value = parse(stdout)?;
    ensure!(
        receipt["schema"] == "finam.shadow.separated-entry-result.v1"
            && receipt["status"] == "SEPARATED_JOINED_SNAPSHOT"
            && receipt["exit_code"] == capture.actual_exit
            && receipt["run_id"] == run_id
            && receipt["requires_outer_exit_witness"] == true
            && receipt["full_session_qualified"] == false
            && receipt["observed_clean_session"] == false
            && receipt["real_orders"] == false,
        "stdout/actual exit/expected run binding"
    );
    let parent_bytes = reader::read(
        &output.join("parent-result.candidate.json"),
        2 * 1024 * 1024,
    )?;
    ensure!(
        receipt["parent_record_sha256"] == crate::seed::digest(&parent_bytes)
            && receipt["parent_record_bytes"] == parent_bytes.len(),
        "external parent record hash/size"
    );
    let parent: ParentRecord = parse(&parent_bytes)?;
    ensure!(
        parent.schema == "finam.shadow.separated-parent-record.v1"
            && parent.publication == "UNPUBLISHED_PARENT_RECORD"
            && !parent.matching_readback_performed
            && parent.intended_exit_code == 2
            && !parent.observed_clean_session
            && !parent.current_alor_parity
            && !parent.real_orders
            && parent.context["identity"] == *identity
            && parent.context["run_id"] == run_id
            && parent.context["process_id"] == capture.observer_pid,
        "parent/external execution binding"
    );
    let facts = &parent.parent_witness;
    facts.stop.validate()?;
    ensure!(
        receipt["stop"] == serde_json::to_value(&facts.stop)?
            && capture.exited_at_ms >= facts.stop.joined_at_ms
            && receipt["export_elapsed_ms"]
                .as_u64()
                .is_some_and(|ms| ms <= facts.stop.budget_ms.saturating_sub(facts.stop.elapsed_ms)),
        "bounded parent witness/export/actual exit"
    );
    let candidate = reader::read(&output.join("completion.candidate.json"), 2 * 1024 * 1024)?;
    let done: Value = parse(&candidate)?;
    ensure!(
        done["manifest_sha256"] == identity["manifest_sha256"],
        "expected manifest"
    );
    let actual_bindings = done["bindings"].as_array().context("bindings")?;
    let expected_bindings = identity["bindings"]
        .as_array()
        .context("expected bindings")?;
    ensure!(
        actual_bindings.len() == expected_bindings.len()
            && expected_bindings.iter().all(|e| actual_bindings
                .iter()
                .filter(|a| a["instrument"] == e["instrument"]
                    && a["config"] == e["config_sha256"]
                    && a["deadline"] == e["deadline_ms"])
                .count()
                == 1),
        "expected source config/deadline"
    );
    let control = reader::read(&output.join("separated-control.jsonl"), reader::MAX_FILE)?;
    let rows = super::reader::events(&control)?;
    let input_rows = rows
        .iter()
        .filter(|r| r["kind"] == "entry_input_receipt")
        .collect::<Vec<_>>();
    ensure!(
        input_rows.len() == 1,
        "exact persisted operational input receipt"
    );
    let inputs: inputs::InputReceipt = serde_json::from_value(input_rows[0]["data"].clone())?;
    inputs.validate()?;
    ensure!(
        serde_json::to_value(&inputs.inputs)? == identity["inputs"]
            && parent.context["input_receipt_sha256"] == inputs.sha256()?,
        "exact input/admission receipt"
    );
    // Plain externally attested facts enter only semantic verification. This
    // path does NOT construct/return Pin or select/run any native owner.
    let proof = reader::inspect_facts(output, &facts.sha256, facts.bytes, &facts.stop)?;
    let lanes = proof["lanes"].as_array().context("lanes")?;
    let qualified = lanes.iter().all(|l| {
        l["source_protocol_accounted"] == true
            && l["source_slots"].as_u64().is_some_and(|n| n > 0)
            && l["source_slots"] == l["consumer_slots"]
            && l["consumer_slots"] == l["qualified_consumer_slots"]
    });
    let eod = qualified
        && lanes.iter().all(|l| {
            l["md_eod_complete"] == true
                && l["models"].as_array().is_some_and(|a| {
                    !a.is_empty() && a.iter().all(|s| s["semantic_eod_complete"] == true)
                })
        });
    ensure!(
        reader::read(capture_file, 2 * 1024 * 1024)? == bytes
            && reader::read(
                &output.join("parent-result.candidate.json"),
                2 * 1024 * 1024
            )? == parent_bytes,
        "post-verification immutable capture"
    );
    Ok(
        json!({"schema":"finam.shadow.separated-attested-readback.v1","capture_kind":capture.kind,
        "status":if eod{"EXTERNALLY_ATTESTED_SEMANTIC_EOD"}else if qualified{"EXTERNALLY_ATTESTED_SEMANTIC_PREFIX"}else{"EXTERNALLY_ATTESTED_PARTIAL"},
        "run_id":run_id,"capture_sha256":expected_capture_sha256,"readback":proof,
        "all_lanes_qualified_prefix":qualified,"all_arms_semantic_eod":eod,
        "native_exit_cgroup_evidence":capture.kind==CaptureKind::NativeSystemd,
        "native_authority":false,"restart_allowed":false,"operational_authority":false,
        "observed_clean_session":false,"current_alor_parity":false,"orders":false}),
    )
}
