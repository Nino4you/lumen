//! Server capture and client restore of resumable island signals.

use lumivy_core::{
    __ResumeState, __with_resume_capture, __with_resume_state, resumable_signal, signal,
    with_ssr_scope, Scope, Transfer,
};
use std::sync::atomic::{AtomicBool, Ordering};

static NOISY_DROPPED: AtomicBool = AtomicBool::new(false);

struct Noisy;

impl Transfer for Noisy {
    fn write_json(&self, out: &mut String) {
        ().write_json(out);
    }
    fn read_json(r: &mut lumivy_core::transfer::JsonReader<'_>) -> Option<Self> {
        <() as Transfer>::read_json(r)?;
        Some(Noisy)
    }
}

impl Drop for Noisy {
    fn drop(&mut self) {
        NOISY_DROPPED.store(true, Ordering::SeqCst);
        // Must not panic while the capture frame is borrowed.
        with_ssr_scope(|| {
            let _ = resumable_signal(0i64);
        });
    }
}

#[test]
fn capture_serializes_resumable_signals_and_skips_plain_ones() {
    let (_, state) = __with_resume_capture(|| {
        let a = resumable_signal(0i64);
        let b = resumable_signal(String::from("hi"));
        let _plain = signal(99u8);
        a.set(7);
        (a, b)
    });
    assert_eq!(state.as_deref(), Some(r#"["7","\"hi\""]"#));
}

#[test]
fn capture_without_resumable_signals_emits_no_state() {
    let (value, state) = __with_resume_capture(|| {
        let plain = signal(3u32);
        plain.get()
    });
    assert_eq!(value, 3);
    assert_eq!(state, None);
}

#[test]
fn restore_uses_server_values_in_creation_order() {
    let (a, b, c) = __with_resume_state(r#"["7","\"hi\"","true"]"#, || {
        let a = resumable_signal(0i64);
        let b = resumable_signal(String::from("fresh"));
        let c = resumable_signal(false);
        (a.get(), b.get(), c.get())
    });
    assert_eq!((a, b.as_str(), c), (7, "hi", true));
}

#[test]
fn restore_falls_back_to_initial_on_missing_or_bad_values() {
    let (a, b, c) = __with_resume_state("not json", || {
        (
            resumable_signal(1i64).get(),
            resumable_signal(String::from("x")).get(),
            resumable_signal(false).get(),
        )
    });
    assert_eq!(a, 1);
    assert_eq!(b, "x");
    assert!(!c);

    let (a, b) = __with_resume_state(r#"["oops"]"#, || {
        (
            resumable_signal(1i64).get(),
            resumable_signal(String::from("fallback")).get(),
        )
    });
    assert_eq!(a, 1);
    assert_eq!(b, "fallback");
}

#[test]
fn empty_state_blocks_outer_restore_context() {
    let outer = __ResumeState::from_json(r#"["7","9"]"#).expect("outer state");
    let (a, inner, b) = outer.run(|| {
        let a = resumable_signal(0i64);
        let inner = __ResumeState::empty().run(|| resumable_signal(5i64).get());
        let b = resumable_signal(0i64);
        (a.get(), inner, b.get())
    });
    assert_eq!((a, inner, b), (7, 5, 9));
}

#[test]
fn capture_unwind_drops_detached_signal_destructors_safely() {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    NOISY_DROPPED.store(false, Ordering::SeqCst);
    let result = catch_unwind(AssertUnwindSafe(|| {
        let _ = __with_resume_capture(|| {
            let scope = Scope::new();
            scope.run(|| {
                let _ = resumable_signal(Noisy);
                scope.dispose_all();
                panic!("abort capture");
            });
        });
    }));
    assert!(result.is_err());
    assert!(NOISY_DROPPED.load(Ordering::SeqCst));
}

#[test]
fn malformed_nested_state_does_not_consume_outer_values() {
    let outer = __ResumeState::from_json(r#"["7","9"]"#).expect("outer state");
    let (a, inner, b) = outer.run(|| {
        let a = resumable_signal(0i64);
        let inner = __with_resume_state("not json", || resumable_signal(5i64).get());
        let b = resumable_signal(0i64);
        (a.get(), inner, b.get())
    });
    assert_eq!((a, inner, b), (7, 5, 9));
}

#[test]
fn nested_captures_flatten_into_the_outer_state() {
    let ((a, inner_state, c), outer_state) = __with_resume_capture(|| {
        let a = resumable_signal(1i64);
        let (b, inner_state) = __with_resume_capture(|| {
            let b = resumable_signal(2i64);
            b.set(20);
            b
        });
        let c = resumable_signal(3i64);
        b.set(22);
        c.set(30);
        (a.get(), inner_state, c.get())
    });
    assert_eq!(a, 1);
    assert_eq!(inner_state, None);
    assert_eq!(c, 30);
    assert_eq!(outer_state.as_deref(), Some(r#"["1","22","30"]"#));
}

#[test]
fn round_trip_restores_values_after_server_mutation() {
    let (_, state) = __with_resume_capture(|| {
        let n = resumable_signal(5i64);
        n.set(41);
        n
    });
    let state = state.expect("state");
    let restored = __with_resume_state(&state, || resumable_signal(0i64).get());
    assert_eq!(restored, 41);
}

#[test]
fn restore_cursor_persists_across_async_polls() {
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

    struct Yielding(bool);
    impl Future for Yielding {
        type Output = ();
        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
            if self.0 {
                Poll::Ready(())
            } else {
                self.0 = true;
                cx.waker().wake_by_ref();
                Poll::Pending
            }
        }
    }

    fn noop_waker() -> Waker {
        fn clone(_: *const ()) -> RawWaker {
            RawWaker::new(std::ptr::null(), &VTABLE)
        }
        fn noop(_: *const ()) {}
        static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
        unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
    }

    let state = __ResumeState::from_json(r#"["7","9"]"#).expect("state");
    let mut fut: Pin<Box<dyn Future<Output = (i64, i64)>>> = Box::pin(async {
        let a = resumable_signal(0i64);
        let before = a.get();
        Yielding(false).await;
        let b = resumable_signal(0i64);
        (before, b.get())
    });
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    assert!(state.run(|| fut.as_mut().poll(&mut cx)).is_pending());
    let Poll::Ready((before, after)) = state.run(|| fut.as_mut().poll(&mut cx)) else {
        panic!("future did not finish");
    };
    assert_eq!((before, after), (7, 9));
}

#[test]
fn capture_keeps_signal_alive_when_scope_disposes_early() {
    let (_, state) = __with_resume_capture(|| {
        let scope = Scope::new();
        scope.run(|| {
            let n = resumable_signal(4i64);
            n.set(9);
            scope.dispose_all();
        });
    });
    assert_eq!(state.as_deref(), Some(r#"["9"]"#));

    let (_, state) = __with_resume_capture(|| {
        with_ssr_scope(|| {
            let n = resumable_signal(5i64);
            n.set(11);
        });
    });
    assert_eq!(state.as_deref(), Some(r#"["11"]"#));
}

#[cfg(feature = "lens")]
#[test]
fn missing_state_records_signal_mismatch() {
    lumivy_core::lens::reset_hydration_report();
    let (a, b) = __with_resume_state(r#"["7"]"#, || {
        (resumable_signal(0i64).get(), resumable_signal(5i64).get())
    });
    assert_eq!((a, b), (7, 5));
    let report = lumivy_core::lens::hydration_report();
    assert_eq!(report.mismatched_signals(), 1);
    assert!(report.signal_mismatches[0].contains("resume.rs"));
}
