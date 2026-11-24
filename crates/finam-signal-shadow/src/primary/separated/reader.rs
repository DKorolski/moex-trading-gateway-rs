//! Read-only matching prefix/EOD verifier. Pins are supplied out of band.
//! A file verdict is never native/cgroup/FINAM/ALOR operational qualification.
use super::supervisor::{Pin, SourceFacts, StopWitness};
use super::*;
use serde::Deserialize;
mod facts;
mod lineage;
mod source;
pub const SCHEMA: &str = "finam.shadow.separated-candidate.v2";
const FILES: [&str; 4] = [
    "model-manifest.json",
    "canonical.sqlite",
    "models.sqlite",
    "separated-control.jsonl",
];
pub(super) const MAX_FILE: u64 = 128 * 1024 * 1024;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FilePin {
    sha256: String,
    bytes: u64,
}
pub(super) fn read(path: &Path, limit: u64) -> anyhow::Result<Vec<u8>> {
    let m = std::fs::symlink_metadata(path)?;
    ensure!(
        m.is_file() && !m.file_type().is_symlink() && m.len() <= limit,
        "artifact type/bound"
    );
    let bytes = std::fs::read(path)?;
    ensure!(
        bytes.len() as u64 == m.len() && bytes.len() as u64 <= limit,
        "artifact changed"
    );
    Ok(bytes)
}
fn pin(path: &Path) -> anyhow::Result<FilePin> {
    let bytes = read(path, MAX_FILE)?;
    Ok(FilePin {
        sha256: crate::seed::digest(&bytes),
        bytes: bytes.len() as u64,
    })
}
pub(super) fn file_pins(output: &Path) -> anyhow::Result<Value> {
    for name in [
        "canonical.sqlite-journal",
        "models.sqlite-journal",
        "canonical.sqlite-wal",
        "models.sqlite-wal",
    ] {
        ensure!(!output.join(name).try_exists()?, "mutable SQLite sidecar");
    }
    Ok(serde_json::to_value(
        FILES
            .iter()
            .map(|f| Ok((f.to_string(), pin(&output.join(f))?)))
            .collect::<anyhow::Result<BTreeMap<_, _>>>()?,
    )?)
}
pub(super) fn write_candidate(
    output: &Path,
    value: &Value,
    observe: impl Fn(supervisor::ArtifactPhase),
) -> anyhow::Result<supervisor::Candidate> {
    let bytes = serde_json::to_vec(value)?;
    ensure!(bytes.len() <= 2 * 1024 * 1024, "completion bound");
    let path = output.join("completion.candidate.json");
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path)?;
    file.write_all(&bytes)?;
    observe(supervisor::ArtifactPhase::BeforeFsync);
    file.sync_all()?;
    File::open(output)?.sync_all()?;
    observe(supervisor::ArtifactPhase::AfterFsync);
    ensure!(
        read(&path, 2 * 1024 * 1024)? == bytes,
        "completion readback"
    );
    Ok(supervisor::Candidate {
        sha256: crate::seed::digest(&bytes),
        bytes: bytes.len() as u64,
    })
}
#[cfg(test)]
pub(super) fn write_completion(output: &Path, value: &Value) -> anyhow::Result<Pin> {
    // Deliberately forged file-only authority for negative tests, not a native
    // supervisor result. It NEVER creates an official completion marker.
    let c = write_candidate(output, value, |_| {})?;
    Ok(Pin {
        sha256: c.sha256,
        bytes: c.bytes,
        stop: serde_json::from_value(value["stop"].clone())?,
    })
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Completion {
    schema: String,
    artifact_publication: String,
    implementation_sha256: String,
    manifest_sha256: String,
    stop: StopWitness,
    sources: Vec<SourceFacts>,
    root_stopped: bool,
    bindings: Vec<BindingDto>,
    model_worker_joined: bool,
    source_tasks_joined: bool,
    full_session_qualified: bool,
    operational_activation: bool,
    real_orders: bool,
    files: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BindingDto {
    instrument: ShadowInstrument,
    config: String,
    policy: super::super::PrimaryPolicy,
    first: i64,
    deadline: i64,
    eod_ms: i64,
    required: Vec<i64>,
    seed_len: u64,
    uncertainty_ms: u64,
    stop_timeout_ms: u64,
    calendar_sha256: String,
}
pub fn inspect(output: &Path, expected: &Pin) -> anyhow::Result<Value> {
    inspect_facts(output, &expected.sha256, expected.bytes, &expected.stop)
}
// The offline caller supplies externally attested FACTS, never a minted Pin.
pub(super) fn inspect_facts(
    output: &Path,
    sha: &str,
    size: u64,
    stop: &StopWitness,
) -> anyhow::Result<Value> {
    let bytes = read(&output.join("completion.candidate.json"), 2 * 1024 * 1024)?;
    ensure!(
        size == bytes.len() as u64 && sha == crate::seed::digest(&bytes),
        "completion external pin"
    );
    let done: Completion =
        serde_json::from_value(crate::primary::json::parse(std::str::from_utf8(&bytes)?)?)?;
    ensure!(
        done.schema == SCHEMA
            && done.artifact_publication == "UNPUBLISHED_CANDIDATE"
            && done.implementation_sha256 == implementation_sha256()?
            && done.model_worker_joined
            && done.source_tasks_joined
            && !done.full_session_qualified
            && !done.operational_activation
            && !done.real_orders,
        "completion schema/joins/closed surfaces"
    );
    done.stop.validate()?;
    stop.validate()?;
    ensure!(
        stop.requested_at_ms == done.stop.requested_at_ms
            && stop.reason == done.stop.reason
            && stop.budget_ms == done.stop.budget_ms
            && stop.joined_at_ms >= done.stop.joined_at_ms
            && stop.elapsed_ms >= done.stop.elapsed_ms,
        "actual parent artifact join witness"
    );
    ensure!(
        done.sources.iter().all(|s| s.canonical <= 101),
        "source count bound"
    );
    ensure!(file_pins(output)? == done.files, "stable artifact pins");
    let manifest: Manifest = serde_json::from_slice(&read(
        &output.join("model-manifest.json"),
        finam_shadow_models::local::contract::MAX_MANIFEST_BYTES as u64,
    )?)?;
    ensure!(manifest.sha256()? == done.manifest_sha256, "manifest pin");
    for b in &done.bindings {
        let seed = manifest
            .seeds
            .iter()
            .find(|s| s.binding.instrument == b.instrument.symbol())
            .context("source seed")?;
        ensure!(b.seed_len == seed.history.len() as u64, "seed frontier");
    }
    let inbox = Inbox::inspect(&output.join("canonical.sqlite"), manifest.clone())?;
    let models = Journal::inspect(&output.join("models.sqlite"), manifest.clone())?;
    let events = events(&read(&output.join("separated-control.jsonl"), MAX_FILE)?)?;
    let result = verify(&done, &manifest, &inbox, &models, &events)?;
    ensure!(
        file_pins(output)? == done.files
            && read(&output.join("completion.candidate.json"), 2 * 1024 * 1024)? == bytes,
        "post-inspection immutable pins"
    );
    Ok(result)
}
pub(super) fn events(bytes: &[u8]) -> anyhow::Result<Vec<Value>> {
    ensure!(bytes.last() == Some(&b'\n'), "control partial row");
    let mut head = "0".repeat(64);
    let mut rows = Vec::new();
    for line in bytes.split(|b| *b == b'\n').filter(|r| !r.is_empty()) {
        ensure!(
            line.len() <= 2 * 1024 * 1024 && rows.len() < 100_000,
            "control bounds"
        );
        let r = crate::primary::json::parse(std::str::from_utf8(line)?)?;
        let p = &r["payload"];
        ensure!(
            p["sequence"] == rows.len()
                && p["previous_sha256"] == head
                && r["sha256"] == crate::seed::digest(&serde_json::to_vec(p)?),
            "control chain"
        );
        head = r["sha256"].as_str().context("control hash")?.into();
        rows.push(p.clone());
    }
    ensure!(
        rows.first().is_some_and(|r| r["kind"] == "admission")
            && rows
                .last()
                .is_some_and(|r| r["kind"] == "source_model_joined"),
        "complete joined control"
    );
    Ok(rows)
}
fn verify(
    done: &Completion,
    m: &Manifest,
    inbox: &Value,
    models: &Value,
    events: &[Value],
) -> anyhow::Result<Value> {
    ensure!(
        !done.bindings.is_empty()
            && done.bindings.len() <= 3
            && done.sources.len() == done.bindings.len(),
        "source set"
    );
    let mut seen = std::collections::BTreeSet::new();
    let mut lanes = Vec::new();
    for row in &events[1..events.len() - 1] {
        if row["kind"] == "entry_input_receipt" {
            let receipt: inputs::InputReceipt = serde_json::from_value(row["data"].clone())?;
            receipt.validate()?;
            ensure!(
                events
                    .iter()
                    .filter(|r| r["kind"] == "entry_input_receipt")
                    .count()
                    == 1,
                "one entry input receipt"
            );
            continue;
        }
        ensure!(
            matches!(
                row["kind"].as_str(),
                Some(
                    "transport"
                        | "snapshot"
                        | "md_publication_intent"
                        | "md_checked_readback"
                        | "md_source_advanced"
                        | "consumer_cursor_checked"
                        | "source_finished"
                        | "model_worker_terminal"
                        | "source_result"
                )
            ) && done
                .bindings
                .iter()
                .any(|b| serde_json::to_value(b.instrument).unwrap() == row["data"]["instrument"]),
            "closed source control inventory"
        );
    }
    let calendars = source::calendars(done, m, events)?;
    let joined = events.last().unwrap();
    ensure!(
        joined["data"]["stop"] == serde_json::to_value(&done.stop)?
            && joined["data"]["sources"] == serde_json::to_value(&done.sources)?
            && joined["data"]["model_worker_joined"] == true
            && joined["data"]["source_tasks_joined"] == true,
        "join event"
    );
    for b in &done.bindings {
        ensure!(
            seen.insert(b.instrument)
                && b.first == m.freeze_at_ms
                && b.required.len() == 101
                && b.required
                    .iter()
                    .enumerate()
                    .all(|(n, t)| *t == b.first + n as i64 * 600_000)
                && b.eod_ms >= b.first + 101 * 600_000
                && b.deadline > b.first
                && b.uncertainty_ms <= 100,
            "independent model grid"
        );
        let seed = m
            .seeds
            .iter()
            .find(|s| s.binding.instrument == b.instrument.symbol())
            .context("seed")?;
        ensure!(b.seed_len == seed.history.len() as u64, "seed frontier");
        let source = done
            .sources
            .iter()
            .filter(|s| s.instrument == b.instrument)
            .collect::<Vec<_>>();
        ensure!(source.len() == 1, "exact source result");
        let source = source[0];
        let report = events
            .iter()
            .filter(|e| {
                e["kind"] == "source_result"
                    && e["data"]["instrument"] == serde_json::to_value(b.instrument).unwrap()
            })
            .collect::<Vec<_>>();
        ensure!(report.len() == 1, "source report");
        let fact = SourceFacts::from_report(b.instrument, &report[0]["data"]["report"])?;
        ensure!(
            serde_json::to_value(fact)? == serde_json::to_value(source)?,
            "recomputed source facts"
        );
        let lane = inbox["lanes"]
            .as_array()
            .context("inbox lanes")?
            .iter()
            .find(|l| l["instrument"] == b.instrument.symbol())
            .context("inbox lane")?;
        let rows = lane["records"].as_array().context("inbox records")?;
        let consumed = lane["consumed"].as_u64().context("consumer cursor")?;
        let (source_slots, qualified_acks) =
            verify_lane(b, rows, consumed, models, events, done.stop.joined_at_ms)?;
        let protocol_accounted =
            source::validate(b, &calendars[&b.instrument], source, rows, events, done)?;
        ensure!(
            source.canonical == source_slots,
            "native source final count"
        );
        let eod = source.exit == supervisor::Exit::Eod
            && source.io_joined
            && source.finalized
            && source.resolved
            && protocol_accounted
            && !done.root_stopped
            && source.completion.as_ref().is_some_and(|c| {
                c.calendar_eod_trigger
                    && c.clock_consistent
                    && c.continuity_resolved
                    && c.recovery_resolved
                    && c.eod_check_at_ms == b.eod_ms
                    && c.config_sha256 == b.config
                    && c.calendar_sha256 == b.calendar_sha256
                    && c.schema_version == 1
                    && (1..=15000).contains(&c.stop_budget_ms)
                    && c.socket_drained
                    && c.http_drained
                    && c.writer_drained
                    && c.fault_free
                    && (i128::from(c.joined_at_ms)
                        - i128::from(c.stop_started_at_ms)
                        - i128::from(c.elapsed_stop_ms))
                    .unsigned_abs()
                        <= 100
                    && c.stop_started_at_ms >= b.eod_ms
                    && c.elapsed_stop_ms <= c.stop_budget_ms
                    && c.joined_at_ms >= c.stop_started_at_ms
            });
        let states = models["states"]
            .as_array()
            .context("model states")?
            .iter()
            .filter(|s| {
                s["arm"]
                    .as_str()
                    .is_some_and(|a| a.starts_with(&format!("{}/", b.instrument.symbol())))
            })
            .collect::<Vec<_>>();
        ensure!(states.len() == 2, "two model arms");
        let arms = states
            .iter()
            .map(|s| {
                json!({"arm":s["arm"],"semantic_eod_complete":eod && source_slots==101
            && consumed==b.seed_len+101 && qualified_acks==101 && s["ready"]==true && s["full_grid_flat"]==true,
            "observed_clean_session":false})
            })
            .collect::<Vec<_>>();
        lanes.push(json!({"instrument":b.instrument,"source_slots":source_slots,
            "calendar_verified":true,"source_protocol_accounted":protocol_accounted,
            "qualified_consumer_slots":qualified_acks,"unqualified_or_pending_acks":consumed-b.seed_len-qualified_acks,
            "consumer_slots":consumed-b.seed_len,"md_eod_complete":eod && source_slots==101,"models":arms}));
    }
    ensure!(
        events
            .iter()
            .filter(|e| e["kind"] == "source_result")
            .count()
            == seen.len(),
        "extra source result"
    );
    for input in models["inputs"].as_array().context("model inputs")? {
        let symbol = input["candle"]["instrument"]
            .as_str()
            .context("model symbol")?;
        ensure!(
            done.bindings
                .iter()
                .any(|b| b.instrument.symbol() == symbol),
            "inactive model source"
        );
        let lane = inbox["lanes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["instrument"] == symbol)
            .context("model inbox")?;
        let seq = input["candle"]["source_sequence"]
            .as_u64()
            .context("model sequence")?;
        let consumed = lane["consumed"].as_u64().context("cursor")?;
        let row = lane["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["candle"]["source_sequence"] == seq)
            .context("model canonical absent")?;
        ensure!(
            row["candle"] == input["candle"] && seq <= consumed + 1,
            "unacked exact result/source prefix"
        );
        ensure!(
            events.iter().any(|e| e["kind"] == "md_source_advanced"
                && e["data"]["sequence"] == seq
                && e["data"]["instrument"].as_str().is_some_and(|i| done
                    .bindings
                    .iter()
                    .any(|b| serde_json::to_value(b.instrument).unwrap() == i
                        && b.instrument.symbol() == symbol))),
            "model without native advance"
        );
    }
    Ok(
        json!({"schema":"finam.shadow.separated-readback.v1","status":"COMPONENT_PREFIX_VERIFIED",
        "lanes":lanes,"full_session_qualified":false,"observed_clean_session":false,
        "operational_activation":false,"real_orders":false,"scope":"serialized_component_evidence_not_runtime_admission"}),
    )
}
fn verify_lane(
    b: &BindingDto,
    rows: &[Value],
    consumed: u64,
    models: &Value,
    events: &[Value],
    joined_at_ms: i64,
) -> anyhow::Result<(u64, u64)> {
    use finam_shadow_models::local::contract::Candle;
    let key = serde_json::to_value(b.instrument)?;
    let mut qualified_acks = 0u64;
    let advances = events
        .iter()
        .filter(|e| e["kind"] == "md_source_advanced" && e["data"]["instrument"] == key)
        .collect::<Vec<_>>();
    ensure!(
        advances.len() <= rows.len() && rows.len() <= 101 && rows.len() <= advances.len() + 1,
        "source append/advance frontier"
    );
    ensure!(
        consumed >= b.seed_len && consumed <= b.seed_len + advances.len() as u64,
        "source last cursor"
    );
    for (n, row) in rows.iter().enumerate() {
        let c: Candle = serde_json::from_value(row["candle"].clone())?;
        let finam_shadow_models::local::contract::Construction::DeclaredCanonicalProjectionV1 {
            ref provenance,
            ..
        } = c.construction
        else {
            anyhow::bail!("native projection");
        };
        let hash = provenance["source_receipt_sha256"]
            .as_str()
            .context("source receipt")?;
        recovery::checked_prefix_projection(&c, hash).map_err(anyhow::Error::from)?;
        ensure!(
            c.start_ms == b.first + n as i64 * 600_000
                && provenance["canonical_receipt"]["config_sha256"] == b.config
                && provenance["canonical_receipt"]["policy_sha256"]
                    == b.policy
                        .fingerprint()
                        .map_err(|_| anyhow::anyhow!("policy"))?,
            "projection binding"
        );
        let intent = events
            .iter()
            .filter(|e| {
                e["kind"] == "md_publication_intent"
                    && e["data"]["instrument"] == key
                    && e["data"]["candle"]["source_sequence"] == c.source_sequence
            })
            .collect::<Vec<_>>();
        ensure!(
            intent.len() == 1
                && intent[0]["data"]["candle"] == row["candle"]
                && intent[0]["data"]["source_sha256"] == hash,
            "source intent"
        );
        if n < advances.len() {
            let a = advances[n];
            let readbacks = events
                .iter()
                .filter(|e| {
                    e["kind"] == "md_checked_readback"
                        && e["data"]["instrument"] == key
                        && e["data"]["sequence"] == c.source_sequence
                })
                .collect::<Vec<_>>();
            ensure!(
                readbacks.len() == 1
                    && readbacks[0]["data"]["input_sha256"] == c.sha256()?
                    && readbacks[0]["sequence"].as_u64() > intent[0]["sequence"].as_u64()
                    && readbacks[0]["sequence"].as_u64() < a["sequence"].as_u64(),
                "MD durable readback before advance"
            );
            ensure!(
                a["data"]["sequence"] == c.source_sequence
                    && a["data"]["slot"] == n + 1
                    && a["data"]["source_sha256"] == hash
                    && a["sequence"].as_u64() > intent[0]["sequence"].as_u64(),
                "source advance"
            );
            let at = a["data"]["at_ms"]
                .as_i64()
                .context("source advance clock")?;
            ensure!(
                at >= c.source_processed_ms
                    && at < b.deadline
                    && at
                        >= readbacks[0]["data"]["at_ms"]
                            .as_i64()
                            .context("MD readback clock")?,
                "source advance clocks"
            );
        }
        if c.source_sequence <= consumed {
            let input = models["inputs"]
                .as_array()
                .context("model inputs")?
                .iter()
                .find(|r| {
                    r["candle"]["instrument"] == c.instrument
                        && r["candle"]["source_sequence"] == c.source_sequence
                })
                .context("ACK model input")?;
            let ack = &row["delivery"];
            ensure!(
                input["candle"] == row["candle"]
                    && ack["revision"] == input["revision"]
                    && ack["input_sha256"] == c.sha256()?,
                "ACK SQL exact readback"
            );
            let result_ids = models["results"]
                .as_array()
                .context("results")?
                .iter()
                .filter(|r| r["input_sha256"] == ack["input_sha256"])
                .map(|r| r["result_id"].clone())
                .collect::<Vec<_>>();
            ensure!(
                ack["result_ids"] == serde_json::to_value(result_ids)?,
                "ACK outcomes"
            );
            let cursor = events
                .iter()
                .filter(|e| {
                    e["kind"] == "consumer_cursor_checked"
                        && e["data"]["instrument"] == key
                        && e["data"]["sequence"] == c.source_sequence
                })
                .collect::<Vec<_>>();
            let fact: finam_shadow_models::local::inbox::AckRecord =
                serde_json::from_value(row["ack"].clone())
                    .context("durable native ACK outbox absent")?;
            fact.validate()?;
            let due = if n == 100 {
                b.eod_ms
            } else {
                c.end_ms + 2000 - b.uncertainty_ms as i64 + 1
            };
            ensure!(
                fact.intent.deadline_ms == due.min(b.deadline)
                    && fact.intent.started.at_ms >= c.durable_ms
                    && fact.intent.started.at_ms
                        >= advances[n]["data"]["at_ms"]
                            .as_i64()
                            .context("source clock")?,
                "ACK intent original deadline/causality"
            );
            // Exact outbox materialization may be retried. It is not a second
            // ACK/model effect and never contributes another qualified slot.
            for event in cursor {
                let outcome = fact
                    .outcome
                    .as_ref()
                    .context("event before durable ACK outcome")?;
                let at = outcome.completed.at_ms;
                let recorded = event["data"]["recorded_at_ms"]
                    .as_i64()
                    .context("cursor record clock")?;
                ensure!(
                    event["data"]["receipt"] == *ack
                        && event["data"]["ack"] == row["ack"]
                        && event["data"]["at_ms"] == at
                        && recorded >= at
                        && recorded <= joined_at_ms
                        && event["sequence"].as_u64() > advances[n]["sequence"].as_u64(),
                    "ACK outbox causal materialization"
                );
            }
            // Missing materialization/pending outcome is truthful retained
            // evidence, never an invented LIVE ACK or whole-group corruption.
            if fact.qualified() {
                qualified_acks += 1;
            }
        }
    }
    Ok((advances.len() as u64, qualified_acks))
}
