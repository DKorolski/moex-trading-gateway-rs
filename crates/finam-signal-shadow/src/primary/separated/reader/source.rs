//! Independent calendar re-admission and source protocol/accounting linkage.
//! File checks never reconstruct physical owner or restart authority.
use super::*;
use crate::primary::calendar::{self, AdmittedCalendar, CalendarBinding, CalendarInputs};
use broker_finam::sparse_m10::{
    AdmittedClosedM1Snapshot, ClosedM1RequestPlan, ClosedM1SnapshotEvidenceV1,
};

pub(super) fn stamp(v: &Value, key: &str) -> anyhow::Result<i64> {
    v[key]
        .as_i64()
        .with_context(|| format!("source clock: {key}"))
}
fn unique<'a>(events: &'a [Value], name: &str) -> anyhow::Result<&'a Value> {
    let found = events
        .iter()
        .filter(|e| e["event"] == name)
        .collect::<Vec<_>>();
    ensure!(found.len() == 1, "exactly one {name}");
    Ok(found[0])
}
fn transports(b: &BindingDto, rows: &[Value]) -> Vec<Value> {
    let i = serde_json::to_value(b.instrument).unwrap();
    rows.iter()
        .filter(|r| r["kind"] == "transport" && r["data"]["instrument"] == i)
        .map(|r| r["data"]["event"].clone())
        .collect()
}
pub(super) fn calendars(
    done: &Completion,
    manifest: &Manifest,
    rows: &[Value],
) -> anyhow::Result<BTreeMap<ShadowInstrument, AdmittedCalendar>> {
    let admission = &rows[0]["data"];
    ensure!(
        admission["manifest_sha256"] == manifest.sha256()?
            && admission["schema"] == "finam.shadow.separated-source.v1"
            && admission["full_session_qualified"] == false
            && admission["real_orders"] == false,
        "source admission binding"
    );
    let prep = &admission["admission"];
    let mut result = BTreeMap::new();
    if done.bindings.len() == 1 && done.bindings[0].instrument == ShadowInstrument::Imoexf {
        let b = &done.bindings[0];
        ensure!(
            prep["schema"] == "finam.shadow.separated-imoexf-admission.v1",
            "IMOEXF admission"
        );
        let config: crate::primary::WsPrimaryConfig =
            serde_json::from_value(prep["source_config"].clone())?;
        let plan: crate::primary::models_entry::ModelPlan =
            serde_json::from_value(prep["model_plan"].clone())?;
        plan.validate(&config)?;
        let receipt = &prep["receipt"];
        let entry = &receipt["entry"];
        let deadline = match plan.stop {
            crate::primary::models_entry::StopMode::Bounded { stop_at_ms } => stop_at_ms,
            crate::primary::models_entry::StopMode::ModelEod => config.base.run_deadline_utc_ms,
        };
        ensure!(
            config
                .fingerprint()
                .map_err(|_| anyhow::anyhow!("source config"))?
                == b.config
                && entry["config_sha256"] == b.config
                && entry["startup"] == "fresh_session"
                && entry["history_proves_live_readiness"] == false
                && entry["broker_execution"] == false
                && receipt["manifest_sha256"] == manifest.sha256()?
                && receipt["model_plan_sha256"] == crate::primary::models_entry::hash(&plan)?
                && b.deadline == deadline
                && b.uncertainty_ms == config.base.clock_uncertainty_ms
                && b.stop_timeout_ms == config.base.stop_timeout_ms
                && serde_json::to_value(&b.policy)? == serde_json::to_value(&config.primary)?,
            "exact IMOEXF admission/config"
        );
        let events = transports(b, rows);
        let recorded = &unique(&events, "primary_calendar_bound")?["evidence"];
        let (binding, inputs, at) = calendar_material(recorded)?;
        let calendar = calendar::admit(
            &config,
            binding,
            CalendarInputs {
                model_day: inputs[0].as_bytes(),
                raw_calendar: inputs[1].as_bytes(),
                mapping: inputs[2].as_bytes(),
            },
            at,
        )
        .map_err(|e| anyhow::anyhow!("calendar admission: {e:?}"))?;
        ensure!(
            entry["calendar_sha256"] == calendar.sha256(),
            "entry calendar"
        );
        result.insert(b.instrument, calendar);
    } else {
        let (plan, configs, calendars) =
            crate::primary::additional_models::reader::check_preparation(prep, manifest)?;
        ensure!(done.bindings.len() == 2, "exact USD/RI source set");
        for b in &done.bindings {
            ensure!(
                configs.get(&b.instrument) == Some(&b.config)
                    && b.deadline == plan.stop_at_ms
                    && b.uncertainty_ms == 100
                    && b.stop_timeout_ms == 1000
                    && b.policy
                        == crate::primary::PrimaryPolicy {
                            delivery:
                                crate::primary::DeliveryPolicy::ObservedBoWsHistoricalRecoveryV8,
                            ..Default::default()
                        },
                "exact USD/RI runtime binding"
            );
        }
        result = calendars;
    }
    for b in &done.bindings {
        let calendar = result
            .get(&b.instrument)
            .context("independent source calendar")?;
        let events = transports(b, rows);
        let event = unique(&events, "primary_calendar_bound")?;
        ensure!(
            event["evidence"] == calendar.evidence()
                && b.calendar_sha256 == calendar.sha256()
                && b.required == calendar.required()
                && b.first == calendar.required()[0]
                && b.eod_ms == calendar.eod_check_at_ms(),
            "calendar independently reconstructed"
        );
        calendar
            .validate_entry(stamp(event, "bound_at_ms")?)
            .map_err(|e| anyhow::anyhow!("calendar bind window: {e:?}"))?;
    }
    Ok(result)
}
fn calendar_material(e: &Value) -> anyhow::Result<(CalendarBinding, [String; 3], i64)> {
    Ok((
        serde_json::from_value(e["binding"].clone())?,
        [
            e["model_day_raw_json"]
                .as_str()
                .context("model inventory")?
                .into(),
            e["raw_calendar_raw_json"]
                .as_str()
                .context("raw schedule")?
                .into(),
            e["mapping_raw_json"].as_str().context("mapping")?.into(),
        ],
        stamp(e, "admitted_at_ms")?,
    ))
}
fn snapshot(i: ShadowInstrument, d: &Value) -> anyhow::Result<AdmittedClosedM1Snapshot> {
    let evidence: ClosedM1SnapshotEvidenceV1 = serde_json::from_value(d["evidence"].clone())?;
    let plan = ClosedM1RequestPlan::new(
        evidence.start,
        evidence.end,
        evidence.parts.iter().map(|p| p.end).collect(),
    )
    .map_err(|e| anyhow::anyhow!("snapshot plan: {e:?}"))?;
    let at =
        chrono::DateTime::from_timestamp_millis(stamp(d, "at_ms")?).context("snapshot clock")?;
    plan.preflight(at)
        .map_err(|e| anyhow::anyhow!("snapshot preflight: {e:?}"))?;
    let source = AdmittedClosedM1Snapshot::admit_for(i, evidence, &plan, at)
        .map_err(|e| anyhow::anyhow!("snapshot admission: {e:?}"))?;
    ensure!(d["sha256"] == source.sha256(), "snapshot original hash");
    Ok(source)
}
pub(super) fn validate(
    b: &BindingDto,
    calendar: &AdmittedCalendar,
    source: &SourceFacts,
    canonical: &[Value],
    rows: &[Value],
    done: &Completion,
) -> anyhow::Result<bool> {
    let key = serde_json::to_value(b.instrument)?;
    let events = transports(b, rows);
    let mut generation = 0u64;
    let mut lineage = super::lineage::Lineage::default();
    let mut sent = 0i64;
    let mut clock = stamp(unique(&events, "primary_calendar_bound")?, "bound_at_ms")?;
    let mut sources = BTreeMap::new();
    let mut publications = 0usize;
    for row in rows.iter().filter(|r| r["data"]["instrument"] == key) {
        let d = &row["data"];
        let kind = row["kind"].as_str().context("source control kind")?;
        if matches!(kind, "transport" | "snapshot" | "md_publication_intent") {
            let at = stamp(d, "at_ms")?;
            ensure!(at >= clock, "per-source control chronology");
            clock = at;
        }
        match kind {
            "transport" => {
                let e = &d["event"];
                lineage.event(e)?;
                if e["event"] == "primary_subscription_sent" {
                    let first = generation == 0;
                    generation = lineage.bound();
                    sent = stamp(e, "sent_at_ms")?;
                    ensure!(
                        e["generation"] == generation
                            && e["provider_ack"] == false
                            && e["auth_generation"].as_u64().is_some_and(|g| g > 0)
                            && sent <= clock,
                        "physical subscription lineage/auth"
                    );
                    if first {
                        calendar
                            .validate_entry(sent)
                            .map_err(|e| anyhow::anyhow!("subscription entry: {e:?}"))?;
                    }
                }
            }
            "snapshot" => {
                let s = snapshot(b.instrument, d)?;
                ensure!(
                    s.evidence().start.timestamp_millis() >= calendar.reference_start_ms()
                        && s.evidence().end.timestamp_millis() <= b.deadline,
                    "snapshot calendar range"
                );
                sources.insert(s.sha256().to_owned(), s);
            }
            "md_publication_intent" => {
                let candle: finam_shadow_models::local::contract::Candle =
                    serde_json::from_value(d["candle"].clone())?;
                // Construction is a tagged enum: use the typed provenance.
                let finam_shadow_models::local::contract::Construction::DeclaredCanonicalProjectionV1 {provenance:p,..} = &candle.construction else {
                    anyhow::bail!("native source projection");
                };
                let r = &p["canonical_receipt"];
                ensure!(
                    generation > 0
                        && r["generation"] == generation
                        && r["subscribed_at_ms"] == sent
                        && stamp(r, "canonical_ready_at_ms")? <= clock
                        && candle.start_ms == b.first + publications as i64 * 600_000
                        && r["source_frame_sha256"]
                            .as_array()
                            .is_some_and(|v| v.iter().all(|h| h.as_str().is_some_and(|s| s.len()
                                == 64
                                && s.bytes().all(|c| c.is_ascii_hexdigit())))),
                    "source receipt/subscription/chronology"
                );
                match r["origin"].as_str().context("canonical origin")? {
                    "WS_LIVE" | "WS_RECOVERY_BACKFILL" => {
                        ensure!(
                            p["rest_evidence"].is_null()
                                && r["rest_snapshot_sha256"].is_null()
                                && r["proof_received_at_ms"].is_null()
                                && r["actual_m1"].as_array().is_some_and(|v| v.len() == 10)
                                && r["source_frame_sha256"]
                                    .as_array()
                                    .is_some_and(|v| v.len() == 10)
                                && stamp(r, "boundary_received_at_ms")? >= candle.end_ms
                                && stamp(r, "boundary_received_at_ms")?
                                    + b.policy.close_grace_ms as i64
                                    <= candle.durable_ms,
                            "WS canonical proof"
                        );
                    }
                    "REST_EXCEPTION" | "RECOVERY_BACKFILL" => {
                        let h = r["rest_snapshot_sha256"]
                            .as_str()
                            .context("REST source hash")?;
                        let retained;
                        let s = if !p["rest_evidence"].is_null() {
                            retained = snapshot(
                                b.instrument,
                                &json!({"sha256":h,"evidence":p["rest_evidence"],"at_ms":clock}),
                            )?;
                            &retained
                        } else {
                            sources.get(h).context("retained REST source")?
                        };
                        let bars: Vec<broker_core::event::Bar> =
                            serde_json::from_value(r["actual_m1"].clone())?;
                        s.verify_selection(
                            chrono::DateTime::from_timestamp_millis(candle.start_ms).unwrap(),
                            &bars,
                        )
                        .map_err(|e| {
                            anyhow::anyhow!("original REST bars versus canonical: {e:?}")
                        })?;
                    }
                    _ => anyhow::bail!("unknown canonical origin"),
                }
                if r["origin"] == "WS_LIVE" || r["origin"] == "REST_EXCEPTION" {
                    ensure!(
                        candle.durable_ms >= candle.end_ms
                            && candle.durable_ms - candle.end_ms + b.uncertainty_ms as i64 <= 2000,
                        "source LIVE budget"
                    );
                } else {
                    let rr = &p["recovery_receipt"];
                    ensure!(
                        rr["virtual_callback_at_ms"] == candle.end_ms
                            && stamp(rr, "replay_deadline_ms")? >= candle.durable_ms
                            && stamp(rr, "replay_deadline_ms")? <= b.deadline,
                        "recovery history budget"
                    );
                    if r["origin"] == "RECOVERY_BACKFILL" {
                        let requests = events
                            .iter()
                            .filter(|e| {
                                e["event"] == "primary_recovery_request_issued"
                                    && e["ticket_sha256"] == rr["recovery_plan_sha256"]
                            })
                            .collect::<Vec<_>>();
                        ensure!(requests.len() == 1, "exact historical REST request");
                        let request = requests[0];
                        ensure!(
                            request["generation"] == generation
                                && request["scope"]["episode"] == rr["episode"]
                                && request["maximum_reads"].is_null()
                                && request["calendar_sha256"] == b.calendar_sha256
                                && stamp(request, "cutover_ms")? >= candle.end_ms
                                && stamp(request, "issued_at_ms")? <= candle.durable_ms
                                && stamp(request, "deadline_ms")? >= candle.durable_ms,
                            "REST replay request lineage/budget"
                        );
                    } else {
                        let selected = events
                            .iter()
                            .filter(|e| {
                                e["event"] == "primary_ws_historical_source_selected"
                                    && e["source_sha256"] == d["source_sha256"]
                            })
                            .collect::<Vec<_>>();
                        ensure!(selected.len() == 1, "exact historical WS selection");
                        let selected = selected[0];
                        let gap = events
                            .iter()
                            .filter(|e| {
                                e["event"] == "primary_ws_data_gap_authorized"
                                    && e["label_ms"] == candle.start_ms
                                    && e["generation"] == generation
                            })
                            .collect::<Vec<_>>();
                        let versions = rr["versions"]
                            .as_array()
                            .context("historical WS versions")?;
                        ensure!(
                            gap.len() == 1
                                && gap[0]["physical_owner_bound"] == true
                                && gap[0]["subscribed_at_ms"] == sent
                                && gap[0]["data_gap_at_ms"] == rr["data_gap_at_ms"]
                                && selected["generation"] == generation
                                && selected["episode"] == rr["episode"]
                                && selected["physical_reconnect"] == false
                                && selected["ws_witness"]["versions"] == rr["versions"]
                                && rr["processing_mode"] == "BACKFILL_REPLAY"
                                && rr["timeliness"] == "LATE"
                                && rr["broker_execution"] == false
                                && rr["source_transport"] == "WS"
                                && stamp(rr, "data_gap_at_ms")?
                                    > candle.end_ms + 2000 - b.uncertainty_ms as i64
                                && versions.len() == 10
                                && versions.iter().all(|v| v["generation"] == generation
                                    && v["first_received_at_ms"]
                                        .as_i64()
                                        .is_some_and(|t| t >= sent)
                                    && v["last_changed_at_ms"]
                                        .as_i64()
                                        .is_some_and(|t| t <= candle.durable_ms)),
                            "historical WS authority/versions"
                        );
                    }
                }
                let bars: Vec<broker_core::event::Bar> =
                    serde_json::from_value(r["actual_m1"].clone())?;
                let aggregate = broker_core::canonical_m1::aggregate_m1_window(
                    &b.instrument.instrument(),
                    chrono::DateTime::from_timestamp_millis(candle.start_ms)
                        .context("canonical label")?,
                    &bars,
                )
                .map_err(|e| anyhow::anyhow!("canonical math: {e:?}"))?;
                let mut bar = crate::primary::cache::runtime_bar(&aggregate.provisional_bar)
                    .map_err(|e| anyhow::anyhow!("canonical bar: {e:?}"))?;
                if matches!(
                    r["origin"].as_str(),
                    Some("RECOVERY_BACKFILL" | "WS_RECOVERY_BACKFILL")
                ) {
                    bar.origin = broker_core::HybridRuntimeBarOrigin::Replay;
                }
                ensure!(
                    r["canonical_digest"]
                        == crate::input::canonical_digest(&bar)
                            .map_err(|e| anyhow::anyhow!("canonical digest: {e:?}"))?,
                    "source digest/origin"
                );
                publications += 1;
            }
            _ => (),
        }
    }
    ensure!(
        publications == canonical.len(),
        "source publication inventory"
    );
    let report = rows
        .iter()
        .find(|r| r["kind"] == "source_result" && r["data"]["instrument"] == key)
        .context("source report")?;
    if source.exit == supervisor::Exit::Failed && report["data"]["report"]["Ok"].is_null() {
        return Ok(false);
    }
    let r = &report["data"]["report"]["Ok"];
    let c = source.completion.as_ref().context("source completion")?;
    let shutdown = unique(&events, "primary_async_shutdown")?;
    if generation == 0 {
        ensure!(
            publications == 0
                && source.canonical == 0
                && source.io_joined
                && source.exit == supervisor::Exit::Stop
                && r["cause"] == "RequestedStop"
                && shutdown["cause"] == "RequestedStop"
                && shutdown["recovery"] == json!([]),
            "terminal initial unbound source"
        );
        // Continue all ordinary completion/shutdown checks; never credit EOD.
    }
    let starts = events
        .iter()
        .filter(|e| e["event"] == "primary_recovery_episode_started")
        .collect::<Vec<_>>();
    let episodes = shutdown["recovery"]
        .as_array()
        .context("recovery inventory")?;
    ensure!(starts.len() == episodes.len(), "recovery episode inventory");
    for (n, (start, ep)) in starts.iter().zip(episodes).enumerate() {
        ensure!(
            ep["episode"] == n as u64 + 1
                && ep["episode"] == start["audit"]["episode"]
                && ep["original"] == start["audit"]["original"]
                && ep["fault_observed_at_ms"] == start["audit"]["fault_observed_at_ms"]
                && ep["md"]["data_deadline_ms"] == b.deadline
                && stamp(ep, "deadline_ms")? <= b.deadline
                && stamp(ep, "deadline_ms")? > stamp(ep, "fault_observed_at_ms")?
                && lineage.final_generation(ep),
            "recovery original fault/ordinal/clock identity"
        );
        if ep["transport_unresolved"] == false
            && ep["canonical_unresolved"] == false
            && ep["terminal"].is_null()
        {
            ensure!(
                events
                    .iter()
                    .any(|e| e["event"] == "primary_recovery_episode_ready"
                        && e["audit"]["episode"] == ep["episode"]
                        && e["audit"]["generation"] == ep["generation"]
                        && e["audit"]["stage"] == "Ready"
                        && e["audit"]["transport_unresolved"] == false
                        && e["audit"]["canonical_unresolved"] == false),
                "actual recovery Ready witness"
            );
        }
    }
    let frontier = unique(&events, "primary_eod_prepared")?;
    ensure!(
        frontier["canonical_labels"] == source.canonical
            && frontier["calendar_sha256"] == calendar.sha256()
            && frontier["prepared"] == false,
        "native final frontier"
    );
    ensure!(
        c.config_sha256 == b.config
            && c.calendar_sha256 == calendar.sha256()
            && c.eod_check_at_ms == b.eod_ms
            && c.stop_budget_ms == b.stop_timeout_ms
            && c.stop_started_at_ms
                >= stamp(unique(&events, "primary_calendar_bound")?, "bound_at_ms")?
            && c.joined_at_ms >= c.stop_started_at_ms
            && c.joined_at_ms <= done.stop.joined_at_ms
            && c.elapsed_stop_ms <= c.stop_budget_ms
            && (i128::from(c.joined_at_ms)
                - i128::from(c.stop_started_at_ms)
                - i128::from(c.elapsed_stop_ms))
            .unsigned_abs()
                <= 100
            && !c.network_qualified
            && !c.cgroup_qualified
            && !c.model_prepared
            && !c.semantic_eod_passed
            && c.journal.is_none(),
        "native completion calendar/STOP/closed surfaces"
    );
    ensure!(
        shutdown["cause"] == r["cause"]
            && shutdown["http"] == r["http"]
            && shutdown["recovery"] == r["recovery"]
            && shutdown["unresolved_transport_fault"] == r["unresolved_transport_fault"]
            && shutdown["socket_drained"] == r["socket_drained"]
            && shutdown["http_drained"] == r["http_drained"]
            && r["socket_drained"] == c.socket_drained
            && r["http_drained"] == c.http_drained
            && r["writer_drained"] == c.writer_drained
            && shutdown["requested_calendar_eod"] == c.calendar_eod_trigger
            && shutdown["stop_started_at_ms"] == c.stop_started_at_ms
            && shutdown["full_session_qualified"] == false,
        "source shutdown/report linkage"
    );
    let wrapped = events
        .iter()
        .map(|event| json!({"event":event}))
        .collect::<Vec<_>>();
    super::facts::validate_policy(&b.policy, &wrapped, shutdown, c)
}
