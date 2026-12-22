# Logic function latency benchmark

Measures how long MCS takes from the moment a telemetry value crosses a logic function's
threshold to the moment the function's command arrives at the vehicle (end to end, over real
loopback UDP). Logic functions run in Rust (`src-tauri/crates/mcs-logic`) since 2026-12-03; before
that they ran in the UI (`src/logic/engine.ts`), and a Rust prototype (`logic_bench_rust`) was
measured against that UI engine to decide the move. Results of both are below.

Parts:

- `src-tauri/crates/mcs-vehicle/examples/logic_bench_vehicle.rs`: the fake vehicle and the clock.
  Battery idles at 99 %; trial k drops it to b = k % 60 + 1 and waits for DO_SET_SERVO b.
- `src-tauri/crates/mcs-vehicle/examples/logic_bench_rust.rs`: Rust prototype engine (event-driven or
  100 ms polling) with the same 60 functions and repeat guard. A prototype, not the real engine.
- `ui.mjs`: installs the same 60 functions in a running MCS over the WebView2 debug port, adds
  probes (real period of a 250 ms timer, telemetry gaps), loads the JS thread, minimizes / restores.

## Run

From Git Bash, repo root (PATH with cargo + node). Build once:

```sh
(cd src-tauri && cargo build --release -p mcs-vehicle --example logic_bench_vehicle --example logic_bench_rust)
V=src-tauri/target/release/examples
```

Rust prototype:

```sh
$V/logic_bench_rust 14562 event &   # or: poll
$V/logic_bench_vehicle 14562 100 10 rust-event
```

MCS (its engine, whatever it is): start MCS as in `.agents/skills/drive-mcs` (throwaway WebView2 profile, debug port 9334) with `MCS_AUTOCONNECT=udp:14561`, then:

```sh
node scripts/logic-bench/ui.mjs setup
$V/logic_bench_vehicle 14561 100 10 ui-visible
node scripts/logic-bench/ui.mjs load 50      # JS thread busy 50 %; `load 0` to stop
node scripts/logic-bench/ui.mjs minimize     # > 5 min; did not throttle on 2026-12-02: recheck after WebView2 / Tauri upgrades
node scripts/logic-bench/ui.mjs stats
```

Arguments of the vehicle: `<gcs port> <trials> [SYS_STATUS rate Hz, default 10] [label]`. It
prints one CSV line per trial (`label,trial,seconds,latency ms | MISS`) and a SUMMARY line. A
miss = no command within 5 s.

Never run it against a real vehicle or a port Mission Planner uses: it sends servo commands.

## Results (2026-12-02 / 03, this dev PC, 60 functions, SYS_STATUS 10 Hz, dev build)

| Run                                   | Engine                                  | Misses    | Median | p95 | Max (ms) |
| ------------------------------------- | --------------------------------------- | --------- | ------ | --- | -------- |
| ui-visible                            | UI (JS, 250 ms timer + 100 ms debounce) | 0/100     | 83     | 132 | 138      |
| ui-load50 (JS thread busy 50 %)       | UI                                      | 0/100     | 84     | 154 | 179      |
| ui-load90                             | UI                                      | 0/60      | 90     | 192 | 240      |
| ui-reload (page reloaded mid-run)     | UI                                      | 0/40      | 95     | 130 | 349      |
| ui-crash (renderer crashed mid-run)   | UI                                      | **11/14** | -      | -   | -        |
| rust-in-mcs                           | Rust (mcs-logic, 20 Hz)                 | 0/100     | 33     | 57  | 64       |
| rust-in-mcs, JS thread busy 50 %      | Rust                                    | 0/100     | 35     | 55  | 63       |
| rust-in-mcs, renderer crashed mid-run | Rust                                    | **0/40**  | 36     | 53  | 54       |

Most of the Rust engine's time is waiting for its next 50 ms evaluation (the prototype's
event-driven mode answered in 0.1 ms); the rest is telemetry arriving. To crash the renderer:
CDP `Page.crash` on the main page (see `scripts/lib/cdp.mjs`).
