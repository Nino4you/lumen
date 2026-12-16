//! `#[lazy]` without splitting: the body runs on the first poll.

use lumivy::task::block_on;
use lumivy::{lazy, render_to_string, view, View};

#[lazy]
fn add(a: u32, mut b: u32) -> u32 {
    b += a;
    b
}

#[lazy(charts)]
pub fn chart(points: Vec<(u32, u32)>, title: &'static str) -> View {
    let n = points.len();
    view! { <figure><figcaption>{title}</figcaption><p>{n}" points"</p></figure> }
}

#[lazy(charts)]
fn nothing() {}

/// Doc comments and visibility stay on the async function.
#[lazy]
pub(crate) fn generic_arg(map: std::collections::HashMap<String, Vec<u8>>) -> usize {
    map.len()
}

#[test]
fn lazy_functions_become_async() {
    assert_eq!(block_on(add(2, 3)), 5);
    let v = block_on(chart(vec![(1, 2), (3, 4)], "Sales"));
    assert_eq!(
        render_to_string(&v),
        "<figure><figcaption>Sales</figcaption><p>2 points</p></figure>"
    );
    block_on(nothing());
    assert_eq!(block_on(generic_arg(Default::default())), 0);
}

#[test]
fn lazy_future_is_ready_on_first_poll() {
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
    fn raw() -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(|_| raw(), |_| {}, |_| {}, |_| {});
    // SAFETY: the vtable functions do nothing and never read the data pointer.
    let waker = unsafe { Waker::from_raw(raw()) };
    let mut fut = pin!(add(1, 1));
    let mut cx = Context::from_waker(&waker);
    assert_eq!(fut.as_mut().poll(&mut cx), Poll::Ready(2));
}
