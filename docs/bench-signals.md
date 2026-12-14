# Signal `set` -> Effect latency (perf-budget #1)

First measurement of budget #1 from `docs/perf-budget.md`: one
`Signal<u32>`, one `Effect` that reads it via `get()` and increments a
counter. `set()` is synchronous, so this is the full
`set` -> effect-run -> return path, averaged over 1,000,000 `set()` calls.

## Result

Budget #1: **<= 1 us (1,000 ns) per `set()`, median**. Measured median is
about 22x below that.

| Series (separate processes) | Runs | Median ns/`set()` | Min | Max | Mean |
|---|---|---|---|---|---|
| A | 9 | 44.163 | 42.880 | 49.528 | 45.368 |
| B | 9 | 44.651 | 42.672 | 46.525 | 44.622 |
| **Combined** | **18** | **44.570** | **42.672** | **49.528** | **44.995** |

Combined median = 0.045 us per `set()` (44.570 ns), i.e. a factor of
~22.4 under the 1,000 ns budget. Even the slowest single process run
(49.528 ns) is ~20x under budget. An earlier exploratory series (same
timing loop, run while other builds were contending for the cargo lock)
gave a median of 58.464 ns (48.181–62.678, 9 runs) — still >17x under
budget; see Caveats.

Raw runs (`ns_per_set = elapsed_ns / 1_000_000`, printed by the program):

| Run | Series A elapsed_ns | Series A ns/`set()` | Series B elapsed_ns | Series B ns/`set()` |
|---|---|---|---|---|
| 1 | 45407812 | 45.408 | 42671797 | 42.672 |
| 2 | 49528008 | 49.528 | 43783477 | 43.783 |
| 3 | 43887226 | 43.887 | 45463750 | 45.464 |
| 4 | 43391992 | 43.392 | 43764648 | 43.765 |
| 5 | 47718281 | 47.718 | 44488242 | 44.488 |
| 6 | 42879922 | 42.880 | 46525469 | 46.525 |
| 7 | 47187930 | 47.188 | 45553750 | 45.554 |
| 8 | 44147031 | 44.147 | 44697071 | 44.697 |
| 9 | 44162773 | 44.163 | 44650625 | 44.651 |

Invariant checks (asserted in the same program, untimed; any failure
aborts the run — all passed):

- Effect runs exactly once at creation, exactly 1x per `set()` outside
  `batch()` (verified over warmup and over the timed 1,000,000 sets:
  `runs_delta == 1_000_000`, last seen value `999_999`).
- An effect that depends on a different signal runs 0x when this signal
  is set.
- Inside `batch()`, 100 sets coalesce to exactly 1 additional run.

The existing suite agrees: `cargo test -p lumen-core` passed
(4 unit + 18 integration + 1 doc test = 23 passed, 0 failed).

Verdict for budget #1: **met on this machine, with invariants intact.**
Use 44.6 ns (median, this machine/method) as the baseline for the
>20% regression rule in `perf-budget.md`.

## Post-scheduling measurement

After the scheduling change, one further measurement was reported for
the same reference (1 signal, 1 effect, 1,000,000 `set()` calls):

| | ns/`set()` |
|---|---|
| Before (median, 18 process runs above) | 44.6 |
| After scheduling (single run) | 63.8 |

The after value (63.8 ns) is a **single run of 1,000,000 sets measured
by the integrator with the `/tmp` harness** described under Method
below — not a median of >= 5 process runs, so it is not yet a new
median baseline under the method in `perf-budget.md`. It is ~19 ns
above the 44.6 ns before median and still ~15x under the 1 us
(1,000 ns) budget #1 (1,000 / 63.8 ≈ 15.7).

Committed bench example: **pending**. At the time of checking,
`crates/lumen-core/examples/bench_signals.rs` does not exist (there is
no `crates/lumen-core/examples/` directory and no reference to
`bench_signals` in the repo), so the `/tmp` harness reproduced under
Method remains the source of this measurement until that example lands.

## Method

Throwaway crate outside the repo, `/tmp/opencode/bench-signals-lumen/`
(not committed; `/tmp` may not persist, so the full harness is reproduced
below). `lumen-core` is a path dependency. The throwaway declares the
workspace release profile itself (`opt-level = 3`, Thin-LTO,
`codegen-units = 1`, `panic = "abort"`), because a workspace profile only
applies when lumen is the build root:

```toml
[package]
name = "bench-signals-lumen"
version = "0.1.0"
edition = "2021"

[dependencies]
lumen-core = { path = "/root/projects/lumen/crates/lumen-core" }

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
panic = "abort"
```

Harness (`src/main.rs`, core shown; the full program additionally asserts
the untimed unrelated-effect and `batch()` invariants above):

```rust
use lumen_core::{batch, signal, Effect};
use std::cell::Cell;
use std::hint::black_box;
use std::rc::Rc;
use std::time::Instant;

fn main() {
    let s = signal(0u32);
    let runs = Rc::new(Cell::new(0u32));
    let last = Rc::new(Cell::new(0u32));
    let _e = Effect::new({
        let s = s.clone();
        let runs = runs.clone();
        let last = last.clone();
        move || {
            let v = s.get();
            last.set(black_box(v));
            runs.set(runs.get().wrapping_add(1));
        }
    });
    assert_eq!(runs.get(), 1, "initial effect run");

    const WARMUP: u32 = 100_000;
    for i in 0..WARMUP {
        s.set(black_box(i));
    }
    assert_eq!(runs.get(), 1 + WARMUP, "warmup: exactly 1 run per set");

    let runs_before = runs.get();
    const N: u32 = 1_000_000;
    let t = Instant::now();
    for i in 0..N {
        s.set(black_box(i));
    }
    let elapsed_ns = t.elapsed().as_nanos();
    assert_eq!(runs.get().wrapping_sub(runs_before), N);
    assert_eq!(last.get(), N - 1);
    println!("n={N} elapsed_ns={elapsed_ns} ns_per_set={:.3}",
             elapsed_ns as f64 / N as f64);
}
```

Run (binary invoked directly, not via `cargo run`, 9 separate processes
per series; median taken over process runs as `perf-budget.md` requires):

```bash
cargo build --release   # in /tmp/opencode/bench-signals-lumen
for i in $(seq 1 9); do ./target/release/bench-signals-lumen; done
```

Timing covers only the 1,000,000-`set()` loop (`Instant::now()` around
it). Warmup (100,000 sets) absorbs first-run effects. `black_box` on the
value in the loop and in the effect, plus post-loop assertions on the
run counter and last value, keep the compiler from removing the work.

Environment (2026-12-14): Linux 6.17.0-PRoot-Distro on aarch64, 8 CPUs
(heterogeneous ARM; `lscpu`/`cpuinfo` report Cortex-A720 and Cortex-A520),
`rustc`/`cargo` 1.99.1 (58cf8f9c3 2026-10-13), `--release` as above.

## Caveats

- **Average, not percentile.** This is total time / 1,000,000 sets. There
  is no per-call histogram, so p99/max single-`set()` latency (e.g. a
  scheduler preemption inside the loop) is not measured.
- **Minimal reference only.** 1 signal, 1 subscriber, `u32` (cheap
  `Clone`), trivial effect body (`get()` + two `Cell` stores). Real
  bindings (string formatting, DOM/text-node writes via `lumen-web`,
  multiple subscribers per signal, larger effect registries) cost more.
  This number is the `lumen-core` floor for one reactive hop, not a UI
  update cost. It does include the current implementation's per-`set()`
  work: `RefCell` borrows, cloning the subscriber `Vec` in `notify_all`,
  the registry `HashMap` lookup in `current()`, and tracker push/pop.
- **Machine noise.** Shared/parallel machine: cargo lock waits were
  observed from concurrent builds during the session, the exploratory
  series median was 58.464 ns vs. 44.2/44.7 ns for the two final series,
  and within the final series max/min differ by ~15%. Heterogeneous ARM
  cores and CPU frequency scaling can also shift results between
  processes. Treat the absolute value as machine-specific; comparisons
  must reuse the same machine and method (median of >= 5 process runs),
  per the regression rule in `perf-budget.md`.
- **Single thread, native only.** Effects here are thread-local
  (`thread_local!` registry/tracker); no cross-thread or contention cost
  is measured. No WASM/browser (wasm32) numbers — those need a separate
  measurement.
- **Timer scale.** Each timed loop runs ~43–50 ms; `Instant` overhead is
  negligible at this scale, but the method would not resolve a single
  `set()` in isolation.
- **Not a committed harness.** The bench crate lives in `/tmp` and is not
  part of the repo or CI (no `benches/`/Criterion yet, see
  `perf-budget.md`). Until a harness ticket lands this baseline, re-run
  the reproduced program above before/after any `lumen-core` change;
  a >20% median increase on the same machine should block the merge.
- **Scope.** Only budget #1 is covered here. Budgets #2 (SSR
  allocations), #3 (CSS size), and #4 (WASM bundle) are not measured by
  this program.
