# FINAM MD gateway: versioned execution sources

`20261127-exit-witness-r1/` is a separate **unaccepted source correction** for
post-STOP manager garbage collection. It preserves the R0 snapshot below and
requires source review/native qualification before any future deployment.
See [R1 scope and tests](../../docs/stage-8/finam-md-exit-witness-r1-20261127.md).

```sh
python3 -B -m unittest discover -s deploy/finam-md-gateway/20261127-exit-witness-r1 -p 'test_*.py' -v
```

`20261127-start-on-ready/` retains the 20 text source/configuration files from
the accepted **27-Nov-2026** MD-only execution package. `ACCEPTED_PACKAGE.json`
records the original ZIP, manifest, production ELF and per-file hashes. The
source bytes are unchanged, including the false authorization example.

This is a Git source checkpoint, **not a deployable package or new authority**.
It deliberately excludes the ELF, deployment MANIFEST, generated units, raw
market evidence, VPS snapshots, credentials, AOF, logs and historical archives.
Installation requires the exact separately accepted external ZIP and explicit
operator permission; running the Git copy cannot satisfy package verification.
The dated generation is single-use and must never be rearmed or rolled forward.

Offline regression command from the repository root:

```sh
python3 -B -m unittest discover -s deploy/finam-md-gateway/20261127-start-on-ready -p 'test_*.py' -v
```

The 76 tests use temporary files and mocked manager/provider calls. Synthetic
ARMED messages in test output are not real dispatches. Importing modules does
not contact FINAM or systemd. Tests do not require release binaries or private
runtime inputs and do not prove live connectivity, native lifecycle or STOP.

The original wrapper acceptance retains a nonblocking recovery-label P2:
the summary boolean does not itself require a reconnect attempt event. If a
natural loss occurs, inspect raw loss -> attempt -> rebound -> READY -> retained
WS M1 publication on the same generation. Do not modify the running accepted
package to refine that diagnostic during its bounded attempt.

Operational state and the next development boundary are recorded in
[the dated checkpoint](../../docs/stage-8/finam-md-gateway-ready-checkpoint-20261127.md).
