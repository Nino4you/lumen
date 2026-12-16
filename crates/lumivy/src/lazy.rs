//! Views from `#[lazy]` functions and chunk preloading.

use crate::View;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

/// Shows the view that `future` yields, usually from a `#[lazy]` function.
///
/// The future is polled once right away. When it is ready, which is always
/// the case outside split builds and once a chunk is loaded, the view is
/// returned as it is: no boundary, no fallback, same HTML as a direct call.
/// Otherwise `fallback` shows until the chunk has loaded, through
/// [`suspense_future`](crate::suspense_future).
///
/// ```rust
/// use lumivy::{lazy, lazy_view, render_to_string, view, View};
///
/// #[lazy]
/// fn report_page() -> View {
///     view! { <h1>"Report"</h1> }
/// }
///
/// let page = lazy_view(report_page(), || view! { <p>"Loading"</p> });
/// assert_eq!(render_to_string(&page), "<h1>Report</h1>");
/// ```
pub fn lazy_view<F>(future: F, fallback: impl Fn() -> View + 'static) -> View
where
    F: Future<Output = View> + 'static,
{
    let mut future = Box::pin(future);
    // SAFETY: the vtable functions do nothing and never read the data pointer.
    let waker = unsafe { Waker::from_raw(noop_raw()) };
    match future.as_mut().poll(&mut Context::from_waker(&waker)) {
        Poll::Ready(view) => view,
        Poll::Pending => crate::suspense_future(future as Pin<Box<F>>, fallback),
    }
}

fn noop_raw() -> RawWaker {
    RawWaker::new(std::ptr::null(), &NOOP)
}

static NOOP: RawWakerVTable = RawWakerVTable::new(|_| noop_raw(), |_| {}, |_| {}, |_| {});

/// Starts loading the chunk `name` (`chunks/<name>.wasm`) in the background,
/// for example when the pointer moves over a link to a lazy page. Does
/// nothing outside split builds and when the chunk is loading or loaded.
pub fn preload_chunk(name: &str) {
    #[cfg(all(feature = "split", target_arch = "wasm32"))]
    lumivy_web::__split::preload_chunk(name);
    #[cfg(not(all(feature = "split", target_arch = "wasm32")))]
    let _ = name;
}
