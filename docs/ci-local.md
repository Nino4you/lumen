# Local CI Verification

Commands matching `.github/workflows/ci.yml` plus local `todo-app` WASM & benchmark checks:

```sh
# 1. Formatting
cargo fmt --check

# 2. Lints (all targets: lib, tests, bins, examples)
cargo clippy --workspace --all-targets

# 3. Full unit, integration, and doc test suite
cargo test --workspace

# 4. WASM release build (demo) & todo-app check
cargo build -p lumen-demo --target wasm32-unknown-unknown --release
cargo check --manifest-path examples/todo-app/Cargo.toml --target wasm32-unknown-unknown
```

Optional release performance smoke-check:

```sh
cargo run -p lumen-core --example bench_signals --release
cargo run -p lumen --example bench_all --release
```
