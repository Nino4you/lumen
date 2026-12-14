//! Nested `batch()`: notifications flush once, at the outermost exit.

use lumen_core::{batch, signal, Effect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[test]
fn nested_batch_flushes_once_at_outermost_exit() {
    let a = signal(0);
    let b = signal(0);
    let runs = Rc::new(Cell::new(0usize));
    let observed = Rc::new(RefCell::new(Vec::<i32>::new()));
    let _e = Effect::new({
        let (a, b, runs, observed) = (a.clone(), b.clone(), runs.clone(), observed.clone());
        move || {
            observed.borrow_mut().push(a.get() + b.get());
            runs.set(runs.get() + 1);
        }
    });
    assert_eq!(runs.get(), 1); // initial run on creation
    assert_eq!(*observed.borrow(), vec![0]);

    // Snapshots taken inside the batches, asserted after they close.
    let runs_after_innermost = Cell::new(usize::MAX);
    let runs_after_inner = Cell::new(usize::MAX);
    let runs_before_outer_exit = Cell::new(usize::MAX);

    batch(|| {
        batch(|| {
            batch(|| {
                a.set(1);
                b.set(2);
            });
            runs_after_innermost.set(runs.get());
            a.set(10);
        });
        runs_after_inner.set(runs.get());
        b.set(20);
        runs_before_outer_exit.set(runs.get());
    });

    // No flush at inner exits; exactly one extra run at the outermost exit.
    assert_eq!(runs_after_innermost.get(), 1);
    assert_eq!(runs_after_inner.get(), 1);
    assert_eq!(runs_before_outer_exit.get(), 1);
    assert_eq!(runs.get(), 2);
    // The effect only ever observed the final values, never intermediates.
    assert_eq!(*observed.borrow(), vec![0, 30]);
}

#[test]
fn signals_set_inside_batch_are_visible_after() {
    let a = signal(0);
    let b = signal(String::from("old"));
    let runs = Rc::new(Cell::new(0usize));
    let _e = Effect::new({
        let (a, runs) = (a.clone(), runs.clone());
        move || {
            let _ = a.get();
            runs.set(runs.get() + 1);
        }
    });

    let a_after_inner = Cell::new(-1);
    let b_after_inner = RefCell::new(String::new());

    batch(|| {
        batch(|| {
            a.set(1);
            b.set(String::from("new"));
        });
        // Values are stored immediately; only notifications are deferred.
        a_after_inner.set(a.get_untracked());
        *b_after_inner.borrow_mut() = b.get_untracked();
        a.update(|n| *n += 41);
        a.clone().set(43);
    });

    assert_eq!(a_after_inner.get(), 1);
    assert_eq!(b_after_inner.borrow().as_str(), "new");
    // After the outermost exit: last write wins, visible via any clone.
    assert_eq!(a.get_untracked(), 43);
    assert_eq!(b.get_untracked(), "new");
    assert_eq!(runs.get(), 2);
}

#[test]
fn nested_batch_coalesces_repeated_sets_to_same_signal() {
    let s = signal(0);
    let runs = Rc::new(Cell::new(0usize));
    let observed = Rc::new(RefCell::new(Vec::<i32>::new()));
    let _e = Effect::new({
        let (s, runs, observed) = (s.clone(), runs.clone(), observed.clone());
        move || {
            observed.borrow_mut().push(s.get());
            runs.set(runs.get() + 1);
        }
    });

    batch(|| {
        s.set(1);
        batch(|| {
            s.set(2);
            s.set(3);
        });
        s.set(4);
    });

    assert_eq!(runs.get(), 2);
    assert_eq!(*observed.borrow(), vec![0, 4]);
    assert_eq!(s.get_untracked(), 4);
}

#[test]
fn empty_and_unrelated_nested_batches_do_not_run_effect() {
    let subscribed = signal(0);
    let unrelated = signal(0);
    let runs = Rc::new(Cell::new(0usize));
    let _e = Effect::new({
        let (subscribed, runs) = (subscribed.clone(), runs.clone());
        move || {
            let _ = subscribed.get();
            runs.set(runs.get() + 1);
        }
    });
    assert_eq!(runs.get(), 1);

    batch(|| {
        batch(|| {});
    });
    batch(|| {
        batch(|| unrelated.set(99));
    });
    assert_eq!(runs.get(), 1);
    assert_eq!(unrelated.get_untracked(), 99);

    batch(|| {
        batch(|| subscribed.set(1));
    });
    assert_eq!(runs.get(), 2);
}

#[test]
fn sequential_nested_batches_each_flush_once() {
    let s = signal(0);
    let runs = Rc::new(Cell::new(0usize));
    let _e = Effect::new({
        let (s, runs) = (s.clone(), runs.clone());
        move || {
            let _ = s.get();
            runs.set(runs.get() + 1);
        }
    });

    batch(|| {
        batch(|| s.set(1));
    });
    assert_eq!(runs.get(), 2);

    batch(|| {
        batch(|| {
            s.set(2);
            s.set(3);
        });
    });
    assert_eq!(runs.get(), 3);
    assert_eq!(s.get_untracked(), 3);
}

#[test]
fn unbatched_sets_run_per_set_unlike_nested_batch() {
    let s = signal(0);
    let runs = Rc::new(Cell::new(0usize));
    let _e = Effect::new({
        let (s, runs) = (s.clone(), runs.clone());
        move || {
            let _ = s.get();
            runs.set(runs.get() + 1);
        }
    });

    s.set(1);
    s.set(2);
    assert_eq!(runs.get(), 3); // initial + one per unbatched set

    batch(|| {
        batch(|| {
            s.set(3);
            s.set(4);
        });
    });
    assert_eq!(runs.get(), 4); // initial + 2 unbatched + 1 coalesced
}

#[test]
fn multiple_effects_each_flush_once_at_outermost_exit() {
    let a = signal(0);
    let b = signal(0);
    let runs_a = Rc::new(Cell::new(0usize));
    let runs_b = Rc::new(Cell::new(0usize));
    let runs_sum = Rc::new(Cell::new(0usize));
    let sum_seen = signal(0);

    let _ea = Effect::new({
        let (a, runs_a) = (a.clone(), runs_a.clone());
        move || {
            let _ = a.get();
            runs_a.set(runs_a.get() + 1);
        }
    });
    let _eb = Effect::new({
        let (b, runs_b) = (b.clone(), runs_b.clone());
        move || {
            let _ = b.get();
            runs_b.set(runs_b.get() + 1);
        }
    });
    let _esum = Effect::new({
        let (a, b, sum_seen, runs_sum) = (a.clone(), b.clone(), sum_seen.clone(), runs_sum.clone());
        move || {
            sum_seen.set(a.get() + b.get());
            runs_sum.set(runs_sum.get() + 1);
        }
    });
    assert_eq!((runs_a.get(), runs_b.get(), runs_sum.get()), (1, 1, 1));

    let runs_sum_after_inner = Cell::new(usize::MAX);
    batch(|| {
        batch(|| {
            a.set(1);
            b.set(2);
        });
        runs_sum_after_inner.set(runs_sum.get());
        a.set(10);
        b.set(20);
    });

    assert_eq!(runs_sum_after_inner.get(), 1);
    assert_eq!((runs_a.get(), runs_b.get(), runs_sum.get()), (2, 2, 2));
    assert_eq!(sum_seen.get_untracked(), 30);
}
