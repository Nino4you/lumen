//! Effect disposal: `dispose()` and dropping the `Effect` must stop runs.

use lumen_core::{signal, Effect};
use std::cell::Cell;
use std::rc::Rc;

fn counter() -> Rc<Cell<i32>> {
    Rc::new(Cell::new(0))
}

/// Effect that counts runs and records the last value it saw.
fn counting_effect(
    source: lumen_core::Signal<i32>,
    runs: Rc<Cell<i32>>,
    seen: Rc<Cell<i32>>,
) -> Effect {
    Effect::new(move || {
        seen.set(source.get());
        runs.set(runs.get() + 1);
    })
}

#[test]
fn dispose_stops_future_runs() {
    let source = signal(0);
    let runs = counter();
    let seen = counter();

    let effect = counting_effect(source.clone(), runs.clone(), seen.clone());
    assert_eq!(runs.get(), 1); // initial run
    assert_eq!(seen.get(), 0);

    source.set(1);
    assert_eq!(runs.get(), 2);
    assert_eq!(seen.get(), 1);

    effect.dispose();
    source.set(2);

    assert_eq!(runs.get(), 2);
    assert_eq!(seen.get(), 1);
}

#[test]
fn dropping_effect_stops_future_runs() {
    let source = signal(0);
    let runs = counter();
    let seen = counter();

    let effect = counting_effect(source.clone(), runs.clone(), seen.clone());
    source.set(1);
    assert_eq!(runs.get(), 2);
    assert_eq!(seen.get(), 1);

    drop(effect);
    source.set(2);

    assert_eq!(runs.get(), 2);
    assert_eq!(seen.get(), 1);
}

#[test]
fn double_dispose_is_safe() {
    let source = signal(0);
    let runs = counter();
    let seen = counter();

    let effect = counting_effect(source.clone(), runs.clone(), seen.clone());
    effect.dispose();
    effect.dispose(); // must not panic

    source.set(1);
    assert_eq!(runs.get(), 1); // only the initial run
    assert_eq!(seen.get(), 0);

    // Dropping after dispose must also be safe (no panic).
    drop(effect);
    source.set(2);
    assert_eq!(runs.get(), 1);
}

#[test]
fn disposed_effect_does_not_block_others() {
    let source = signal(0);
    let runs_a = counter();
    let seen_a = counter();
    let runs_b = counter();
    let seen_b = counter();

    let effect_a = counting_effect(source.clone(), runs_a.clone(), seen_a.clone());
    let _effect_b = counting_effect(source.clone(), runs_b.clone(), seen_b.clone());
    assert_eq!(runs_a.get(), 1);
    assert_eq!(runs_b.get(), 1);

    effect_a.dispose();
    source.set(1);

    // Disposed effect stays frozen; the other effect on the same
    // signal still runs normally.
    assert_eq!(runs_a.get(), 1);
    assert_eq!(seen_a.get(), 0);
    assert_eq!(runs_b.get(), 2);
    assert_eq!(seen_b.get(), 1);

    source.set(2);
    assert_eq!(runs_a.get(), 1);
    assert_eq!(runs_b.get(), 3);
    assert_eq!(seen_b.get(), 2);
}
