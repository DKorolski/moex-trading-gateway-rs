# MD/model separation — source review R1

Correction baseline: d6abd583fd69083fcca4cff1a532ea94b82af35f.
Original architecture baseline: 10e74757a8786ad6aa0e771ffb199cf2a0fcbb77.
Requested scope: SEP-R1, SEP-R2, SEP-R3 and the physical-fence P2 from
FINAM_MD_MODEL_SEPARATION_d6abd583_SOURCE_REVIEW_R0_RU.md.

This is one cumulative library-source correction, not an operational release.
Numerical kernels/parameters, fee/feedback, 2s admission and EOD, physical
recovery budgets, old CLI profile, original HOLD and closed broker surfaces are
unchanged. No provider calls, credentials, VPS, CI rules or deployment changes.

## SEP-R1: exact assigned/bound attempt lineage

Native prepared-attempt events in the MD path include episode and attempt.
The reader separately tracks assigned generations and last bound subscription.
It validates initial assignment, exact prepared -> optional bound -> failed ->
next attempt progression, retryable failure, and Ready. No naked monotonic
generation acceptance is introduced. Data-only reuse has an explicit native
event and does not count as a new physical subscription.

The native duplex regression fails generation 2 before HANDSHAKE/SUBSCRIBE,
then subscribes generation 3, resolves the native prefix without a repeated
model effect, and verifies STOP/readback. Rehashed deletion or alteration of
prepared/failed evidence is refused. Pure cases cover auth unavailable, connect failure,
reuse/rollback/unsupported jumps and fatal non-retryable failure.

## SEP-R2: durable ACK/outbox and measured completion

The canonical inbox atomically commits cursor + receipt + short native epoch/
deadline intent. Numerical SQL/readback still precedes this ACK. Physical gate
and lifecycle mutexes NEVER span SQLite, fsync, log IO or a callback.

After commit/readback, the native short fence captures the actual completion
clock and current epoch, then reconciles the persisted cursor. A timely intact
epoch qualifies; Close/STOP/deadline crossing cannot erase that durable fact or
turn into a successful LIVE delivery. Terminal outcomes are typed and immutable.
A missing postcommit outcome is pending/nonqualified, not a phantom success.
Control-log materialization is checked if present, but is not the authoritative
ACK transaction and cannot veto an already recorded fact.

The completion clock belongs to actual ACK commit/readback. The later immutable
outcome fsync only records that native decision; it is not a new delivery or a
replacement precommit timestamp. If its persistence fails/gets lost, the pending
outbox grants no subsequent delivery/EOD credit. No deadline is extended.

Paired native barriers: before ACK commit, after commit and after readback,
each crossed with Close, STOP and deadline. They check one numerical effect,
truthful durable/qualified cursors, and healthy USD evidence. Rehashed removal
or exact duplication of RI control materialization preserves the durable fact/peer.
Standalone SQLite cases check atomic outbox visibility and immutable outcomes;
an actual SIGKILL after ACK commit recovers a pending cursor/intent, not a LIVE
success or a repeated numerical effect. The old SQL-before-ACK SIGKILL remains.

The first broad R1 regression exposed a scheduling assumption in the new paired
fixture: RI could reach its deliberately blocked ACK before USD had committed.
The fixture now withholds RI's slot-closing DATA until USD's real ACK is observed.
It does not assume worker iteration order, change clocks/deadlines, or weaken
the peer-evidence assertion. The failed log is retained alongside the final gate.

## SEP-R3: unpublished candidate and parent-only authority

The blocking task stages source/model joined facts, immutable artifact pins,
and completion.candidate.json with UNPUBLISHED_CANDIDATE. It NEVER publishes
completion.json or a supervisor/artifact-joined claim. A timed-out task can only
leave explicitly unpublished staging data.

Only the parent, after actual task join within the ORIGINAL remaining STOP
budget, issues an opaque serializable/non-deserializable Pin. Its witness
includes artifact latency. There is no final filesystem IO/publication after
this decision. Timeout, overrun or parent drop yields no Pin. Cleanup has no
publication path and cannot upgrade the failed attempt.

The reader requires that parent-issued Pin, exact candidate bytes and a full
bounded join witness. Self-hashing candidate JSON is not a substitute.
Fault cases block before stage/candidate/fsync and after fsync, release after
parent timeout and check absence of official completion/late Pin. Parent-drop
and positive bounded-latency/readback cases are included.

## P2: short physical advance fence

Native in-memory advance is fenced; log write/fsync occurs outside. Consumer
eligibility is published only after durable event IO, under a separate short
reconciliation. Close during that IO can latch immediately, preserves the exact
source frontier, and cannot create readiness/another model callback.
The regression stalls the md_source_advanced log and proves physical Close
latches BEFORE the barrier is released. No IO error is hidden behind success.

## Review / reproduction boundary

Exact final source pins, commands, counts and logs accompany the package.
Review the R1 delta relative to d6abd583; no repeated historical/kernel audit.
All duplex prices/clocks are synthetic; no real recovery observation or current
ALOR parity is claimed. The new native library composition is still not selected
by the operational CLI. Inbox schema v2 / candidate v2 do not upgrade old R0
evidence or authorize restart/adoption.

After independent source acceptance: the small operational entry adapter,
exact Linux release/native smoke, bounded real reconnect observation and one
separately accepted joint execution package. No automatic activation or revival
of the 23-Nov generation follows from this source correction.
