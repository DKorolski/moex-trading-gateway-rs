# MD exit evidence R1: narrow source correction

The 27-Nov `md-gateway-20261127-r0` immutable package and original result remain
unchanged. Its result is **HOLD_OR_PARTIAL**, not retroactively accepted.

## Actual finding

The public collection verifies 44 retained file hashes. Each instrument delivered
43 full-interval WS M1 plus one boundary WS M1 and four in-window M10; M10 proofs
were IMOEXF WS2/REST2, USDRUBF WS0/REST4, RIZ6 WS1/REST3. Auth generations 1..4
were observed. No source/security HOLD or transport loss occurred.

Identity-bound manager journal records show MD stopped at 11:21:30.176556 MSK and
Redis at 11:21:30.368699, before H=11:22; stored pre-H empty observations have no
remaining job/control/main PID. No forced signals; protected comparison is equal.
However their raw manager snapshots had lost historical ExecMainPID, InvocationID
and exit time. The strict identity/exit proof therefore failed. Old analysis also
derived an invalid interval end from zero exit time and misleadingly counted zero
observed bars. Neither the journal nor an owner file alone substitutes for the
missing exact proof under the accepted R0 gate.

## Correction and scope

The candidate sources are in
[the separate R1 directory](../../deploy/finam-md-gateway/20261127-exit-witness-r1/README_RU.txt).
The original accepted 20-file text snapshot remains byte-for-byte unchanged.
The R1 namespace/date is proposed source configuration only: no deployment
manifest, authority, fresh inputs or acceptance is manufactured by this commit.

- `exit_witness.py` is an ExecStopPost root collector, not a wrapper around the
  trading binary. It validates its own ControlPID/cgroup, UID0/cap0/NNP1, root
  package/unit/boot/intent/owner/start identity and actual manager/environment
  exit facts, then records root0600 with exclusive create, fsync and reread.
- `!` changes only the helper's user/group credentials; existing sandbox and
  capability restrictions remain. It is not the full-privilege `+` prefix. The
  main UID999/Redis identities are unchanged. Only root700 DATA/exit is added to
  writable paths. No credentials, FINAM, Redis IO or signals in the helper.
- Empty subtree is proved **after** this hook returns, not while the collector
  still belongs to the service cgroup. The root STOP witness binds receipt SHA,
  owner and frozen clock; missing/late/changed evidence remains unqualified.
- Containment, independent role budgets, force latches, START fences, no retry,
  absolute H and post-H rescue restrictions remain. Missing exit metadata does
  not suppress safety commands, snapshot or Redis containment.
- Analysis keeps `raw_manager_states` separate from validated `exit_facts`. With
  no reliable exit bound it reports unknown/null metrics plus retained counts,
  not fictitious zero bars or a claim that the service never started.

## Verification and limits

Candidate tests: **95/95 PASS**, including 19 new grouped receipt/GC regressions.
Accepted R0 tests: **76/76 PASS**; 20/20 accepted text hashes still match. Negative
cases include changed package/unit/boot/role/PID/invocation/intent, unknown or
ineligible start, elevated/misbound collector, inconsistent exit environment,
clock/causal mismatch, persistence failure, missing/nonprivate receipt,
post-hook failure, pending job/nonempty subtree, post-empty capture and late exit.

Ten generated units pass Linux/amd64 syntax. A network-none local Linux/amd64
emulation with root/cap0/NNP1 verifies the existing bounded record can create,
fsync and reread root0600, refuses overwrite, and rejects nonprivate mode.
This is **not native systemd ExecStopPost lifecycle qualification**. Mocked ARMED
test messages are not operational starts. No VPS/provider calls or installation
were performed for this correction; Rust/ELF/strategy and canonical CI unchanged.

Next: focused source review, then separately owner-permitted isolated native
dummy success/failure/timeout/GC qualification of these exact units/helper. The
subsequent exact execution package and one new run need separate acceptance and
permission. No automatic repeat of R0 or broad recovery framework is requested.
The pre-existing current-tree authority drift remains outside this correction;
main is not pushed or merged here.

Primary contracts: [systemd255 service commands and ExecStopPost](https://www.freedesktop.org/software/systemd/man/255/systemd.service.html),
[unit garbage collection](https://www.freedesktop.org/software/systemd/man/255/systemd.unit.html#Unit%20Garbage%20Collection).
