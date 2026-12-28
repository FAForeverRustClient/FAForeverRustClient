# GPUI performance checks

Run from the repository root with Node and Rust installed. Each command runs named, ignored tests individually with at most three Cargo build jobs. The default profile is for quick development comparisons. Add `--release` on both runs to measure optimized code. Finish other builds first.

```sh
node scripts/benchmark-gpui.mjs --out=before.json
node scripts/benchmark-gpui.mjs --compare=before.json --out=after.json
```

Search uses 10,000 synthetic eight-player replays and calls the same filtering and sorting code as Local Replays. Each iteration checks the complete ordered result against an independently built answer. The timed interval excludes fixture generation, checking, watched marks, file access and drawing. The test clock uses UTC. Unit tests cover local date boundaries separately.

## Windows desktop tour

```sh
node scripts/benchmark-gpui.mjs --tour --out=tour-before.json
node scripts/benchmark-gpui.mjs --tour --compare=tour-before.json --out=tour-after.json
```

This also opens a 1280 by 800 GPUI window with fake services. Leave it visible on the same display, without interacting. It visits Chat, Play, Leaderboard, Maps, Replays and News once and then repeats the sequence 30 times. News is already open at login. Each row measures elapsed microseconds from dispatch to activation, render start or the first draw callback. These are cumulative, so do not sum them. Data downloads, display scanout and a populated live lobby are outside this test.

The first sample stands alone. Median, nearest-rank p95 and maximum use the 30 repeats. Negative deltas mean faster. Repeat complete runs on the same machine before interpreting small differences. The working set includes shared memory. CPU time is cumulative process time during the tour, excluding startup. Both come from the client test process. Keep raw JSON locally. Output paths must be new and comparisons require the same mode.

## Signed-in measurements

For a release build, set `FAF_LOG=faf_gpui::tabs=debug,warn` in the launching process, start the native client and sign in normally. Use the same window, account and cache state for each comparison. Visit the six tabs in the same order, waiting for each result before leaving. Use the online vaults and the ratings leaderboard, with no filter edits. Repeat several times. Close the client to flush logging. Remove the environment override afterwards.

```sh
node scripts/benchmark-gpui.mjs --from-log=client.log
```

Pass the actual log file from Diagnostics. Use a single session's lines for a comparison. The report reads only navigation metrics and prints no searches or player details. Keep original logs private. First and repeat draws are separate. Maps and ratings can also report a cached result before the ready result. Ready includes already loaded results and successful empty pages. The replay vault reports its ready result. These are frame callbacks, not a guarantee that every thumbnail is decoded. A missing result may mean a failed request or that navigation interrupted the load. Compare sample counts too.
