//! `Computed::get_untracked` / `Computed::as_signal` (docs/api-naming.md F9),
//! plus the borrowed reads on `Computed`.

use lumen_core::{signal, Computed, Effect};
use std::cell::Cell;
use std::rc::Rc;

#[test]
fn get_untracked_reads_current_value() {
    let a = signal(2);
    let doubled = Computed::new({
        let a = a.clone();
        move || a.get() * 2
    });

    assert_eq!(doubled.get_untracked(), 4);
    a.set(5);
    assert_eq!(doubled.get_untracked(), 10);
}

#[test]
fn get_untracked_inside_effect_does_not_subscribe() {
    let a = signal(1);
    let doubled = Rc::new(Computed::new({
        let a = a.clone();
        move || a.get() * 2
    }));
    let runs = Rc::new(Cell::new(0usize));
    let seen = Rc::new(Cell::new(0));
    let _e = Effect::new({
        let doubled = doubled.clone();
        let runs = runs.clone();
        let seen = seen.clone();
        move || {
            runs.set(runs.get() + 1);
            seen.set(doubled.get_untracked());
        }
    });
    assert_eq!(runs.get(), 1);
    assert_eq!(seen.get(), 2);

    a.set(10); // would re-run a tracked reader; untracked must not
    assert_eq!(runs.get(), 1);
    assert_eq!(seen.get(), 2); // stale: never re-read
    assert_eq!(doubled.get_untracked(), 20);
}

#[test]
fn get_inside_effect_subscribes_only_to_real_changes() {
    let a = signal(0);
    let parity = Rc::new(Computed::new({
        let a = a.clone();
        move || a.get() % 2
    }));
    let runs = Rc::new(Cell::new(0usize));
    let _e = Effect::new({
        let parity = parity.clone();
        let runs = runs.clone();
        move || {
            runs.set(runs.get() + 1);
            let _ = parity.get();
        }
    });
    assert_eq!(runs.get(), 1);

    a.set(2); // parity unchanged: computed does not propagate
    assert_eq!(runs.get(), 1);

    a.set(3); // parity flips
    assert_eq!(runs.get(), 2);
}

#[test]
fn as_signal_shares_the_underlying_value() {
    let a = signal(1);
    let doubled = Computed::new({
        let a = a.clone();
        move || a.get() * 2
    });

    let sig = doubled.as_signal();
    assert_eq!(sig.get_untracked(), 2);

    a.set(7);
    assert_eq!(sig.get_untracked(), 14);
    assert_eq!(doubled.get_untracked(), 14);

    // Every clone shares the same underlying signal.
    let sig2 = doubled.as_signal();
    assert_eq!(sig2.get_untracked(), 14);
    a.set(8);
    assert_eq!(sig.get_untracked(), 16);
    assert_eq!(sig2.get_untracked(), 16);
}

#[test]
fn as_signal_binds_in_effect_only_on_real_changes() {
    let a = signal(0);
    let parity = Computed::new({
        let a = a.clone();
        move || a.get() % 2
    });
    let sig = parity.as_signal();
    let runs = Rc::new(Cell::new(0usize));
    let seen = Rc::new(Cell::new(-1));
    let _e = Effect::new({
        let sig = sig.clone();
        let runs = runs.clone();
        let seen = seen.clone();
        move || {
            runs.set(runs.get() + 1);
            seen.set(sig.get());
        }
    });
    assert_eq!(runs.get(), 1);
    assert_eq!(seen.get(), 0);

    a.set(2); // parity same: no downstream run
    assert_eq!(runs.get(), 1);

    a.set(3);
    assert_eq!(runs.get(), 2);
    assert_eq!(seen.get(), 1);
}

#[test]
fn computed_borrowed_reads_track_and_skip_clone() {
    let a = signal("x".to_string());
    let label = Computed::new({
        let a = a.clone();
        move || a.get().to_uppercase()
    });

    assert_eq!(label.with(|v| v.len()), 1);
    assert_eq!(label.with_untracked(|v| v.clone()), "X");

    let runs = Rc::new(Cell::new(0usize));
    let label = Rc::new(label);
    let _e = Effect::new({
        let label = label.clone();
        let runs = runs.clone();
        move || {
            runs.set(runs.get() + 1);
            let _ = label.with(|v| v.len());
        }
    });
    assert_eq!(runs.get(), 1);

    a.set("yy".to_string()); // tracked `with` re-runs the effect
    assert_eq!(runs.get(), 2);
    assert_eq!(label.with_untracked(|v| v.clone()), "YY");
}

#[test]
fn computed_with_untracked_inside_effect_does_not_subscribe() {
    let a = signal(1);
    let doubled = Rc::new(Computed::new({
        let a = a.clone();
        move || a.get() * 2
    }));
    let runs = Rc::new(Cell::new(0usize));
    let _e = Effect::new({
        let doubled = doubled.clone();
        let runs = runs.clone();
        move || {
            runs.set(runs.get() + 1);
            let _ = doubled.with_untracked(|v| *v);
        }
    });
    assert_eq!(runs.get(), 1);

    a.set(2);
    assert_eq!(runs.get(), 1);
}
