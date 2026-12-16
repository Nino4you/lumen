use lumivy_view::{lazy_view, render_to_string, view, View};
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

struct PendingOnce(bool);

impl Future for PendingOnce {
    type Output = View;

    fn poll(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        if self.0 {
            Poll::Ready(view! { <p>"geladen"</p> })
        } else {
            self.0 = true;
            Poll::Pending
        }
    }
}

#[test]
fn ready_future_renders_without_a_suspense_boundary() {
    let v = lazy_view(
        async {
            view! { <p>"sofort"</p> }
        },
        || {
            view! { <p>"wartet"</p> }
        },
    );
    assert!(!matches!(v, View::AsyncSuspense(_)));
    assert_eq!(render_to_string(&v), "<p>sofort</p>");
}

#[test]
fn pending_future_uses_fallback_until_it_resolves() {
    let v = lazy_view(PendingOnce(false), || view! { <p>"wartet"</p> });
    assert!(matches!(v, View::AsyncSuspense(_)));
    assert_eq!(render_to_string(&v), "<p>wartet</p>");
    let View::AsyncSuspense(s) = v else {
        unreachable!();
    };
    let mut fut = s.__take_future().expect("future kept");
    fn raw() -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(|_| raw(), |_| {}, |_| {}, |_| {});
    // SAFETY: the vtable functions do nothing and never read the data pointer.
    let waker = unsafe { Waker::from_raw(raw()) };
    let mut cx = Context::from_waker(&waker);
    match fut.as_mut().poll(&mut cx) {
        Poll::Ready(thunk) => assert_eq!(render_to_string(&thunk()), "<p>geladen</p>"),
        Poll::Pending => panic!("future should be ready on the second poll"),
    }
}
