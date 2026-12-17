# Code Splitting and Lazy Loading

A Lumivy app ships as one WebAssembly module. Every component, route and
helper is in it, also those the first page never shows. Code splitting moves
code that is not needed at start into chunks that load on demand.

Status (December 2026): measuring, `#[lazy]`, `lumivy build --split`,
lazy routes and splitting address-taken functions and data are on main.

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

- In a split build (`lumivy build --release --split`) the body, and the
  code only it uses, moves into `chunks/chart.wasm`. The first `.await` fetches and instantiates the
  chunk; later calls go straight to the code.
- In every other build (native tests, SSR, `lumivy dev`, release builds
  without `--split`) the body is called directly. The future is ready on
  its first poll, so there is no extra cost.
- `#[lazy(name)]` groups functions into one chunk. The default chunk is the
  function's name.
- Lazy functions are plain free functions: no generics, `self`, `where`
  clauses or `async`; parameters are `name: Type`.

Await a lazy function where the UI can wait, such as in `spawn_local` or
a `suspense_future`.

## Lazy routes

A route can load its page from a chunk and show a fallback while it loads:

```rust
use lumivy::router::{link, routes_view, Routes};
use lumivy::{lazy, render_to_string, view, View};

#[lazy(report)]
fn report_page() -> View {
    view! { <h1>"Bericht"</h1> }
}

let routes = Routes::new().lazy_route(
    "/report",
    "report",
    |_| report_page(),
    || view! { <p>"Lade Bericht..."</p> },
);
let router = routes.router_at("/report");
let page = routes_view(&router, &routes);
assert_eq!(render_to_string(&page), "<lumivy-route data-lumivy-preload=\"report\" style=\"display:contents\"><h1>Bericht</h1></lumivy-route>");
assert!(render_to_string(&link(&router, "/report", "Bericht"))
    .contains(r#"data-lumivy-preload="report""#));
```

`lazy_view(future, fallback)` renders directly when the future is ready on
its first poll (non-split builds and loaded chunks), otherwise it shows the
`fallback` until the future resolves. `Routes::lazy_route` uses it for the
page loader. Links built with `link` or `nav_link` to a lazy route carry
`data-lumivy-preload="<chunk>"`; a split build fetches the chunk on hover,
focus or when the link enters the viewport, so the click usually finds the
chunk ready. `preload_chunk("<chunk>")` starts the fetch manually. A failed
speculative load is discarded and retried on the next trigger.

The fullstack example has a lazy `/report` route and is built with
`--split` in the browser test. SSR wraps the lazy route in
`<lumivy-route data-lumivy-preload="report" style="display:contents">`;
`hydrate_app_auto` finds these markers and waits for the required chunks before
building and hydrating, so a direct `/report` load reuses the server HTML
without application code. It returns the `Mount` immediately and hydrates in a
spawned task; a chunk load failure throws asynchronously and leaves the SSR
markup unhydrated. Client-side navigation still uses `lazy_view` and its
fallback while the chunk arrives.

## Split builds

```sh
lumivy build --release --split
```

writes the usual bundle plus `chunks/<name>.wasm` per chunk and
`chunks.json`:

```json
{"version":1,"chunks":{"chart":{"file":"chunks/chart.wasm","entries":["__lumivy_lazy#chart#app::chart"]}}}
```

The size report marks chunks as `(on demand)` and leaves them out of
`initial`; `chunk-gzip` in `[package.metadata.lumivy.budget]` limits each
one. Serve the folder as it is: the loader fetches chunks relative to the
app's JS.

`examples/lazy-report` is a small app with a `#[lazy]` report; the browser
smoke test checks that its chunk loads once, on the first click. After
moving its address-taken functions and data, the release `--no-opt` build
has an initial load of 77,256 bytes raw (27,929 gzip) and a report chunk of
35,294 bytes raw (14,826 gzip); the budget covers the larger chunk. The
fullstack example adds a lazy `/report` route: in the release `--no-opt`
build `chunks/report.wasm` is 3,357 bytes raw (1,867 bytes gzip), the main
wasm is 153,812 bytes gzip and the initial load is 164,891 bytes gzip
within the budget. The smoke test checks preload on visibility and hover,
retry after a failed preload, the loaded route and direct SSR hydration
including trailing slashes and percent-encoded paths.

### How it works

1. `--split` turns on the `lumivy/split` feature and links with
   `--emit-relocs` and `--growable-table`. Each `#[lazy]` body is then a
   WebAssembly export named `__lumivy_lazy#<chunk>#<path>`; the async
   function loads it and calls it through a function pointer, with
   arguments and result passed in memory.
2. Before `wasm-bindgen`, the CLI's splitter reads the relocations to find
   every direct call. Code reachable only from a chunk's entries moves into
   the chunk. In the main module those functions shrink to a 3-byte
   `unreachable` body, so no function index changes and `wasm-bindgen` and
   `wasm-opt` see an ordinary module.
3. A chunk imports the app's memory, function table and globals. It calls
   main-module functions through small stubs and table slots that the main
   module reserves for them. Address-taken functions (vtables, closures)
   and data (strings, statics) that only one chunk uses move too: the chunk
   initializes the original table slots and memory ranges when it loads.
   Main keeps stub entries for moved table functions because wasm-bindgen
   expects the original table segment present.
4. On first use the loader (`lumivy-web`, about 1 KB) fetches and
   instantiates the chunk once, adds the entry to the function table and
   caches the index.

### Limits

Every chunk carries a build identifier checked before instantiation; an old page rejects chunks from a newer deployment instead of running them against stale memory and table offsets.

- Address-taken functions and data move when only one chunk uses them.
  Functions or data that main also uses, data shared by two chunks, and
  passive segments stay in the main module. Memory addresses do not move:
  main and chunks initialize disjoint byte ranges at the original offsets.
- Splitting pays off for large views and computations, not for a few lines
  that mostly format text.
- Code that two chunks need stays in the main module.
- A lazy function that the main module also calls directly cannot be
  split; the build reports it.
- Active data segments must not overlap each other, and modules using
  bulk-memory data instructions (`memory.init` / `data.drop`, marked by a
  data-count section) are rejected by the splitter.
- A failed chunk load throws a JavaScript error naming the chunk.
- `lumivy dev` does not split; it calls lazy functions directly.

## Plan

1. Measure and budget bundles (done).
2. `#[lazy]` functions (done).
3. `lumivy build --release --split` with the chunk loader and
   `chunks.json` (done).
4. Lazy routes with preload on hover or when a link becomes visible, and a
   measurement on the fullstack example (done).
5. Move address-taken functions and data that only a chunk uses (done).

Islands and resumability use the same loader: an island's code loads when
it hydrates or on its first interaction.
