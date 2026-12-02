#!/usr/bin/env python3
"""Reproducible local-only MD gates; starts and removes its own loopback Redis."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import tempfile
import time
import signal

ROOT = Path(__file__).resolve().parents[1]
GATES = [
    "real_redis_forgotten_receipt_duplicate_revision_and_corruption",
    "os_process_kill_then_restart_reads_exact_redis_prefix",
    "driver_http_ws_redis_reconnect_resync_and_restart",
    "actual_gateway_sigkill_restart_and_sigterm_join",
    "real_redis_committed_append_reply_loss_is_exactly_once",
    "driver_startup_stop_and_bad_history_never_claim_ready",
    "m10_redis_restore_prefix_terminal_and_eod_cross_validation",
    "actual_gateway_m10_session_restart_and_eod",
    "m10_calendar_hold_does_not_stop_m1_reconnect",
    "m10_atomic_inventory_cas_prevents_contradictory_commit",
    "m10_reopen_checks_interior_and_checkpoint_before_extension",
    "m10_http_barrier_detects_m1_arriving_during_rest",
    "refreshed_inventory_after_eod_is_explicit_conflict_without_rewrite",
    "m10_script_write_failure_never_exposes_uncheckpointed_slot",
    "stale_or_mixed_ws_proof_uses_real_rest_preparation",
    "persistent_missing_known_exhausts_original_600_second_budget",
    "stop_interrupts_both_candidate_rest_and_retry_sleep",
    "corrupt_retained_m1_is_not_candidate_retry_or_rest_fallback",
    "allowed_session_close_rebinds_but_unknown_error_and_binary_hold",
    "protocol_hold_does_not_stop_healthy_peer_worker",
    "temporarily_incomplete_rest_converges_without_rewriting_known",
    "inventory_regression_between_reads_is_fatal_not_candidate_retry",
    "inventory_floor_survives_cas_refusal_and_allows_only_append",
    "actor_keeps_inventory_floor_across_candidate_retry",
    "continuous_actual_process_crash_is_not_clean_and_requires_explicit_ack",
    "continuous_runtime_veto_and_disconnect_without_model_or_restart",
    "continuous_persisted_protocol_hold_keeps_healthy_peers_and_survives_restart",
    "continuous_retention_7_32_90_preserves_eod_reopen_and_open_plan",
    "continuous_missing_marker_corruption_and_quota_never_reinitialize",
    "continuous_retention_interruption_replays_exact_archive_and_floor",
    "continuous_manual_rewrite_and_bounded_public_export_preserve_dataset",
    "continuous_stop_during_auth_and_resync_is_orderly_not_crash_ack",
    "continuous_partial_trim_acl_and_security_holds_are_not_false_success",
    "continuous_aof_sigkill_restart_exact_resume_and_unexpected_empty_hold",
    "continuous_capacity_7_days_m1_32_days_m10_three_instruments_and_aof_rewrite",
]
def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--output", type=Path, required=True, help="New evidence directory, never overwritten")
    ap.add_argument("--accepted-snapshot", type=Path, help="Original public R1 snapshot for strict Rust format compatibility replay")
    args = ap.parse_args()
    server = shutil.which("redis-server")
    if not server:
        ap.error("redis-server must be installed locally")
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    paths = [ROOT / "Cargo.toml", ROOT / "Cargo.lock",
             *sorted((ROOT / "crates/finam-md-gateway").rglob("*.rs")),
             ROOT / "crates/finam-md-gateway/Cargo.toml",
             ROOT / "scripts/finam_md_log_view.py", Path(__file__).resolve(),
             ROOT / "crates/broker-finam/src/o2_readonly.rs",
             ROOT / "crates/broker-finam/src/o2_readonly/observed.rs",
             ROOT / "crates/broker-finam/src/o2_readonly/observed/primary.rs"]
    paths.extend(sorted((ROOT / "deploy/finam-md-gateway/continuous-v1").rglob("*")))
    paths.extend(ROOT / p for p in ("crates/finam-md-gateway/README.md", "scripts/test_finam_md_log_view.py",
        "docs/stage-8/finam-md-continuous-lifecycle-plan-20261202.md",
        "docs/stage-8/finam-md-continuous-source-20261202.md",
        "docs/stage-8/finam-md-continuous-consumer-contract-20261202.md"))
    paths=[p for p in paths if p.is_file() and '__pycache__' not in p.parts]
    def pins():
        return {p.relative_to(ROOT).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    before = pins()
    def put(name, value):
        with (output / name).open("xb") as f:
            f.write(value)
    def run(name, command, env=None):
        began = time.monotonic()
        child = subprocess.Popen(command, cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
        try:
            stdout, stderr = child.communicate(timeout=600)
        except subprocess.TimeoutExpired:
            os.killpg(child.pid, signal.SIGKILL)
            stdout, stderr = child.communicate(timeout=5)
            put(name+'.timeout.json', json.dumps({'timeout_seconds':600,'owned_process_group_killed':True}).encode())
        p = subprocess.CompletedProcess(command, child.returncode, stdout, stderr)
        put(name + ".stdout", p.stdout)
        put(name + ".stderr", p.stderr)
        put(name + ".json", json.dumps({"command": command, "exit_code": p.returncode,
            "elapsed_seconds": time.monotonic()-began, "finam": False, "vps": False}).encode())
        if p.returncode:
            raise RuntimeError(f"{name} failed; retained logs: {output}")
        print(name, "PASS", flush=True)
        return p
    normal = run("unit", ["cargo", "test", "-p", "finam-md-gateway", "--offline", "--locked", "--", "--test-threads=1"])
    traces = {}
    with tempfile.TemporaryDirectory(prefix="finam-md-local-gates-") as directory:
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            port = s.getsockname()[1]
        redis = subprocess.Popen([server, "--bind", "127.0.0.1", "--port", str(port),
            "--save", "", "--appendonly", "no", "--dir", directory], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            for _ in range(100):
                if redis.poll() is not None:
                    raise RuntimeError("disposable Redis failed to start")
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=.1) as s:
                        s.sendall(b"*1\r\n$4\r\nPING\r\n")
                        if s.recv(128) == b"+PONG\r\n":
                            break
                except OSError:
                    pass
                time.sleep(.05)
            else:
                raise RuntimeError("disposable Redis readiness timeout")
            env = dict(os.environ, FINAM_MD_TEST_REDIS_URL=f"redis://127.0.0.1:{port}/15")
            gates=list(GATES)
            if args.accepted_snapshot:
                env["FINAM_MD_ACCEPTED_SNAPSHOT"]=str(args.accepted_snapshot.resolve())
                gates.append("original_overnight_snapshot_still_passes_strict_rust_validation")
            for gate in gates:
                p = run(gate, ["cargo", "test", "-p", "finam-md-gateway", "--offline", "--locked",
                    gate, "--", "--ignored", "--nocapture", "--test-threads=1"], env)
                if not re.search(rb"test result: ok\. 1 passed;", p.stdout):
                    raise RuntimeError(f"gate did not execute exactly one parent test: {gate}")
                rows = []
                for line in p.stdout.splitlines():
                    at = line.find(b"{")
                    if at < 0:
                        continue
                    try:
                        v = json.loads(line[at:])
                    except ValueError:
                        continue
                    if v.get("schema") == "finam.md.lifecycle.v1":
                        raw = line[at:]
                        if any(s in raw for s in (b"dummy-access-", b"dummy-fixture-not-a-real-key", b"fixture-binding-")):
                            raise RuntimeError("fixture credential/key leaked into lifecycle")
                        rows.append(raw)
                if rows:
                    name = gate + "_NOT_FINAM.jsonl"
                    put(name, b"\n".join(rows) + b"\n")
                    traces[gate] = name
        finally:
            redis.terminate()
            try:
                out, err = redis.communicate(timeout=5)
            except subprocess.TimeoutExpired:
                redis.kill()
                out, err = redis.communicate(timeout=5)
            put("disposable-redis.stdout", out)
            put("disposable-redis.stderr", err)
            put("disposable-redis-cleanup.json", json.dumps({"pid": redis.pid, "exited": redis.poll() is not None,
                "loopback": True, "persistence": "enabled-only-by-continuous-fixtures-in-owned-temporary-directory"}).encode())
    run("clippy", ["cargo", "clippy", "-p", "finam-md-gateway", "--all-targets", "--offline", "--locked", "--", "-D", "warnings"])
    run("regressions", ["cargo", "test", "-p", "broker-core", "-p", "broker-finam", "--lib", "--offline", "--locked"])
    run("format", ["cargo", "fmt", "-p", "finam-md-gateway", "--check"])
    run("log-view", ["python3", "-B", "-m", "unittest", "discover", "-s", "scripts", "-p", "test_finam_md_log_view.py"])
    run("continuous-envelope", ["python3", "-B", "-m", "unittest", "discover", "-s", "deploy/finam-md-gateway/continuous-v1", "-p", "test_*.py"])
    run("native-debug-build", ["cargo", "build", "-p", "finam-md-gateway", "--offline", "--locked"])
    binary = (ROOT / "target/debug/finam-md-gateway").read_bytes()
    if b"FINAM_MD_DRIVER_FIXTURE" in binary or b"dummy-fixture-not-a-real-key" in binary:
        raise RuntimeError("test-only upstream seam is present in operational executable")
    if before != pins():
        raise RuntimeError("source changed during qualification")
    put("SUMMARY.json", json.dumps({"status": "PASS_LOCAL_MD_M1_M10_NOT_OPERATIONAL_ACCEPTANCE",
        "normal_tests": int(re.search(rb"test result: ok\. (\d+) passed;", normal.stdout).group(1)),
        "explicit_integration_gates": gates, "fixture_helpers_not_counted": True,
        "original_snapshot_strict_rust_replayed": bool(args.accepted_snapshot),
        "source_sha256": before, "traces": traces, "finam_calls": 0, "vps_mutations": 0,
        "process_restart_tested": True, "actual_redis_reply_loss_tested": True,
        "linux_release": False, "m10_eod_implemented": True,
        "test_only_upstream_absent_from_native_binary": True}, ensure_ascii=False, indent=2).encode())
    print("PASS_LOCAL_MD_M1_M10_NOT_OPERATIONAL_ACCEPTANCE", flush=True)
if __name__ == "__main__":
    main()
