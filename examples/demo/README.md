# Lumivy counter

From the repository root, render the initial HTML and run the snapshot tests.

```sh
cargo run -q -p lumivy-demo
cargo test -p lumivy-demo
```

`src/lib.rs` defines `app()` once. The native entry in `src/main.rs` renders
it inside `with_ssr_scope`. The browser entry in `src/lib.rs` mounts it into
`#app` in `index.html`. The button increments the count and updates its
bound text. Both entries start with `Klicks: 0`.

For an interactive preview, install the WASM prerequisites and run the CLI.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130
cargo run -p lumivy-cli -- dev --example demo --port 8080
```

Open <http://127.0.0.1:8080/>. To create a bundle and exit, run
`cargo run -p lumivy-cli -- build --example demo --release --json`.
