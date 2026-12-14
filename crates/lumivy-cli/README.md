# lumivy-cli

The zero-dependency `lumivy` executable creates, checks, bundles and serves
Rust web apps. From a framework checkout, install the CLI and create an app.

```sh
cargo install --path crates/lumivy-cli --locked
lumivy templates --json
lumivy new my-app --template form --lumivy-path crates/lumivy
cd my-app
lumivy guide
lumivy guide --search bind:value
lumivy guide forms
lumivy check --json
cargo run --quiet
```

`new` uses the local facade automatically from the framework root.
Otherwise it defaults to the Git repository. To share a local checkout
across projects set `LUMIVY_PATH` to the facade directory. The explicit
`--lumivy-path` flag takes priority and resolves relative to the caller. The destination must be new or empty.

For browser builds, add the WASM target and install the matching bundler.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130
lumivy doctor --wasm
lumivy check --wasm
lumivy build --release --json
lumivy dev --port 8080
```

`dev` watches for changes and keeps running. All other commands accept
`--json`. Use the exit code and the top-level `ok` field to check success.
See the [JSON contract](../../docs/agents.md#json-contract) and
[offline guide](guide.md) for examples.

MIT — see [LICENSE](../../LICENSE).
