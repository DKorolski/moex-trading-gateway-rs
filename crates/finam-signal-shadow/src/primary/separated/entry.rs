//! Explicit operational entry. No resume, JSON-to-Pin conversion or auto-start.
use super::*;
use supervisor::Finished;

pub async fn run(
    group: Separated,
    auth: Arc<crate::auth::AuthLifecycle>,
    clients: BTreeMap<ShadowInstrument, Arc<broker_finam::Stage8bP1fO2GetOnlyClientV1>>,
) -> anyhow::Result<Value> {
    let output = group.output.clone();
    let context = context(&group)?;
    let finished = group.run(auth, clients).await?;
    finish(&output, context, finished)
}

pub(super) fn context(group: &Separated) -> anyhow::Result<Value> {
    let bindings = group
        .shared
        .bindings
        .iter()
        .map(|(i, b)| {
            json!({"instrument":i,"config_sha256":b.config,"account_sha256":b.account_sha256,
            "deadline_ms":b.deadline})
        })
        .collect::<Vec<_>>();
    // Fresh directory admission already prevents reuse. Hash, never print,
    // the local path. Identity is not a secret and grants no authorization.
    let identity = json!({"mode":"separated_md_model_v1","manifest_sha256":group.shared.manifest.sha256()?,
        "bindings":bindings,"started_at_ms":crate::timing::now_ms(),"process_id":std::process::id(),
        "output_path_sha256":crate::seed::digest(group.output.as_os_str().as_encoded_bytes())});
    Ok(json!({"run_id":crate::seed::digest(&serde_json::to_vec(&identity)?),"identity":identity}))
}

pub(super) fn finish(output: &Path, context: Value, finished: Finished) -> anyhow::Result<Value> {
    finish_observed(output, context, finished, || {})
}
fn finish_observed(
    output: &Path,
    context: Value,
    finished: Finished,
    after_fsync: impl Fn(),
) -> anyhow::Result<Value> {
    ensure!(
        finished.source_tasks_joined
            && finished.model_worker_joined
            && finished.artifact_writer_joined
            && finished.failure.is_none(),
        "unjoined/failed entry"
    );
    let pin = finished.completion.context("no parent-issued completion")?;
    let started = Instant::now();
    let check_budget = || -> anyhow::Result<()> {
        let now = crate::timing::now_ms();
        ensure!(
            now >= pin.stop().joined_at_ms
                && i128::from(now) - i128::from(pin.stop().requested_at_ms)
                    <= i128::from(pin.stop().budget_ms),
            "parent export wall deadline"
        );
        ensure!(
            u128::from(pin.stop().elapsed_ms) + started.elapsed().as_millis()
                <= u128::from(pin.stop().budget_ms),
            "parent export exceeds original STOP budget"
        );
        Ok(())
    };
    check_budget()?;
    // Save the authentic parent witness, not a second full DB audit in STOP.
    // Matching semantic readback remains a separate library/review gate.
    // There is deliberately no file-only command that can re-mint this Pin.
    let candidate = reader::read(&output.join("completion.candidate.json"), 2 * 1024 * 1024)?;
    ensure!(
        candidate.len() as u64 == pin.bytes() && crate::seed::digest(&candidate) == pin.sha256(),
        "parent candidate exact pin"
    );
    let code = 2;
    let record = json!({"schema":"finam.shadow.separated-parent-record.v1",
        "publication":"UNPUBLISHED_PARENT_RECORD","context":context,"parent_witness":pin,
        "matching_readback_performed":false,"intended_exit_code":code,
        "observed_clean_session":false,"current_alor_parity":false,"real_orders":false});
    let bytes = serde_json::to_vec(&record)?;
    ensure!(bytes.len() <= 2 * 1024 * 1024, "parent record bound");
    check_budget()?;
    let path = output.join("parent-result.candidate.json");
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    File::open(output)?.sync_all()?;
    ensure!(
        reader::read(&path, 2 * 1024 * 1024)? == bytes,
        "parent record exact readback"
    );
    after_fsync();
    check_budget()?;
    // No further disk publication. This small stdout receipt must be retained
    // by the outer executor together with its actual process/cgroup exit.
    Ok(json!({"schema":"finam.shadow.separated-entry-result.v1",
        "status":"SEPARATED_JOINED_SNAPSHOT",
        "run_id":record["context"]["run_id"],"parent_record_sha256":crate::seed::digest(&bytes),
        "parent_record_bytes":bytes.len(),"exit_code":code,
        "export_elapsed_ms":started.elapsed().as_millis(),"stop":pin.stop(),
        "requires_outer_exit_witness":true,"full_session_qualified":false,
        "observed_clean_session":false,"real_orders":false}))
}

#[cfg(test)]
pub(super) fn finish_over_budget(
    output: &Path,
    context: Value,
    finished: Finished,
) -> anyhow::Result<Value> {
    let budget = finished.completion.as_ref().unwrap().stop().budget_ms;
    finish_observed(output, context, finished, || {
        std::thread::sleep(std::time::Duration::from_millis(budget + 1))
    })
}
