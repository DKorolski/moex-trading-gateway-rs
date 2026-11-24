# Separated entry R1: post-exit evidence/readback bridge

Correction baseline: `abee49012e364a73e9c3f98eafa5aea8130b12fa`.
Accepted library: `bac69ea73cf3d6bdbe85a0e51a5ff139c136a1f1`.
Scope: ENTRY-1/P1 and ENTRY-2/P2 only. No numerical/recovery architecture redo,
VPS/FINAM/credentials, installation, arming, orders or DB0 changes.

## Separate semantic evidence from native capability

New file-only command (feature `models-bridge`):

```
finam-signal-shadow verify-separated-evidence OUTPUT EXTERNAL_CAPTURE EXPECTED_CAPTURE_SHA256
```

It opens no credential/client/network and does not execute or restore a model.
It verifies the independently pinned external capture, retained stdout, actual
exit 2/no signal, empty cgroup, hard exit deadline, expected run identity, process
PID, exact ELF/collector/manifest/config/input identity, parent record hash/size,
candidate hash/size and the original bounded StopWitness. It then invokes the
SAME immutable Inbox/Journal/control semantic checks as native matching inspect.
Those checks were factored, not weakened. Parent/capture bytes are reread too.

Deserializable RecordedFacts is plain evidence, NOT Pin. No Pin is constructed,
returned or accepted for restart/native selection in this path. Native Pin stays
opaque/non-deserializable. Full DB audit remains OUTSIDE the observer STOP path.
Observe still emits JOINED_SNAPSHOT/exit 2, without semantic/clean-day claims.

Verifier returns EXTERNALLY_ATTESTED_SEMANTIC_PREFIX or SEMANTIC_EOD only when
per-lane source protocol and nonempty qualified ACK prefixes agree; all EOD arms
need the existing semantic EOD predicates. Valid retained but late/pending ACKs
remain PARTIAL/exit 2, preserving healthy peer evidence without phantom credit.
Tampering/missing process evidence fails. Native/operational authority, restart,
orders, current ALOR parity and observed_clean_session remain false.

## External trust is explicit, not manufactured by hashing a local file

EXPECTED_CAPTURE_SHA256 must come independently from the trusted external
collector/operator handoff. Do NOT calculate it from an observer-controlled
copy and call that attestation. Metadata asserting uid=0 is not cryptographic
proof by itself; the independent capture pin vouches for its external provenance.
The offline reader also works on transported archives, where original Unix
ownership is not preserved. It never treats a self-hashed candidate as native
authority. A synthetic capture is separately labelled and cannot become native
systemd evidence by changing its kind: the expected run identity binds that class.

`scripts/finam_separated_capture.py` provides the small native collector seam:

```
python3 scripts/finam_separated_capture.py start EXPECTED_IDENTITY EXPECTED_SHA UNIT HARD_EXIT_DEADLINE_MS NEW_ROOT_CAPTURE_DIR
python3 scripts/finam_separated_capture.py finish ROOT_CAPTURE_DIR
```

This Linux/root tool only READS systemd/procfs/journal/cgroup and writes its own
exclusive root-owned capture files. It does NOT start/stop/restart a unit. No
collector was installed or run natively in this source slice. Execution package
must arrange a timely external start/finish capture and independent hard STOP.
The collector runs OUTSIDE the observed service cgroup, not as its ExecStopPost:
the latter is still a live control process and cannot prove an empty subtree.
Root paths/ancestors must be root-owned/non-writable to the observer; files 0600,
new capture directory 0700. Source process is non-root/no effective/permitted/
inheritable/ambient capabilities, NoNewPrivileges=yes, Delegate=no, Restart=no,
direct Type=simple/exec. This uses normal UID separation, no signing ceremony.

Start pins the independently prepared expected identity, actual /proc/PID/exe
hash, boot, main-start monotonic stamp, PID and systemd InvocationID. Finish
checks the same invocation/main start and actual manager exit fields, trusted
journal receipt scoped to invocation/PID, zero main/control PID and empty cgroup
subtree (or removed empty leaf). Exact CLOCK_REALTIME exit timestamp comes from
the typed manager property, not wall/monotonic reconstruction over a long soak.
Collector version is pinned in identity/capture and the source fingerprint.
Failure/missing/late data gives no semantic credit, never an automatic retry.

Contracts: systemd [runtime invocation ID](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html),
[typed main-process timestamps/status](https://www.freedesktop.org/software/systemd/man/latest/org.freedesktop.systemd1.html),
kernel [recursive populated state](https://www.kernel.org/doc/html/latest/admin-guide/cgroup-v2.html).
Native availability/property retention and root isolation still need exact
Linux qualification; mocked Python controls are not that qualification.

## Exact input identity and retained public admission

Observe/validate argument shapes are unchanged. USD/RI separated entry now
retains actual Admitted receipt, exact independently checked frozen SHA and raw
history SHA. IMOEXF loader hashes all eleven actual file byte buffers BEFORE
parsing; retains its public admission receipt with those named raw pins. No
account-bearing Frozen, credential or token is copied into public evidence.

One pre-start entry_input_receipt is in the immutable control chain; parent
context binds its SHA. Stable run identity is compact sorted-key UTF-8 JSON:
schema, capture_kind, collector_sha256, mode, generation, manifest_sha256,
bindings (instrument/config/account SHA/deadline in admitted order), named inputs,
elf_sha256. Run ID is SHA-256 of that JSON, independently computable from reviewed
inputs/validation and exact release ELF, NOT first learned from observer stdout.
PID/time/path are diagnostics outside stable identity; external invocation/PID
capture prevents swapped runs. Expected identity must be prepared/pinned before
the run. Public validation exposes the retained input receipt for this purpose.

Equivalent valid Frozen byte representations keep the same numerical manifest,
but different exact input identities/run IDs. Swapping a receipt is refused even
after rehashing inner control/candidate/parent envelopes: expected inputs still
come from the independent external contract.

## Regression / handoff boundary

Actual OS child producer (synthetic/no network) exits 2; a separate verifier
process reads only retained files/capture. Positive prefix and full 101-M10 EOD,
missing stdout, wrong actual exit/signal/cgroup/PID/run/ELF/hash, swapped run,
parent/candidate/SQL/control tampering and rehashed input-receipt swap are covered.
An actual late ACK remains PARTIAL, USD peer qualified and RI unqualified. Final
full gate can select the freshly built real CLI verifier using the TEST-ONLY
FINAM_SEPARATED_VERIFIER_EXE path; absent it the subprocess uses the same public
production semantic API. Synthetic UTC/cgroup declarations receive no native or
observed clean-session credit. Old ACK/artifact/reconnect/incident/EOD tests stay.

After SOURCE ACCEPT: exact Linux/amd64 release, native collector/CLI/root-path/
signal/STOP/full-size latency qualification, then separately authorized real
bounded observation and EOD. No new large framework or multi-session gate.
