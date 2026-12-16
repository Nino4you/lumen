# Code Splitting and Lazy Loading

A Lumivy app ships as one WebAssembly module. Every component, route and
helper is in it, also those the first page never shows. Code splitting moves
code that is not needed at start into chunks that load on demand.

Status (December 2026): measuring and `#[lazy]` are on main. The splitter
behind `lumivy build --split` and lazy routes follow; until then `#[lazy]`
functions run without a chunk, so apps can adopt the API now.

## Measure first

`lumivy build` lists each bundle file with raw and gzip size and the
initial load. `--breakdown` shows code per crate and the largest functions.
Budgets in `[package.metadata.lumivy.budget]` make release builds fail when
they grow. See [Bundle budgets](perf-budget.md#bundle-budgets).

## `#[lazy]` functions

```rust
use lumivy::{lazy, view, View};

#[lazy]
fn chart(points: Vec<(f64, f64)>) -> View {
    // Large rendering code that only this view needs.
    let n = points.len();
    view! { <figure>{n}" points"</figure> }
}

async fn show_chart() -> View {
    chart(vec![(0.0, 1.0)]).await
}
```

`#[lazy]` turns `fn f(args) -> T` into `async fn f(args) -> T`:

- In a split build the body, and everything only it uses, moves into
  `chunks/chart.wasm`. The first `.await` fetches and instantiates the
  chunk; later calls go straight to the code.
- In every other build (native tests, SSR, `lumivy dev`, release builds
  without `--split`) the body is called directly. The future is ready on
  its first poll, so there is no extra cost.
- `#[lazy(name)]` groups functions into one chunk. The default chunk is the
  function's name.
- Lazy functions are plain free functions: no generics, `self`, `where`
  clauses or `async`; parameters are `name: Type`.

Await a lazy function where the UI can wait, such as in `spawn_local`, a
`suspense_future` or a route that loads its page.

## Plan

1. Measure and budget bundles (done).
2. `#[lazy]` functions (done, runs without splitting).
3. `lumivy build --release --split`: a WebAssembly splitter after the cargo
   build, the chunk loader and `dist/chunks.json` (chunk files and their
   dependencies, for preload links).
4. Lazy routes with preload on hover or when a link becomes visible.

Islands and resumability use the same loader: an island's code loads when
it hydrates or on its first interaction.
