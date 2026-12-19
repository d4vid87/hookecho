# Active goal — improve test quality and coverage

Focus on failures a user would notice. Reproduce each defect with a failing test before changing production behavior. Keep those tests in the ordinary offline suite where possible.

## Acceptance criteria

- Detect all six regressions from the review. Cover longitude-only moves, invalid coordinates, disabled push synchronization, missing radar gates near a phase wrap, reverse wraps and the shape of empty radials.
- Check partial warning recovery, notification delivery and cancellation through observable results.
- Exercise production error handling and distinguish missing prerequisites from passing tests.
- Run the GPU, video, Python and dependency checks in CI. Keep device-only and network tests visible as separate coverage gaps.
- Report JavaScript coverage for named production files. Track uncovered behavior alongside percentages. Do not count unloaded modules as covered.

## Follow-up coverage

Measure Rust line and region coverage, run Android instrumentation on a device, and cover broker reconnection and Home Assistant registry migrations in real integration environments. The coordinator tests currently use a simulated registry.

## Current checks

The six review mutations were rejected in isolated copies by the KDP and browser notification tests. Use the following commands to exercise those suites and the tests that need additional tools.

```sh
cargo test --locked -p wxdata --lib kdp::tests
npm run test:push-coverage
cargo test --locked -p hookecho --lib -- --ignored gpu --test-threads=1
cargo test --locked -p hookecho --lib -- --ignored loopexport::tests::mp4_
```

The browser notification check requires 90% line coverage for `web/web-push.js` alone. The initial measured result was 14.60% and the expanded suite measured 94.68% on Node 22.24. The full web test report is informational and includes only modules loaded by the runner. The last two Rust commands need a working graphics adapter and FFmpeg with FFprobe, respectively.

See [CONTRIBUTING.md](CONTRIBUTING.md) for local commands.
