# Tower Sim V2 — community developer preview

Unofficial independent experimental simulator for The Tower – Idle Tower Defense. This is the portable Rust engine and a local static export inspector. No game assets, game binaries, private profiles, SSH connection scripts, personal reports, or external simulator engines are distributed.

**Not a calibrated game forecast.** Run counts and performance are measures of this independent model, not accuracy. Current full effective game-stat binding, historical-engine parity, real-game validation and upgrade recommendations remain unsupported. No upload, account login, or game modification is required.

## Start locally
Requirements: Rust stable (with Cargo), Node.js 22+ (optional for export inspection). Rayon is an optional dependency.

```sh
cargo build --locked --release --features rayon --manifest-path native/Cargo.toml
cargo test --locked --features rayon --manifest-path native/Cargo.toml
node --test src/static-1330.test.mjs
native/target/release/tower-event-experiment batch examples/synthetic-stats.tsv native/fixtures/farm-combat.tsv native/fixtures/spatial.conf 1 10 1
```

The example is entirely synthetic. Set the last argument to an available CPU-worker count to use the Rayon feature. This is not a real farming estimate. The binary uses stable input ordering and separate per-run random streams.

## Inspect a supported official export
```sh
node inspect-export.mjs /path/to/your/tool_export.json
```
Only export version 1, game build 1330, data version 37 is admitted here. Output inventories selected presets and checks static fields. It also reports explicit module-slot migration evidence, neutral or unknown legacy Vault evidence, and purchased Assist level bounds (99/69/3). Missing fields remain unknown; contradictory fields are rejected. These are source-shape checks only: they do not prove module categories, effective coefficients, Vault ordering, initial combat state, or runtime composition. It explicitly denies exact replay and native forecasts. Keep your game exports outside the Git checkout. This program reads a local file only; it does not send the input elsewhere.

## Scope
The public snapshot excludes owner-specific synchronization, saved profile binders, UI configured for private infrastructure, historical receipts, archived game/source samples, and external Box2D integration test modules. The native runtime is copied from the V2 development bundle; omitted integration tests are not represented as passing. The MIT-licensed SDK-derived workshop table and notices are included, along with synthetic and numeric test fixtures. Dependencies are pinned in Cargo.lock; fetch them via Cargo. No GitHub Actions workflow is included.

Snapshot verification: 573 Rust tests and one static export test passed; the 10 synthetic batch outcomes matched exactly between 1 and 2 worker threads (worker-count metadata differs). The release build completed on Linux. No proprietary binary or personal data is in the snapshot.

## License
MIT. Preserve the copyright and license notices in LICENSE and native/licenses/. The Tower and MyTower remain the property of their respective owners; this project is independent and unofficial.

### Reporting an issue safely
Share the commit, operating system, toolchain versions, game build/data version, a normalized error and a synthetic reproduction. Do not post your raw game export, complete inspector output, preset names, local paths or export fingerprints. The static inspector runs locally, but its output contains your literal preset label and the SHA-256 fingerprint of the export. Field presence does not certify a valid full game profile or forecast readiness.
