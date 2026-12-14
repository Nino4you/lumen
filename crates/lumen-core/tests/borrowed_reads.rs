//! Borrowed reads on `Signal`: `with` (tracked) and `with_untracked`
//! pass `&T` to the closure instead of cloning `T`.

use lumen_core::{signal, Effect};
use std::cell::Cell;
use std::rc::Rc;

/// Counts its own clones so tests can prove a read did not clone.
struct Counted {
    n: i32,
    clones: Rc<Cell<usize>>,
}

impl Counted {
    fn new(n: i32, clones: &Rc<Cell<usize>>) -> Self {
        Self {
            n,
            clones: clones.clone(),
        }
    }
}

impl Clone for Counted {
    fn clone(&self) -> Self {
        self.clones.set(self.clones.get() + 1);
        Self {
            n: self.n,
            clones: self.clones.clone(),
        }
    }
}

impl PartialEq for Counted {
    fn eq(&self, other: &Self) -> bool {
        self.n == other.n
    }
}

#[test]
fn with_and_with_untracked_do_not_clone() {
    let clones = Rc::new(Cell::new(0usize));
    let s = signal(Counted::new(7, &clones));

    assert_eq!(s.with(|v| v.n), 7);
    assert_eq!(s.with_untracked(|v| v.n), 7);
    assert_eq!(clones.get(), 0);

    // Sanity: the cloning reads do count exactly one clone each.
    let _owned = s.get();
    assert_eq!(clones.get(), 1);
    let _owned = s.get_untracked();
    assert_eq!(clones.get(), 2);
}

#[test]
fn with_subscribes_inside_effect() {
    let s = signal(1);
    let runs = Rc::new(Cell::new(0usize));
    let seen = Rc::new(Cell::new(0));
    let _e = Effect::new({
        let s = s.clone();
        let runs = runs.clone();
        let seen = seen.clone();
        move || {
            runs.set(runs.get() + 1);
            seen.set(s.with(|v| *v));
        }
    });
    assert_eq!(runs.get(), 1);
    assert_eq!(seen.get(), 1);

    s.set(2);
    assert_eq!(runs.get(), 2);
    assert_eq!(seen.get(), 2);
}

#[test]
fn with_untracked_does_not_subscribe_inside_effect() {
    let s = signal(1);
    let trigger = signal(0);
    let runs = Rc::new(Cell::new(0usize));
    let seen = Rc::new(Cell::new(0));
    let _e = Effect::new({
        let s = s.clone();
        let trigger = trigger.clone();
        let runs = runs.clone();
        let seen = seen.clone();
        move || {
            runs.set(runs.get() + 1);
            let _ = trigger.get(); // tracked dependency
            seen.set(s.with_untracked(|v| *v));
        }
    });
    assert_eq!(runs.get(), 1);
    assert_eq!(seen.get(), 1);

    s.set(99); // untracked: effect must not re-run, seen stays stale
    assert_eq!(runs.get(), 1);
    assert_eq!(seen.get(), 1);

    trigger.set(1); // re-run for the tracked dep: now sees fresh value
    assert_eq!(runs.get(), 2);
    assert_eq!(seen.get(), 99);
}

#[test]
fn with_returns_derived_values_without_taking_ownership() {
    let s = signal("hello".to_string());

    assert_eq!(s.with(|v| v.len()), 5);
    assert_eq!(s.with(|v| v.as_bytes()[0]), b'h');
    assert_eq!(s.with_untracked(|v| v.clone()), "hello");
    assert!(s.with_untracked(|v| v.starts_with("he")));

    // The signal still owns its value afterwards.
    assert_eq!(s.get_untracked(), "hello");
}

#[test]
fn with_outside_effect_does_not_notify_or_subscribe() {
    let s = signal(1);
    let runs = Rc::new(Cell::new(0usize));
    let _e = Effect::new({
        let s = s.clone();
        let runs = runs.clone();
        move || {
            runs.set(runs.get() + 1);
            let _ = s.get();
        }
    });
    assert_eq!(runs.get(), 1);

    assert_eq!(s.with(|v| *v + 1), 2);
    assert_eq!(s.with_untracked(|v| *v + 1), 2);
    assert_eq!(runs.get(), 1); // reads alone never notify
    assert_eq!(s.get_untracked(), 1);
}

#[test]
fn with_works_for_non_clone_type() {
    // Neither Clone nor PartialEq: only the borrowed reads apply.
    struct NoClone(i32);

    let s = signal(NoClone(3));
    assert_eq!(s.with(|v| v.0), 3);
    assert_eq!(s.with_untracked(|v| v.0 + 1), 4);
}
