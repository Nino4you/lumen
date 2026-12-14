# Bundle size — `lumen-demo` (wasm32, release)

> Update 2026-12-14 (Integration, Welle 6): re-measured **920'121 B raw /
> 199'120 B gzip** — supersedes both the 824'021 / 176'266 post-minimization
> value and the 874'156 / 189'027 baseline measured below. Growth vs. the
> minimized build is the new BoundBool/dialog/forms code; gzip remains
> under the 204'800 B budget.

First measured baseline for budget #4 in `docs/perf-budget.md`
(WASM-Bundle Demo). Per that file: a value without measurement does
not count as met, so this file records the measurement instead of
claiming compliance from the build alone.

- Date: 2026-12-14 (UTC)
- Toolchain: `cargo 1.99.1 (5f94df478 2026-08-27)`,
  `rustc 1.99.1 (58cf8f9c3 2026-10-13)`
- Target: `wasm32-unknown-unknown` (already installed; `rustup target
  list --installed` also shows `aarch64-unknown-linux-gnu`)
- Working directory: `/root/projects/lumen`

## Commands (exactly as run)

```sh
cargo build -p lumen-demo --target wasm32-unknown-unknown --release
wc -c target/wasm32-unknown-unknown/release/lumen_demo.wasm
gzip -c target/wasm32-unknown-unknown/release/lumen_demo.wasm | wc -c
gzip -9 -c target/wasm32-unknown-unknown/release/lumen_demo.wasm | wc -c
```

Build result: success (`Finished release profile in 47.15s`).
This supersedes `docs/wasm-build-check.md`, which recorded a
compilation failure in `lumen-web` (debug build, earlier state);
the release build above compiles `lumen-web` and `lumen-demo`
without errors.

## Measured sizes

Budget artifact per `docs/perf-budget.md` #4 is the raw Cargo
cdylib output `lumen_demo.wasm` (note underscore). The sibling
`lumen-demo.wasm` (demo binary, 881,826 bytes) is **not** the
budget artifact and is listed only to avoid confusion.

| Artifact | Raw bytes | `gzip -c` (default) | `gzip -9 -c` |
|---|---:|---:|---:|
| `lumen_demo.wasm` (cdylib, budget artifact) | **874,156** (853.7 KiB) | **189,027** | 185,540 |
| `lumen-demo.wasm` (binary, for reference) | 881,826 | — | — |

- SHA-256 of `lumen_demo.wasm`:
  `07f5faf3af06a844a47435768ff5a39aca76f290fe55511d74bbddc296f9c14f`
- Sizes are deterministic: `gzip -c` repeated 3x gave 189,027
  bytes each time. Gzip ratio (default): 21.6 % of raw.

## Comparison to budget #4

Budget #4 (`docs/perf-budget.md`): **<= 524,288 bytes (512 KiB)
raw**, <= 204,800 bytes gzip. Type there: *aspirational*
(aim for it, no automatic block).

| Metric | Measured | Budget | Verdict |
|---|---:|---:|---|
| Raw | 874,156 | 524,288 | **Exceeded: 166.7 % of budget (+349,868 bytes, +66.7 %)** |
| Gzip (`gzip -c`, the method in perf-budget) | 189,027 | 204,800 | Met: 92.3 % of budget (−15,773 bytes margin) |
| Gzip-9 (context only, not the budget method) | 185,540 | 204,800 | Met: 90.6 % of budget |

Consequences per the regression rule in `docs/perf-budget.md`:
the raw overage alone does not auto-block (aspirational), but this
measurement is now a baseline — from here, a > 20 % increase over
874,156 raw / 189,027 gzip blocks merges, and any PR touching the
demo WASM must carry before/after values.

## Where the bytes are (section payload sizes)

Parsed from the measured file's section headers (payload bytes,
without section header/id overhead):

| Section | Payload bytes |
|---|---:|
| `custom:__wasm_bindgen_unstable` | 366,495 |
| `code` | 235,355 |
| `export` | 159,523 |
| `custom:name` | 105,999 |
| `data` | 2,992 |
| `import` | 1,572 |
| `function` | 1,520 |
| `type` | 215 |
| `element` | 177 |
| `custom:target_features` | 148 |
| `custom:producers` | 77 |
| `global` / `memory` / `table` | 25 / 3 / 5 |

No DWARF/debug custom sections are present. The two
wasm-bindgen-related payloads (366,495 + 159,523) dominate because
this is the **raw Cargo cdylib `.wasm` before `wasm-bindgen` CLI
processing**. `docs/perf-budget.md` states explicitly that the
later `.wasm` + JS-glue web bundle is a separate, still-to-be-defined
value and must not be silently equated with this number. No
post-processed size is claimed here: `wasm-bindgen`, `wasm-opt`,
and `twiggy` are not installed in this environment (checked with
`command -v`).

## Size levers — current state and what is left

Current workspace release profile (`Cargo.toml`, `[profile.release]`):

```toml
opt-level = 3
lto = "thin"
codegen-units = 1
panic = "abort"
```

There is no `strip = ...` key, and no `.cargo/config.toml`.

1. **`panic = "abort"` — already set.** No remaining gain from
   this lever in the current profile. (Verified in `Cargo.toml`;
   the size effect of abort vs. unwind was not separately measured.)
2. **`lto = "thin"` — already set**, with `codegen-units = 1` and
   `opt-level = 3`. Switching thin -> `fat` LTO is unmeasured
   here and costs build time; it is a candidate follow-up ticket
   with before/after sizes, not a claim.
3. **`strip` / name section — partially tested, no easy win.**
   `llvm-strip --strip-debug --strip-unneeded` on a copy of the
   artifact (in `target/`) changed the raw size by **0 bytes**
   (874,156 -> 874,156). Hand-removing only the `name` custom
   section from a copy gives 768,153 bytes raw (−106,003,
   −12.1 %) and 162,365 bytes gzip-default: an upper-bound
   estimate for name-section removal, **not** a measured
   `strip = "symbols"` build (that needs a profile change, which
   is out of scope for this ticket). Even that estimate stays
   above the 512 KiB raw budget.
4. **`wasm-bindgen` CLI + `wasm-opt` post-processing — unmeasured.**
   This is the likely main lever for the export /
   `__wasm_bindgen_unstable` payloads, but the tools are not
   installed here, and per `docs/perf-budget.md` the resulting
   web bundle is a separate metric to define first.
5. **`opt-level = "s"` / `"z"` — unmeasured, trades against the
   Performance-first priority** in `AGENTS.md`. Only acceptable
   with before/after bundle sizes plus the signal-latency
   measurement from budget #1.
6. **Dependency diet — unmeasured.** `web-sys` features are
   already narrowed in `crates/lumen-web/Cargo.toml` and
   `crates/lumen-router/Cargo.toml`; the demo's own wasm-only
   `web-sys = "0.3"` entry lists no features. Any narrowing must
   be measured, not assumed.
7. **Delivery compression — measured, small.** `gzip -9` saves
   3,487 bytes vs. default gzip (189,027 -> 185,540) on this file.
   Compression at delivery does not change the raw-budget verdict.
   `brotli` is not installed here, so no brotli value is claimed.

Bottom line: raw size misses budget #4 by +66.7 %, gzip meets it
with 7.7 % margin. Closing the raw gap needs the post-processing
lever (#4) and/or a measured profile experiment (#2/#3/#5) as
follow-up tickets — none of those numbers exist yet.

## Verification

- `cargo test -p lumen-demo` (per `AGENTS.md` rule 4): passed,
  0 tests run (0 passed / 0 failed). This ticket changes no code.
- The canonical release artifact above was re-checked after that
  test run (`wc -c`, both gzip levels, SHA-256 unchanged).
