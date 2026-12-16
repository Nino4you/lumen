# Code Splitting and Lazy Loading

A Lumivy app ships as one WebAssembly module. Every component, route and
helper is in it, also those the first page never shows. Code splitting moves
code that is not needed at start into chunks that load on demand.

Status (December 2026): measuring, `#[lazy]`, `lumivy build --split` and
lazy routes are on main. Hydrating server-rendered lazy pages follows.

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

Await a lazy function where the UI can wait, such as in `spawn_local`, a
`suspense_future` or a route that loads its page.

## Lazy routes and views

`lazy_view(future, fallback)` shows the view a lazy function yields. It
polls the future once: when the code is already there (every build except
a split one, or a chunk loaded before) the view is used directly, with the
same HTML as a plain call. Otherwise `fallback` shows until the chunk has
loaded.

```rust
use lumivy::router::{link, routes_view, Routes};
use lumivy::{lazy, lazy_view, preload_chunk, view, View};

#[lazy(table)]
fn table_page(rows: u32) -> View {
    view! { <p>{rows}" rows"</p> }
}

let routes = Routes::new()
    .route("/", |_| view! { <h1>"Start"</h1> })
    .route("/table", |_| lazy_view(table_page(5), || view! { <p>"Loading"</p> }));
let router = routes.router_at("/table");
let page = view! {
    <nav>
        <span on:mouseenter={|_| preload_chunk("table")}>{link(&router, "/table", "Table")}</span>
    </nav>
    {routes_view(&router, &routes)}
};
assert!(lumivy::render_to_string(&page).contains("5 rows"));
```

`preload_chunk(name)` starts loading a chunk in the background, for
example on hover, so the click finds it ready. It does nothing outside
split builds.

Server-rendered pages that hydrate: a lazy page renders in full on the
server, but in a split build the browser would see the fallback until the
chunk is there, so hydration would not match. Until hydration waits for
the chunks a page used, split only what appears after an interaction (a
dialog, a report, a route reached by navigation) or use islands with
`add_lazy`.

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

`examples/lazy-report` is a small app with a `#[lazy]` report and a lazy
route. The browser smoke test checks that the report's chunk loads once, on
the first click, and that hovering the route's link preloads its chunk.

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
   module reserves for them.
4. On first use the loader (`lumivy-web`, about 1 KB) fetches and
   instantiates the chunk once, adds the entry to the function table and
   caches the index.

### Limits

- Data (string constants, statics) and functions whose address is taken
  (trait objects, closures in vtables, `core::fmt` formatting) stay in the
  main module. Splitting pays off for large views and computations, not
  for a few lines that mostly format text.
- Code that two chunks need stays in the main module.
- A lazy function that the main module also calls directly cannot be
  split; the build reports it.
- A failed chunk load throws a JavaScript error naming the chunk.
- `lumivy dev` does not split; it calls lazy functions directly.

## Plan

1. Measure and budget bundles (done).
2. `#[lazy]` functions (done).
3. `lumivy build --release --split` with the chunk loader and
   `chunks.json` (done).
4. Lazy routes with `lazy_view` and `preload_chunk` (done).
5. Hydration that loads the chunks a server-rendered page used first.
6. Move address-taken functions and data that only a chunk uses.

Islands and resumability use the same loader: an island's code loads when
it hydrates or on its first interaction.
