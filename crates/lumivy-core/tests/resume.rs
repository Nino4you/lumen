//! Server capture and client restore of resumable island signals.

use lumivy_core::{
    __with_resume_capture, __with_resume_state, resumable_signal, signal,
};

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
fn nested_captures_keep_frames_separate() {
    let ((outer, inner, state), outer_state) = __with_resume_capture(|| {
        let a = resumable_signal(1i64);
        let ((inner, _), inner_state) = __with_resume_capture(|| {
            let b = resumable_signal(2i64);
            b.set(20);
            (b.get(), b)
        });
        a.set(10);
        (a.get(), inner, inner_state)
    });
    assert_eq!(outer, 10);
    assert_eq!(inner, 20);
    assert_eq!(state.as_deref(), Some(r#"["20"]"#));
    assert_eq!(outer_state.as_deref(), Some(r#"["10"]"#));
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
