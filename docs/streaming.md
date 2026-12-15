# Async SSR Streaming (`lumivy-view`)

Lumivy can stream server-rendered HTML over a minimal, dependency-free async
writer. Suspense boundaries created with `suspense_future` render their fallback
in the first shell, and their resolved views arrive later as out-of-order
`<template>` chunks.

## API

- `suspense_future(future, fallback)` — creates a `View::AsyncSuspense` boundary
  driven by any `Future<Output = View>`. Synchronous rendering
  (`render_to_string`, `render_to_writer`, browser mount/hydration) renders the
  fallback only.
- `AsyncWrite` — minimal async byte sink with `poll_write` and `poll_flush`
  (mirrors the essential `tokio::io::AsyncWrite` methods). `Vec<u8>` implements
  it for buffered output and tests.
- `render_to_async_writer(&view, &mut writer).await` — writes and flushes the
  shell, then polls all pending boundary futures concurrently. Each resolved
  view is written and flushed as soon as its future completes.

```rust
use lumivy::{render_to_async_writer, suspense_future, view};

let page = view! {
    <main>
        <h1>"Dashboard"</h1>
        {
            suspense_future(
                async { view! { <p class="ready">"Loaded"</p> } },
                || view! { <p class="loading">"Loading..."</p> },
            )
        }
    </main>
};

async fn respond(page: &lumivy::View) -> Vec<u8> {
    let mut out = Vec::new();
    render_to_async_writer(page, &mut out).await.unwrap();
    out
}
```

## Chunk protocol

The initial shell contains fallback markers:

```html
<!--lumivy:b:1--><p class="loading">Loading...</p><!--/lumivy:b:1-->
```

Each resolved boundary is streamed as a template chunk:

```html
<template data-lumivy-chunk="1"><p class="ready">Loaded</p></template>
```

A client runtime can replace the marked fallback range with the chunk's
template content. Chunks are emitted in completion order, not registration
order. Boundaries nested inside an already-resolved chunk render synchronously
with their fallback. The initial shell and every chunk are flushed separately,
so a server can start sending the fallback before slower futures resolve.

`render_to_string`, `render_to_writer` and browser mounting keep rendering the
fallback, so the same view tree still works without async streaming.
