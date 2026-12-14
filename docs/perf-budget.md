# Performance Budget & Benchmarks

Priority order across Lumivy: **Performance > Readability > Design-agnostic simplicity**.

## Measured `--release` Baselines

Run directly from the workspace root:

```sh
cargo run -p lumivy-core --example bench_signals --release
cargo run -p lumivy --example bench_all --release
```

Latest measured release results (Windows x86_64):

| Metric | Measured (`--release`) | Budget / Invariant | Verification |
|---|---|---|---|
| `signal_single` (`Signal<u32>` -> `Effect`) | ~9.0 ns/set | <= 1,000 ns/set; exact 1 run/set | `bench_signals`, `bench_all` |
| `signal_batch_100` (100 sets in `batch()`) | ~4.0 ns/set | 1 coalesced run per batch | `bench_signals`, `bench_all` |
| `signal_diamond` (`A -> B(2A) + C(100A) -> E`) | ~57 ns/set | glitch-free; exact run counts | `bench_signals`, `diamond.rs` |
| `signal_large_batch_500` | ~8.5 us/batch | single flush per batch | `bench_all`, `perf_and_ergonomics.rs` |
| `signal_disposed_1000` (999 disposed + 1 live) | ~8.0 ns/set | dead subscribers pruned lazily | `bench_all`, `perf_and_ergonomics.rs` |
| `ssr_100_dynamic` (100 dynamic `<p>` nodes) | ~6.3 us/render | **1 heap alloc** (`allocs <= 1`) | `bench_all`, `ssr_alloc_count.rs` |
| `router_miss_50` / `router_partial_miss_10` | ~187–241 ns | **0 heap allocs** on miss | `bench_all`, `zero_alloc_miss.rs` |
| `lumivy_demo.wasm` raw `--release` | 1,134,716 B (debuginfo stripped) | Release profile: `opt-level=3`, `lto="thin"`, `panic="abort"` | `cargo build -p lumivy-demo --lib --target wasm32-unknown-unknown --release` |
| `lumivy_demo_bg.wasm` (`--profile wasm-release` + `wasm-bindgen`) | **115,982 B raw / 42,898 B gzip** | Size profile: `opt-level="z"`, `lto=true`, `strip="debuginfo"` | `cargo run -p lumivy-cli -- build --example demo --release --no-opt` |

The bundle measurements use Rust 1.100.0 on Windows, wasm-bindgen 0.2.130
and gzip level 9 without a filename. Release builds preserve target features
until wasm-bindgen removes symbol names and producer metadata. CI checks the
browser WASM before optional wasm-opt (140,000 B raw and 52,000 B gzip).
For historical comparison it also checks a fully stripped intermediate with
`CARGO_PROFILE_WASM_RELEASE_STRIP=true` (950,000 B before wasm-bindgen).

*Tip:* For minimal production bundles, use `--profile wasm-release` + `wasm-bindgen` (and optionally `wasm-opt -Oz`, integrated into `lumivy build` / `scripts/dev_server.py --release`) and serve with gzip/brotli compression.

## Live Browser DOM Benchmark (`examples/dom-bench`)

Measured in Chromium on `lumivy-dom-bench` (`wasm32-unknown-unknown`, `opt-level = 3`, `lto = "thin"`, `for_each` + `batch` + LIS keyed list reconciliation, median of 3 runs after warmup):

| Operation | Sync Median (ms) | Notes |
|---|---:|---|
| `create_1k` (1,000 rows) | **21.0** | Initial DOM row creation & signal/event wiring |
| `update_every_10th` (100 of 1,000 rows) | **0.3** | Batched text-node updates, 0 list reconciliation |
| `select_row` (1,000 rows) | **0.1** | O(1) per-row `Signal<bool>` class toggle (2 DOM nodes) |
| `swap_rows` (index 1 ↔ 998 of 1,000 rows) | **0.5** | Patience-sorting LIS reconciliation (**2 DOM moves** verified in `lumivy-web`) |
| `remove_row` (from 1,000 rows) | **0.5** | Scope disposal + single-row DOM removal |
| `append_1k` (1,000 → 2,000 rows) | **21.4** | Appends 1,000 keyed rows while preserving existing 1,000 |
| `clear_2k` (2,000 → 0 rows) | **16.0** | Disposes scopes and removes nodes |
| `create_10k` (10,000 rows) | **206.9** | Full 10,000-row reactive table creation |

Run locally via `cargo run -p lumivy-cli -- dev --example dom-bench --release --port 8092` and click **Run Benchmark Suite**.

## Regression Gate

1. Hard invariants (`ssr_alloc_count <= 1`, `zero_alloc_miss == 0`, diamond/batch run counts) are enforced deterministically by `cargo test --workspace`.
2. Latency or allocation regressions exceeding **+20%** against the current `main` baseline on the same machine (`--release`, median of 5 runs) block changes until explained or optimized.
