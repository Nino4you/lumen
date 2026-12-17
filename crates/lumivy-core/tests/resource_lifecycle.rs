//! Resource lifetime and cancellation behaviour across owning scopes.

use lumivy_core::{create_resource, effect, signal, with_ssr_scope, ResourceSetter, ResourceState};
use std::cell::Cell;
use std::rc::Rc;

#[test]
fn escaped_setter_after_scope_dispose_all_is_stale_without_touching_freed_signals() {
    let escaped: Rc<std::cell::RefCell<Option<ResourceSetter<i64, ()>>>> =
        Rc::new(std::cell::RefCell::new(None));
    let slot = Rc::clone(&escaped);
    with_ssr_scope(|| {
        let _res = create_resource(
            || (),
            move |_, setter: ResourceSetter<i64, ()>| {
                *slot.borrow_mut() = Some(setter);
            },
        );
    });
    let setter = escaped.borrow().unwrap();
    assert!(setter.is_stale());
    setter.resolve(10);
    setter.reject(());
    let ran = Rc::new(Cell::new(false));
    let ran_cb = Rc::clone(&ran);
    setter.on_cancel(move || ran_cb.set(true));
    assert!(ran.get());
}

#[test]
fn cancel_callback_writing_source_does_not_start_fetch_after_dispose() {
    let source = signal(1i64);
    let fetches = Rc::new(Cell::new(0usize));
    let count = Rc::clone(&fetches);
    let res = create_resource(
        move || source.get(),
        move |_value, setter: ResourceSetter<i64, ()>| {
            let n = count.get() + 1;
            count.set(n);
            if n == 1 {
                let source = source;
                setter.on_cancel(move || source.set(2));
            }
        },
    );
    assert_eq!(fetches.get(), 1);
    res.dispose();
    assert_eq!(fetches.get(), 1);
    assert_eq!(res.state(), ResourceState::Loading);
}

#[test]
fn nested_resource_is_disposed_with_its_effect_run_scope() {
    let dep = signal(0i64);
    let source = signal(0i64);
    let setters: Rc<std::cell::RefCell<Vec<ResourceSetter<i64, ()>>>> =
        Rc::new(std::cell::RefCell::new(Vec::new()));
    let cancels = Rc::new(Cell::new(0usize));
    let setters_effect = Rc::clone(&setters);
    let cancels_effect = Rc::clone(&cancels);
    let handle = effect(move || {
        let _ = dep.get();
        let setters_cb = Rc::clone(&setters_effect);
        let cancels_cb = Rc::clone(&cancels_effect);
        let _resource = create_resource(
            move || source.get(),
            move |_, setter: ResourceSetter<i64, ()>| {
                let count = Rc::clone(&cancels_cb);
                setter.on_cancel(move || count.set(count.get() + 1));
                setters_cb.borrow_mut().push(setter);
            },
        );
    });
    assert_eq!(setters.borrow().len(), 1);
    let first = setters.borrow()[0];
    assert!(!first.is_stale());

    dep.set(1);
    assert_eq!(setters.borrow().len(), 2);
    assert!(first.is_stale());
    assert_eq!(cancels.get(), 1);
    let second = setters.borrow()[1];
    assert!(!second.is_stale());

    drop(handle);
    assert!(second.is_stale());
    assert_eq!(cancels.get(), 2);
}

#[test]
fn resource_created_in_ssr_fetcher_is_invalidated_on_scope_dispose() {
    let inner: Rc<std::cell::RefCell<Option<ResourceSetter<i64, ()>>>> =
        Rc::new(std::cell::RefCell::new(None));
    let slot = Rc::clone(&inner);
    with_ssr_scope(|| {
        let _outer = create_resource(
            || (),
            move |_, setter: ResourceSetter<i64, ()>| {
                setter.resolve(1);
                let slot = Rc::clone(&slot);
                let _inner = create_resource(
                    move || (),
                    move |_, inner_setter: ResourceSetter<i64, ()>| {
                        *slot.borrow_mut() = Some(inner_setter);
                    },
                );
            },
        );
    });
    let setter = inner.borrow().unwrap();
    assert!(setter.is_stale());
    setter.resolve(10);
    setter.reject(());
    let ran = Rc::new(Cell::new(false));
    let ran_cb = Rc::clone(&ran);
    setter.on_cancel(move || ran_cb.set(true));
    assert!(ran.get());
}

#[test]
fn cancel_callback_disposing_owner_stops_superseded_fetch() {
    use lumivy_core::Scope;

    let scope = Scope::new();
    let source = signal(1i64);
    let res = scope.run(|| {
        create_resource(
            move || source.get(),
            move |_, setter: ResourceSetter<i64, ()>| {
                setter.on_cancel(move || scope.dispose_all());
            },
        )
    });
    source.set(2);
    res.set(5);
    res.refetch();
    res.dispose();
}

#[test]
fn nested_resource_computation_is_dropped_with_ssr_scope() {
    struct Mark(Rc<Cell<bool>>);
    impl Drop for Mark {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }
    let dropped = Rc::new(Cell::new(false));
    let inner_dropped = Rc::clone(&dropped);
    with_ssr_scope(|| {
        let _outer = create_resource(
            || (),
            move |_, setter: ResourceSetter<i64, ()>| {
                setter.resolve(1);
                let mark = Mark(Rc::clone(&inner_dropped));
                let _inner = create_resource(
                    move || {
                        let _keep = &mark;
                    },
                    move |_, _setter: ResourceSetter<i64, ()>| {},
                );
            },
        );
    });
    assert!(
        dropped.get(),
        "nested resource computation outlived its SSR scope"
    );
}

#[test]
fn nested_resource_is_disposed_when_outer_resource_refetches() {
    use lumivy_core::Scope;

    let scope = Scope::new();
    let source = signal(0i64);
    let cancels = Rc::new(Cell::new(0usize));
    let counts = Rc::clone(&cancels);
    let res = scope.run(|| {
        create_resource(
            move || source.get(),
            move |value, _setter: ResourceSetter<i64, ()>| {
                let counter = Rc::clone(&counts);
                let _inner = create_resource(
                    move || value,
                    move |_, setter: ResourceSetter<i64, ()>| {
                        let counter = Rc::clone(&counter);
                        setter.on_cancel(move || counter.set(counter.get() + 1));
                    },
                );
            },
        )
    });
    assert_eq!(cancels.get(), 0);
    res.refetch();
    assert_eq!(cancels.get(), 1);
    scope.dispose_all();
    assert_eq!(cancels.get(), 2);
}

#[test]
fn cancel_disposing_owner_does_not_rerun_disposed_fetcher() {
    use lumivy_core::{batch, Scope};

    for batched in [false, true] {
        let scope = Scope::new();
        let source = signal(0i64);
        let calls = Rc::new(Cell::new(0usize));
        let count = Rc::clone(&calls);
        let _res = scope.run(|| {
            create_resource(
                move || {
                    count.set(count.get() + 1);
                    source.get()
                },
                move |_, _setter: ResourceSetter<i64, ()>| {
                    let _inner = create_resource(
                        || (),
                        move |_, inner: ResourceSetter<i64, ()>| {
                            inner.on_cancel(move || scope.dispose());
                        },
                    );
                },
            )
        });
        assert_eq!(calls.get(), 1);
        if batched {
            batch(|| source.set(2));
        } else {
            source.set(2);
        }
        assert!(scope.is_disposed());
        assert_eq!(calls.get(), 1, "batched={batched}");
    }
}

#[test]
fn cancel_disposing_owner_with_spilled_subscribers_does_not_rerun_fetcher() {
    use lumivy_core::{batch, Scope};

    for batched in [false, true] {
        let scope = Scope::new();
        let source = signal(0i64);
        let _e1 = scope.run(|| {
            effect(move || {
                let _ = source.get();
            })
        });
        let _e2 = scope.run(|| {
            effect(move || {
                let _ = source.get();
            })
        });
        let calls = Rc::new(Cell::new(0usize));
        let count = Rc::clone(&calls);
        let _res = scope.run(|| {
            create_resource(
                move || {
                    count.set(count.get() + 1);
                    source.get()
                },
                move |_, _setter: ResourceSetter<i64, ()>| {
                    let _inner = create_resource(
                        || (),
                        move |_, inner: ResourceSetter<i64, ()>| {
                            inner.on_cancel(move || scope.dispose());
                        },
                    );
                },
            )
        });
        assert_eq!(calls.get(), 1);
        if batched {
            batch(|| source.set(2));
        } else {
            source.set(2);
        }
        assert!(scope.is_disposed());
        assert_eq!(calls.get(), 1, "batched={batched}");
    }
}

#[test]
fn refetch_disposing_scope_all_keeps_replacement_subscriptions() {
    use lumivy_core::{effect, Scope, Signal};
    use std::cell::RefCell;

    let scope = Scope::new();
    let replacements: Rc<RefCell<Vec<Signal<i64>>>> = Rc::new(RefCell::new(Vec::new()));
    let slot = Rc::clone(&replacements);
    let res = scope.run(|| {
        create_resource(
            || (),
            move |_, setter: ResourceSetter<i64, ()>| {
                let slot = Rc::clone(&slot);
                setter.on_cancel(move || {
                    scope.dispose_all();
                    let mut signals = slot.borrow_mut();
                    for _ in 0..8 {
                        signals.push(signal(0i64));
                    }
                });
            },
        )
    });
    res.refetch();
    assert!(scope.is_disposed());
    let signals = replacements.borrow().clone();
    let runs = Rc::new(Cell::new(0usize));
    let mut effects = Vec::new();
    for &sig in &signals {
        let count = Rc::clone(&runs);
        effects.push(effect(move || {
            let _ = sig.get();
            count.set(count.get() + 1);
        }));
    }
    assert_eq!(runs.get(), signals.len());
    for (i, &sig) in signals.iter().enumerate() {
        sig.set(i as i64 + 1);
        assert_eq!(runs.get(), signals.len() + i + 1, "signal {i}");
    }
    drop(effects);
}

#[test]
fn cancel_disposing_owner_with_dispose_all_does_not_touch_freed_fetcher_signals() {
    use lumivy_core::{batch, Scope};

    for batched in [false, true] {
        let scope = Scope::new();
        let source = signal(0i64);
        let calls = Rc::new(Cell::new(0usize));
        let count = Rc::clone(&calls);
        let res = scope.run(|| {
            create_resource(
                move || {
                    count.set(count.get() + 1);
                    source.get()
                },
                move |_, _setter: ResourceSetter<i64, ()>| {
                    let _inner = create_resource(
                        || (),
                        move |_, inner: ResourceSetter<i64, ()>| {
                            inner.on_cancel(move || scope.dispose_all());
                        },
                    );
                },
            )
        });
        assert_eq!(calls.get(), 1);
        if batched {
            batch(|| source.set(2));
        } else {
            source.set(2);
        }
        assert!(scope.is_disposed());
        assert_eq!(calls.get(), 1, "batched={batched}");
        res.set(3);
        res.refetch();
        res.dispose();
    }
}
