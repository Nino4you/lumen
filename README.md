# Lumen

[![CI](https://github.com/Nino4you/lumen/actions/workflows/ci.yml/badge.svg)](https://github.com/Nino4you/lumen/actions/workflows/ci.yml)

**A performance-first web frontend framework in Rust.**

Lumen renders your UI once and then updates *only* what changed: fine-grained
signals instead of a virtual DOM, one effect per text node or attribute,
Material 3 design out of the box, and the same view tree for server rendering
and for the browser.

```rust
use lumen::{el, signal, Effect};

let count = signal(0i64);
let label = signal("Clicked 0 times".to_string());

// Mirror the counter into the label signal. The renderer binds the
// label to a single text node, so a click rewrites only that node.
let _effect = Effect::new({
    let count = count.clone();
    let label = label.clone();
    move || label.set(format!("Clicked {} times", count.get()))
});

let view = el("main")
    .child(el("p").child(label).build())
    .child(
        el("button")
            .attr("type", "button")
            .onclick({
                let count = count.clone();
                move || count.update(|n| *n += 1)
            })
            .child("Increment")
            .build(),
    )
    .build();
```

Components are plain functions returning a view. No macros to learn, no
component trait, no lifecycle hooks:

```rust
use lumen::material::{app_bar, button, card, ButtonVariant};
use lumen::{el, View};

fn page() -> View {
    el("main")
        .child(app_bar("My App"))
        .child(card(button("Save", ButtonVariant::Filled, || {})))
        .build()
}
```

## Why Lumen is fast

- **No virtual DOM.** There is no diffing pass. A signal remembers the
  effects that read it; when the value changes, exactly those effects run —
  typically one DOM text-node write or one attribute set.
- **Glitch-free propagation.** Derived values (`Computed`) settle before
  effects run, so an effect never observes a half-updated diamond of
  dependencies. `batch()` coalesces bursts into one run per effect.
- **Measured, not promised.** A `set()` that reaches one effect costs
  roughly **50 ns** on a modern ARM core (median over 1M sets, release
  build). The benchmark ships with the repo:
  `cargo run -p lumen-core --example bench_signals --release`.
- **Zero-cost theming.** The Material 3 palette is a static table turned
  into CSS custom properties — no color math at startup, and switching
  light/dark is a class swap, not a re-render.

## Features

- **Reactivity** — `signal`, `Effect`, `Computed`, `batch()`, plus
  allocation-free borrowed reads (`with` / `with_untracked`)
- **Views** — readable builder API, list helper (`each`), text
  interpolation, conditional rendering, server-side string rendering and
  a streaming writer — all over one shared view tree
- **WASM rendering** — mounts once into the browser DOM, then updates
  individual nodes; event listeners are cleaned up when the mount is dropped
- **Forms** — two-way bound text fields, validation-friendly error states,
  submit handling
- **Routing** — path patterns with `:params` and `*wildcards`, specificity
  priority (static > param > wildcard), percent-decoding, query parsing,
  typed params, history integration
- **Material 3** — all 33 color roles generated with `SchemeTonalSpot`
  from seed `#4F5BD5`, light and dark, plus components: buttons, cards,
  chips, switches, checkboxes, lists, dialogs, snackbars, layout pieces
  and more
- **i18n** — a small, dependency-free localization crate (`lumen-i18n`)

## Quick start

```sh
cargo test --workspace        # run the test suite
cargo run -p lumen-demo       # print the demo app as a static HTML page
```

Serve the demo in a real browser (requires the
`wasm32-unknown-unknown` target and `wasm-bindgen-cli`):

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli   # once
./scripts/serve-demo.sh          # http://localhost:8080
```

## Workspace layout

| Crate | Contents |
|---|---|
| `lumen-core` | Signals, effects, computed values, batching |
| `lumen-view` | View tree, builders, server rendering |
| `lumen-web` | WASM DOM renderer (native builds use SSR) |
| `lumen-router` | Routing, params, query strings |
| `lumen-material` | Material 3 tokens and components |
| `lumen-i18n` | Localization primitives |
| `lumen` | Facade re-exporting the crates above |
| `examples/demo` | Counter demo (native SSR + WASM) |
| `examples/todo-app` | Todo demo with two-way bound input |

## Design

Colors follow [Material 3](https://m3.material.io): a single seed color
(`#4F5BD5`) generates the full tonal palette for light and dark schemes.
Components style themselves exclusively through CSS custom properties
(`var(--md-primary)` and friends), so restyling an app — or offering a
dark-mode toggle — never touches component code.

## Status

Lumen is at **0.1.0**: the core (signals, rendering, routing, Material 3,
forms) is tested and builds for both native and `wasm32-unknown-unknown`,
but APIs may still change between 0.x releases. Known limitations and
the planned roadmap live in [`docs/`](docs/), starting with
[the roadmap](docs/ROADMAP_100.md) and the
[performance budget](docs/perf-budget.md) every change is measured
against.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). In short: performance first,
readability second, design third — and run `cargo test -p <your-crate>`
before opening a pull request.

## License

MIT — see [LICENSE](LICENSE).
