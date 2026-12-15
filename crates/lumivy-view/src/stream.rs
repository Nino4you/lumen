//! Async SSR streaming over a minimal [`AsyncWrite`] sink.
//!
//! Suspense boundaries created with [`suspense_future`] render their fallback in
//! the initial shell and stream their resolved content later as a
//! `<template data-lumivy-chunk="ID">...</template>` chunk.

use crate::ssr::{render_streaming_shell, render_to_string};
use crate::view::View;
use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll};

static NEXT_BOUNDARY_ID: AtomicUsize = AtomicUsize::new(1);

type BoxedViewFuture = Pin<Box<dyn Future<Output = View>>>;

/// One streaming suspense boundary.
pub struct AsyncSuspenseView {
    id: usize,
    future: RefCell<Option<BoxedViewFuture>>,
    fallback: Rc<dyn Fn() -> View>,
}

impl AsyncSuspenseView {
    pub(crate) fn new<F>(future: F, fallback: Rc<dyn Fn() -> View>) -> Self
    where
        F: Future<Output = View> + 'static,
    {
        Self {
            id: NEXT_BOUNDARY_ID.fetch_add(1, Ordering::Relaxed),
            future: RefCell::new(Some(Box::pin(future))),
            fallback,
        }
    }

    pub fn id(&self) -> usize {
        self.id
    }

    pub fn fallback(&self) -> View {
        (self.fallback)()
    }

    pub(crate) fn take_future(&self) -> Option<(usize, BoxedViewFuture)> {
        self.future.borrow_mut().take().map(|f| (self.id, f))
    }
}

/// Create a streaming suspense boundary driven by any `Future<Output = View>`.
///
/// Synchronous rendering (`render_to_string`, `render_to_writer`, browser mount)
/// renders `fallback`. [`render_to_async_writer`] writes the fallback in the
/// initial shell, then awaits the future and streams the resolved view as a
/// template chunk.
pub fn suspense_future<F>(future: F, fallback: impl Fn() -> View + 'static) -> View
where
    F: Future<Output = View> + 'static,
{
    View::AsyncSuspense(AsyncSuspenseView::new(future, Rc::new(fallback)))
}

/// Minimal async byte sink used by [`render_to_async_writer`].
///
/// The trait mirrors the essential part of `tokio::io::AsyncWrite` so Lumivy
/// stays dependency-free. `Vec<u8>` implements it for buffered output and tests.
pub trait AsyncWrite {
    type Error;

    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize, Self::Error>>;

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Vec<u8> {
    type Error = std::convert::Infallible;

    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize, Self::Error>> {
        self.get_mut().extend_from_slice(buf);
        Poll::Ready(Ok(buf.len()))
    }
}

impl<W: AsyncWrite + Unpin + ?Sized> AsyncWrite for &mut W {
    type Error = W::Error;

    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize, Self::Error>> {
        Pin::new(&mut **self.get_mut()).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Pin::new(&mut **self.get_mut()).poll_flush(cx)
    }
}

async fn yield_now() {
    let mut yielded = false;
    std::future::poll_fn(|cx: &mut Context<'_>| {
        if yielded {
            Poll::Ready(())
        } else {
            yielded = true;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    })
    .await
}

async fn write_chunk<W: AsyncWrite + Unpin + ?Sized>(
    writer: &mut W,
    mut bytes: &[u8],
) -> Result<(), W::Error> {
    while !bytes.is_empty() {
        let n = std::future::poll_fn(|cx| Pin::new(&mut *writer).poll_write(cx, bytes)).await?;
        if n == 0 {
            yield_now().await;
            continue;
        }
        bytes = &bytes[n..];
    }
    std::future::poll_fn(|cx| Pin::new(&mut *writer).poll_flush(cx)).await
}

fn push_usize(out: &mut String, mut n: usize) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    out.push_str(unsafe { std::str::from_utf8_unchecked(&buf[i..]) });
}

/// Render a view to an async writer, streaming suspense fallbacks first and
/// resolved [`suspense_future`] chunks as their futures complete.
pub async fn render_to_async_writer<W: AsyncWrite + Unpin + ?Sized>(
    view: &View,
    writer: &mut W,
) -> Result<(), W::Error> {
    let (shell, mut pending) = render_streaming_shell(view);
    write_chunk(writer, shell.as_bytes()).await?;

    while !pending.is_empty() {
        let ready = std::future::poll_fn(|cx: &mut Context<'_>| {
            for (index, (_, future)) in pending.iter_mut().enumerate() {
                if let Poll::Ready(resolved) = future.as_mut().poll(cx) {
                    return Poll::Ready(Some((index, resolved)));
                }
            }
            Poll::Pending
        })
        .await;
        // The future list is non-empty, so a ready result is always produced
        // once a waker wakes this task.
        if let Some((index, resolved)) = ready {
            let (id, _) = pending.remove(index);
            let html = render_to_string(&resolved);
            let mut chunk = String::with_capacity(html.len() + 64);
            chunk.push_str("<template data-lumivy-chunk=\"");
            push_usize(&mut chunk, id);
            chunk.push_str("\">");
            chunk.push_str(&html);
            chunk.push_str("</template>");
            write_chunk(writer, chunk.as_bytes()).await?;
        }
    }
    Ok(())
}
