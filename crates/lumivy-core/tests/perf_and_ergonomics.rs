//! Ergonomic Copy handles, `computed`/`effect`/`untrack` helpers,
//! subscriber pruning, and O(1) large-batch scaling.

use lumivy_core::{batch, computed, effect, signal, untrack};
use std::cell::Cell;
use std::rc::Rc;

#[test]
fn copy_signals_and_computeds_work_without_clone() {
    let a = signal(2);
    let b = signal(3);
    let sum = computed(move || a.get() + b.get());
    let seen = signal(0);

    let _e = effect(move || seen.set(sum.get() * 10));
    assert_eq!(seen.get_untracked(), 50);

    batch(move || {
        a.set(10);
        b.set(20);
    });
    assert_eq!(sum.get(), 30);
    assert_eq!(seen.get_untracked(), 300);
}

#[test]
fn untrack_reads_without_subscribing() {
    let tracked = signal(1);
    let untracked_sig = signal(10);
    let runs = Rc::new(Cell::new(0usize));
    let seen = Rc::new(Cell::new(0));

    let _e = effect({
        let runs = runs.clone();
        let seen = seen.clone();
        move || {
            runs.set(runs.get() + 1);
            let t = tracked.get();
            let u = untrack(move || untracked_sig.get());
            seen.set(t + u);
        }
    });
    assert_eq!(runs.get(), 1);
    assert_eq!(seen.get(), 11);

    untracked_sig.set(99);
    assert_eq!(runs.get(), 1);
    assert_eq!(seen.get(), 11);

    tracked.set(2);
    assert_eq!(runs.get(), 2);
    assert_eq!(seen.get(), 101);
}

#[test]
fn disposed_subscribers_are_pruned_and_live_effects_still_run() {
    let s = signal(0);
    for _ in 0..500 {
        let e = effect(move || {
            let _ = s.get();
        });
        drop(e);
    }
    let runs = Rc::new(Cell::new(0usize));
    let _live = effect({
        let runs = runs.clone();
        move || {
            let _ = s.get();
            runs.set(runs.get() + 1);
        }
    });
    assert_eq!(runs.get(), 1);

    s.set(1);
    assert_eq!(runs.get(), 2);
    s.set(2);
    assert_eq!(runs.get(), 3);
}

#[test]
fn large_batch_500_runs_each_effect_once() {
    let sigs: Vec<_> = (0..500).map(signal).collect();
    let total_runs = Rc::new(Cell::new(0usize));
    let _effects: Vec<_> = sigs
        .iter()
        .map(|&s| {
            let total_runs = total_runs.clone();
            effect(move || {
                let _ = s.get();
                total_runs.set(total_runs.get() + 1);
            })
        })
        .collect();
    assert_eq!(total_runs.get(), 500);

    batch(|| {
        for (i, &s) in sigs.iter().enumerate() {
            s.set(i + 1000);
        }
    });
    assert_eq!(total_runs.get(), 1000);
}

#[test]
fn fanout_100_notifies_all_subscribers() {
    let s = signal(0u32);
    let sum = Rc::new(Cell::new(0u32));
    let _effects: Vec<_> = (0..100)
        .map(|_| {
            let sum = sum.clone();
            effect(move || {
                sum.set(sum.get() + s.get());
            })
        })
        .collect();
    assert_eq!(sum.get(), 0);
    s.set(3);
    assert_eq!(sum.get(), 300);
}

#[test]
fn self_disposing_effect_finishes_current_run_and_stops() {
    use std::cell::RefCell;

    let s = signal(0);
    let runs = Rc::new(Cell::new(0usize));
    let handle: Rc<RefCell<Option<lumivy_core::Effect>>> = Rc::new(RefCell::new(None));
    let h2 = handle.clone();
    let r2 = runs.clone();
    let e = effect(move || {
        let v = s.get();
        r2.set(r2.get() + 1);
        if v == 1 {
            if let Some(eff) = h2.borrow_mut().take() {
                eff.dispose();
            }
        }
    });
    *handle.borrow_mut() = Some(e);
    assert_eq!(runs.get(), 1);

    s.set(1);
    assert_eq!(runs.get(), 2);

    s.set(2);
    assert_eq!(runs.get(), 2);
}

#[test]
fn effect_creating_inner_effect_runs_cleanly() {
    let trigger = signal(0);
    let inner_sig = signal(10);
    let seen = Rc::new(Cell::new(0));
    let inner_handle: Rc<std::cell::RefCell<Option<lumivy_core::Effect>>> =
        Rc::new(std::cell::RefCell::new(None));

    let _outer = effect({
        let seen = seen.clone();
        let inner_handle = inner_handle.clone();
        move || {
            let t = trigger.get();
            let s2 = seen.clone();
            *inner_handle.borrow_mut() = Some(effect(move || {
                s2.set(t + inner_sig.get());
            }));
        }
    });
    assert_eq!(seen.get(), 10);

    inner_sig.set(20);
    assert_eq!(seen.get(), 20);

    trigger.set(5);
    assert_eq!(seen.get(), 25);
}

#[test]
fn spilled_multi_signal_fanout_and_inner_effect_same_signal() {
    let s1 = signal(1u32);
    let s2 = signal(10u32);
    let sum = Rc::new(Cell::new(0u32));
    let _effects: Vec<_> = (0..200)
        .map(|_| {
            let sum = sum.clone();
            effect(move || {
                sum.set(sum.get() + s1.get() + s2.get());
            })
        })
        .collect();
    assert_eq!(sum.get(), 200 * 11);

    sum.set(0);
    s1.set(2);
    assert_eq!(sum.get(), 200 * 12);

    sum.set(0);
    batch(|| {
        s1.set(3);
        s2.set(20);
    });
    assert_eq!(sum.get(), 200 * 23);

    // Inner effect in an external Scope created during a notified effect reading the
    // same signal must still subscribe (both on single-sub and spilled paths).
    let outer_scope = lumivy_core::Scope::new();
    let src = signal(1u32);
    let inner_seen = Rc::new(Cell::new(0u32));
    let spawned = Rc::new(Cell::new(false));
    let _outer = effect({
        let inner_seen = inner_seen.clone();
        let spawned = spawned.clone();
        move || {
            let v = src.get();
            if v == 2 && !spawned.get() {
                spawned.set(true);
                let is2 = inner_seen.clone();
                let _ = lumivy_core::Effect::new_in(outer_scope, move || {
                    is2.set(src.get() * 10);
                });
            }
        }
    });
    assert_eq!(inner_seen.get(), 0);
    src.set(2);
    assert_eq!(inner_seen.get(), 20);
    src.set(5);
    assert_eq!(inner_seen.get(), 50);
    outer_scope.dispose();
}
