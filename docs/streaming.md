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
- `render_to_async_writer_with(&view, &mut writer, options).await` — the same
  with `StreamOptions`. `StreamOptions::with_client_swap()` adds the inline
  swap helper, so the browser needs no other code.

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
order. The initial shell and every chunk are flushed separately, so a server
can start sending the fallback before slower futures resolve.

### Nested boundaries

A resolved chunk is rendered as a streaming shell again. A `suspense_future`
inside it keeps its own markers and fallback in the parent chunk and streams
its own chunk later. A nested chunk always follows its parent chunk.

### Client swap

`StreamOptions::with_client_swap()` writes `STREAM_SWAP_JS` once, before the
first chunk, and a call after every chunk:

```html
<template data-lumivy-chunk="1"><p class="ready">Loaded</p></template><script>$lumivySwap(1)</script>
```

`$lumivySwap(id)` replaces the nodes between the boundary markers with the
template content, then removes the markers and the template. To use your own
client code instead, keep the default options and include `STREAM_SWAP_JS` or
an equivalent yourself.

```rust
use lumivy::{render_to_async_writer_with, StreamOptions, View};

async fn respond(page: &View) -> Vec<u8> {
    let mut out = Vec::new();
    render_to_async_writer_with(page, &mut out, StreamOptions::with_client_swap())
        .await
        .unwrap();
    out
}
```

Browser mounting and hydration render the fallback of every async boundary.
Do not hydrate a region whose content was swapped in by a stream: hydration
would expect the fallback there.

`render_to_string`, `render_to_writer` and browser mounting keep rendering the
fallback, so the same view tree still works without async streaming.
