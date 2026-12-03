# GitHub: precise source navigation

Public repository: https://github.com/DKorolski/moex-trading-gateway-rs

Точные remote SHA после push — в packaged GIT_PUBLICATION.json. Branches movable;
для code review использовать pinned commits. Git push не выдаёт SOURCE ACCEPT.

- [Working baseline](https://github.com/DKorolski/moex-trading-gateway-rs/tree/accepted/md-continuous-20261203).
- [Pending R1](https://github.com/DKorolski/moex-trading-gateway-rs/tree/review/md-m10-receipt-r1-20261203).
- [Handoff/docs](https://github.com/DKorolski/moex-trading-gateway-rs/tree/handoff/engineer-20261203).
- [Start here](https://github.com/DKorolski/moex-trading-gateway-rs/blob/handoff/engineer-20261203/docs/handoffs/2026-12-03-engineer-transition/README_RU.md).
- [Operating commit9b](https://github.com/DKorolski/moex-trading-gateway-rs/commit/9b0fd7d491d5a8937bed35130167eac29a562c11).
- [Held R0](https://github.com/DKorolski/moex-trading-gateway-rs/commit/2fc9471669d6faa6964242d7492b953f2d5a0430).
- [Candidate R1](https://github.com/DKorolski/moex-trading-gateway-rs/commit/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55).
- [Focused R1 diff](https://github.com/DKorolski/moex-trading-gateway-rs/compare/2fc9471669d6faa6964242d7492b953f2d5a0430...1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55).
- [Cumulative A+B diff](https://github.com/DKorolski/moex-trading-gateway-rs/compare/9b0fd7d491d5a8937bed35130167eac29a562c11...1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55).
- [Historical main](https://github.com/DKorolski/moex-trading-gateway-rs/commit/ab0235a753d7b14f13337506b8b659f0452d3661).
- [Actions](https://github.com/DKorolski/moex-trading-gateway-rs/actions).

## Immutable source map

- [Cargo workspace](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/Cargo.toml).
- [MD source](https://github.com/DKorolski/moex-trading-gateway-rs/tree/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/finam-md-gateway).
- [Transport/lifecycle](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/finam-md-gateway/src/service.rs).
- [Protocol](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/finam-md-gateway/src/protocol.rs).
- [REST resync](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/finam-md-gateway/src/service/rest_resync.rs).
- [M1 publication](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/finam-md-gateway/src/publication.rs).
- [M10 actor](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/finam-md-gateway/src/m10.rs).
- [Canonical CAS](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/finam-md-gateway/src/m10/store/commit.rs).
- [Continuous](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/finam-md-gateway/src/continuous.rs).
- [Existing fencing](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/finam-md-gateway/src/continuous/fence.rs).
- [Receipt schema/Lua](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/finam-md-gateway/src/m10/store/receipts.rs).
- [Receipt epoch/policy/cutover](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/finam-md-gateway/src/continuous/receipts.rs).
- [R1 Rust negative gates](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/finam-md-gateway/src/continuous/tests_receipts_r1.rs).
- [Offline binding](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/deploy/finam-md-gateway/continuous-v1/consumer_binding_fixtures.py).
- [R1 contract/limitations](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/docs/stage-8/finam-md-m10-receipt-offline-binding-20261203.md).
- [Continuous units/envelope](https://github.com/DKorolski/moex-trading-gateway-rs/tree/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/deploy/finam-md-gateway/continuous-v1).
- [Numerical models/profiles](https://github.com/DKorolski/moex-trading-gateway-rs/tree/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/finam-shadow-models).
- [Legacy signal-shadow](https://github.com/DKorolski/moex-trading-gateway-rs/tree/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/finam-signal-shadow).
- [Broker core](https://github.com/DKorolski/moex-trading-gateway-rs/tree/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/broker-core).
- [FINAM adapter](https://github.com/DKorolski/moex-trading-gateway-rs/tree/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/broker-finam).
- [Strategy semantics](https://github.com/DKorolski/moex-trading-gateway-rs/tree/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/crates/strategy-runtime-core).
- [Governance authority — not CI PASS](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/docs/stage-8/gov-ci-1-authority.json).
- [CI triggers](https://github.com/DKorolski/moex-trading-gateway-rs/blob/1297708a6d1ed8a8e0c6de7dbf5cb18b29a5dc55/.github/workflows/ci.yml).

Original runtime evidence, binaries, private inputs и review ZIP не публикуются
в Git. Curated evidence и pins передаются отдельным handoff ZIP.

