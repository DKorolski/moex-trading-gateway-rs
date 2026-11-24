# MD/model separation — source review R0

Review baseline: 10e74757a8786ad6aa0e771ffb199cf2a0fcbb77.
Scope reference: architecture decision supplied on 23 November 2026 after the
USD/RI terminal HOLD. Review the cumulative delta, not all accepted history.

## Requested verdict

Source review of the explicit library composition, its durable boundaries and
component reader. This is NOT an execution, installation, observed EOD, current
ALOR parity or twenty-session acceptance request. It does not change the real
account, strategy parameters, close-fill policy, numerical kernels, Cargo,
workflows or existing operational CLI.

Review these invariants:

1. MD append + exact readback + native source advance are separate from model
   SQL + exact result readback + consumer ACK. Source append is not a model ACK.
2. No ingress lock is held over numerical work. RI recovery or model expiry
   does not close healthy USD/IMOEXF; shared SQL/clock/account faults stop the
   affected shared group/root.
3. Physical recovery is accumulated/bounded at 600s with capped jittered
   backoff; quiet SUBSCRIBE is not an outage, nor proof of DATA readiness.
   No lifetime three-successful-reconnect limit is imported into the new mode.
4. READY requires current-owner DATA, native resolution and exact durable
   prefix validation. A pong, JSON digest, new socket or history alone cannot
   reconstruct that authority. Flapping budget resets only on canonical progress.
5. Model delivery and EOD deadlines are unchanged. Late history may enter MD,
   never revive an expired model or turn into a late LIVE effect.
6. Model SQL commit before lost ACK is idempotent across reopen, and source/
   consumer cursors remain independent. Exact unacked results are retained.
7. Source tasks, numerical worker and artifact writer really join within the
   admitted STOP budget. A blocked worker has no completion pin or store seal.
   Late resource cleanup cannot upgrade the failed bounded attempt.
8. The matching reader independently re-admits original calendars/mapping,
   binds source protocol and actual HTTP receipts, and checks native source
   provenance, SQL reconstruction, ACK-last, causal clocks and immutable pins.
   Per-model results cannot be hidden behind an aggregate success flag.

## Test evidence and reproduction

Exact source-file pins, test logs/counts and negative-case coverage are supplied
in the package evidence, not asserted by this cover. Use the checked-in clock
fixture for the exact 23 November timing. Duplex WS, declared prices/test clocks
and generated warmup are synthetic; they are not FINAM observations.

From repository root, using a separate CARGO_TARGET_DIR for each crate:

    CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test --offline -p finam-signal-shadow --features models-bridge -- --test-threads=4
    CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test --offline --manifest-path crates/finam-shadow-models/Cargo.toml -- --test-threads=2
    cargo clippy --offline -p finam-signal-shadow --features models-bridge --all-targets -- -D warnings
    cargo clippy --offline -p finam-signal-shadow --all-targets -- -D warnings
    cargo clippy --offline --manifest-path crates/finam-shadow-models/Cargo.toml --all-targets -- -D warnings
    cargo fmt --all --check
    cargo fmt --manifest-path crates/finam-shadow-models/Cargo.toml -- --check

Do not rebuild the same test executable while its SIGKILL/reopen children are
running. Existing accepted fixtures, numerical reference scenarios and legacy
readers remain covered by the targeted crate regression.

## Explicit remaining deployment boundary

The operational CLI does not select this new composition. The library API and
serialized reader cannot authorize a native restart, installation or order.
A small operational entry adapter still needs source review before exact Linux
release/native smoke and a bounded real recovery test. This limitation is
intentional and must not be described as a ready-to-run deployment package.

No resurrection of the stopped 23 November attempt. A later accepted execution
starts a new generation. Operational CLI/ELF, VPS units, credentials, P0/O3/DB0,
FINAM POST/DELETE and real orders remain unchanged/closed.

Authority/CI closure is not claimed by this source package. Inherited authority
and older handoff evidence describe their original accepted trees, not this
new source delta. Do not merge/deploy merely because a component test passes.

Findings: invariant -> exact code location -> reproducer -> expected correction,
with P0/P1/P2 severity. ALOR is an operational reference, not a requirement to
copy broker-specific wire formats or to re-audit accepted numerical kernels.
