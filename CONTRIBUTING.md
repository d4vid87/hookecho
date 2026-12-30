# Contribute to HookEcho

[Run a local build](docs/technical-reference.md#install) · [Explore the architecture](ARCHITECTURE.md) · [See the roadmap](ROADMAP.md)

## Reproducing a problem

Start with a public [Dallas replay](docs/tour/README.md) if the issue also occurs there. A short report with the product, tilt, exact scan time and steps to reproduce is more useful than a long log. Include the layout and platform so another person can find the same controls.

- [Report a bug](https://github.com/d4vid87/hookecho/issues/new?template=bug.yml) with the app build or browser version. Remove addresses, saved pins, credentials and private scene links.
- [Suggest a feature](https://github.com/d4vid87/hookecho/issues/new?template=feature.yml) with a concrete weather task and how you would verify the improvement.
- For a documentation change, name the screen, check the instructions in the app and label any replay imagery with station, date and time zone. See the [capture record](docs/tour/README.md#capture-record).

The standard viewer uses the `lightweight-viewer` Cargo feature. Check the standard viewer and optional workbench when changing shared commands or rendering.

## The workspace

| Crate | What it is |
| --- | --- |
| `crates/hookecho` | The app: egui UI, wgpu render pipelines, settings, the desktop binary and the Android `cdylib`. |
| `crates/hookecho-lite` | CPU-based browser fallback for `/lite/`. |
| `crates/hookecho-ffi` | Decoder bindings for C callers. |
| `crates/wxdata` | Data plumbing: every feed the app decodes, and nothing that draws. See [docs/DATA.md](docs/DATA.md). |
| `crates/nexrad-level3` | From-scratch NEXRAD Level 3 (RPG) product decoder. |
| `crates/hdf5lite` | Minimal read-only HDF5 reader, enough for NOAA's netCDF-4 granules. |
| `vendor/gribberish` | Vendored GRIB2 decoder with local fixes; grep `hookecho patch:`. |

## Checks before sending changes

See the [active test coverage goal](TESTING.md) for the behaviors these checks should protect.

```sh
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo fmt --manifest-path scripts/strikes-relay/Cargo.toml -- --check
cargo clippy --locked --manifest-path scripts/strikes-relay/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path scripts/strikes-relay/Cargo.toml
python3 scripts/security/dependencies.py
python3 -B -m unittest discover -s scripts/security
python3 -B -m unittest discover -s tests
python3 -B -m unittest discover -s services/incidents
for dir in . site services/web-push scripts/deploy; do
  (cd "$dir" && npm audit --package-lock-only --audit-level=moderate)
done
npm ci --ignore-scripts
npm run lint
npm run test:push-coverage
node --test scripts/announce/*.test.mjs scripts/release/*.test.mjs web/_worker.js/*.test.mjs
```

- **JavaScript** — run `npm run lint` from the repository root with Node 24. ESLint checks authored JS, MJS and CJS files, including tests. Generated output and bundled third-party code are excluded. Use `npm run lint:fix` for automatic fixes and review the diff. Install optional Puppeteer after `npm ci`, which replaces the root `node_modules`.
- **Web app** — build with `bash scripts/web/build.sh` before running `node --test web/*.test.mjs scripts/web/shell-assets.test.mjs`. The [CI workflow](.github/workflows/ci.yml) exercises the workbench and [Demo](.github/workflows/demo.yml) tests the default viewer before promotion.
- **Site and guides** — in `site/` run `npm ci`, `npm test`, `npm run build` and `npm run test:site`. Check new screenshots at phone width. Record the source, event date and capture date in [the media guide](site/DEMO_CAPTURE.md).
- **Workflows** — run `actionlint` with ShellCheck installed. Keep write permissions limited to the jobs that publish.

## Tests

Unit tests live beside the code in `#[cfg(test)] mod tests`. Parsers are tested
against a `const SAMPLE` fixture — a real, trimmed response from the actual
service, not a hand-written ideal.

Anything that touches the network is marked `#[ignore = "network"]` so
`cargo test` stays offline and deterministic:

```rust
#[test]
#[ignore = "network"]
fn live_fetch_works() { … }
```

Run those deliberately with `cargo test -- --ignored`.

## Headless verifiers

Every data-backed feature has a `--headless-*` mode that renders a PNG or prints
a report without opening a window (see [verification](docs/technical-reference.md#verification)).
They are the smoke tests: when you add a feed, add its verifier, and when you
change a decoder, run the existing one.

## The Android field-name contract

The Android background alert service
(`android/app/src/main/kotlin/.../AlertService.kt`) parses `settings.json` by
hand, in another language, with no compiler to catch a rename. The test
`kotlin_alert_service_field_names_survive` in `crates/hookecho/src/settings.rs`
is that compiler — if it fails, the Kotlin has to change with your rename.

Settings are also read by that service while the app is running, so per-frame
writes to `settings.json` are avoided; the app coalesces them into a one-second
dirty-diff save.

## Commits

Conventional commits — `feat(scope): …`, `fix(scope): …`, `docs: …`,
`refactor: …`, `build: …`. The body says what was broken or missing and why the
change is shaped the way it is; the diff already says what it does.

## `ponytail:` comments

A deliberate simplification carries a `// ponytail:` comment naming its ceiling
and the upgrade path:

```rust
// ponytail: first station only; a nearest-N picker can follow if the closest is stale.
```

That is a ledger, not an apology — `grep -rn "ponytail:" crates/` is where
[ROADMAP.md](ROADMAP.md) gets restocked. If you lift one of those ceilings, take
the comment with it.

## Data sources

New feeds should be keyless where a keyless source exists; where a key is
required, the layer stays empty and says so rather than nagging. Keys live in
the user's own settings file and never in the repository — including in the
screenshot harness's committed settings template, which `scripts/shots/shoot.sh
check` verifies. Respect each service's terms: some publicly reachable feeds
(Blitzortung, for one) forbid app use, and those stay out no matter how good the
data is.
