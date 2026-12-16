//! Lazy views and chunk preloading.

use lumivy_view::View;
use std::future::Future;

/// Render `future` directly when it is ready on its first poll, otherwise
/// show `fallback` until it resolves. Useful for lazy route pages.
pub fn lazy_view<F>(future: F, fallback: impl Fn() -> View + 'static) -> View
where
    F: Future<Output = View> + 'static,
{
    #[cfg(target_arch = "wasm32")]
    crate::__web_hooks::enable_async();
    lumivy_view::lazy_view(future, fallback)
}

/// Fetch and instantiate a split chunk ahead of the first call to a
/// `#[lazy]` function or lazy route. No-op without the `split` feature.
pub fn preload_chunk(chunk: &str) {
    #[cfg(all(feature = "split", target_arch = "wasm32"))]
    crate::__split::preload_chunk(chunk);
    #[cfg(not(all(feature = "split", target_arch = "wasm32")))]
    let _ = chunk;
}
