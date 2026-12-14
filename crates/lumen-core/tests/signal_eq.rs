//! Guarded `Signal::set` (docs/signal-eq.md, option A): an equal write
//! is a no-op; `set_always` and `update` stay unconditional.

use lumen_core::{batch, signal, Effect};
use std::cell::Cell;
use std::rc::Rc;

fn counter() -> Rc<Cell<usize>> {
    Rc::new(Cell::new(0))
}

/// Effect that counts its runs and tracks `s`.
fn counting_effect(s: lumen_core::Signal<i32>, runs: Rc<Cell<usize>>) -> Effect {
    Effect::new(move || {
        runs.set(runs.get() + 1);
        let _ = s.get();
    })
}

#[test]
fn equal_set_skips_notify_changed_set_notifies() {
    let s = signal(1);
    let runs = counter();
    let _e = counting_effect(s.clone(), runs.clone());
    assert_eq!(runs.get(), 1);

    s.set(1); // equal: no assign, no notify
    assert_eq!(runs.get(), 1);

    s.set(2);
    assert_eq!(runs.get(), 2);

    s.set(2); // equal again
    assert_eq!(runs.get(), 2);
    assert_eq!(s.get_untracked(), 2);
}

#[test]
fn set_always_notifies_on_equal() {
    let s = signal(1);
    let runs = counter();
    let _e = counting_effect(s.clone(), runs.clone());
    assert_eq!(runs.get(), 1);

    s.set_always(1);
    assert_eq!(runs.get(), 2);
}

#[test]
fn update_notifies_even_when_closure_changes_nothing() {
    let s = signal(1);
    let runs = counter();
    let _e = counting_effect(s.clone(), runs.clone());
    assert_eq!(runs.get(), 1);

    s.update(|_| {});
    assert_eq!(runs.get(), 2);

    s.update(|n| *n += 1);
    assert_eq!(runs.get(), 3);
    assert_eq!(s.get_untracked(), 2);
}

#[test]
fn equal_set_inside_batch_does_not_queue() {
    let s = signal(1);
    let runs = counter();
    let _e = counting_effect(s.clone(), runs.clone());
    assert_eq!(runs.get(), 1);

    batch(|| s.set(1));
    assert_eq!(runs.get(), 1);

    batch(|| s.set(2));
    assert_eq!(runs.get(), 2);

    // Each step differs from the stored value, so the coalesced
    // effect still runs once at flush and reads the final value.
    batch(|| {
        s.set(5);
        s.set(2);
    });
    assert_eq!(runs.get(), 3);
    assert_eq!(s.get_untracked(), 2);
}

#[test]
fn nan_writes_always_notify() {
    // NaN != NaN, so the guard never skips a NaN write.
    let s = signal(f64::NAN);
    let runs = counter();
    let _e = Effect::new({
        let s = s.clone();
        let runs = runs.clone();
        move || {
            runs.set(runs.get() + 1);
            let _ = s.get();
        }
    });
    assert_eq!(runs.get(), 1);

    s.set(f64::NAN);
    assert_eq!(runs.get(), 2);
    s.set(f64::NAN);
    assert_eq!(runs.get(), 3);
    assert!(s.get_untracked().is_nan());
}

#[test]
fn mirror_effect_cascade_stops_on_equal_value() {
    let a = signal(1);
    let b = signal(1);
    let _mirror = Effect::new({
        let (a, b) = (a.clone(), b.clone());
        move || b.set(a.get())
    });
    let runs = counter();
    let _downstream = counting_effect(b.clone(), runs.clone());
    assert_eq!(runs.get(), 1);

    // Force the mirror effect to re-run with the same value: its
    // guarded `set` on `b` must not re-trigger downstream.
    a.set_always(1);
    assert_eq!(runs.get(), 1);

    a.set(2);
    assert_eq!(runs.get(), 2);
    assert_eq!(b.get_untracked(), 2);
}

#[test]
fn equal_string_set_keeps_existing_allocation() {
    let s = signal("hello".to_string());
    let before = s.with_untracked(|v| v.as_ptr());

    s.set("hello".to_string()); // equal: old buffer kept, no assign
    assert_eq!(before, s.with_untracked(|v| v.as_ptr()));

    s.set("world!".to_string()); // changed: new buffer stored
    assert_ne!(before, s.with_untracked(|v| v.as_ptr()));
    assert_eq!(s.get_untracked(), "world!");
}

#[test]
fn equal_vec_set_skips_notify() {
    let s = signal(vec!["a".to_string()]);
    let runs = counter();
    let _e = Effect::new({
        let s = s.clone();
        let runs = runs.clone();
        move || {
            runs.set(runs.get() + 1);
            let _ = s.get();
        }
    });
    assert_eq!(runs.get(), 1);

    s.set(vec!["a".to_string()]);
    assert_eq!(runs.get(), 1);
    s.set(vec!["b".to_string()]);
    assert_eq!(runs.get(), 2);
}

#[test]
fn non_partial_eq_type_uses_set_always_and_update() {
    // Deliberately no `PartialEq`: `set` is unavailable for this type,
    // `set_always`/`update` are the unconditional writes.
    #[derive(Clone)]
    struct NoEq {
        n: i32,
    }

    let s = signal(NoEq { n: 1 });
    let runs = counter();
    let seen = Rc::new(Cell::new(0));
    let _e = Effect::new({
        let s = s.clone();
        let runs = runs.clone();
        let seen = seen.clone();
        move || {
            runs.set(runs.get() + 1);
            seen.set(s.get().n);
        }
    });
    assert_eq!(runs.get(), 1);
    assert_eq!(seen.get(), 1);

    s.set_always(NoEq { n: 1 }); // same value, still notifies
    assert_eq!(runs.get(), 2);

    s.update(|v| v.n += 1);
    assert_eq!(runs.get(), 3);
    assert_eq!(seen.get(), 2);
}
