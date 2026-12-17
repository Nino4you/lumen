//! Cancellation callbacks for scoped resources.

use lumivy_core::{create_resource, Resource, ResourceSetter, Scope, Signal};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn resource_with_cancels(
    source: Signal<i64>,
    cancels: Rc<RefCell<Vec<i64>>>,
    next: Rc<Cell<i64>>,
) -> Resource<i64, ()> {
    create_resource(
        move || source.get(),
        move |value, setter: ResourceSetter<i64, ()>| {
            let id = next.get() + 1;
            next.set(id);
            let cancels = Rc::clone(&cancels);
            setter.on_cancel(move || cancels.borrow_mut().push(id));
            let _ = value;
        },
    )
}

#[test]
fn cancellation_runs_on_supersede_refetch_set_dispose_and_scope_dispose() {
    let source = lumivy_core::signal(1i64);
    let cancels = Rc::new(RefCell::new(Vec::new()));
    let next = Rc::new(Cell::new(0i64));
    let scope = Scope::new();
    let res = scope.run(|| resource_with_cancels(source, Rc::clone(&cancels), Rc::clone(&next)));
    assert_eq!(*cancels.borrow(), Vec::<i64>::new());

    source.set(2);
    assert_eq!(*cancels.borrow(), vec![1]);
    res.refetch();
    assert_eq!(*cancels.borrow(), vec![1, 2]);
    res.set(9);
    assert_eq!(*cancels.borrow(), vec![1, 2, 3]);
    res.dispose();
    assert_eq!(*cancels.borrow(), vec![1, 2, 3]);

    let res2 = scope.run(|| resource_with_cancels(source, Rc::clone(&cancels), Rc::clone(&next)));
    assert_eq!(next.get(), 4);
    scope.dispose();
    assert_eq!(*cancels.borrow(), vec![1, 2, 3, 4]);
    res2.dispose();
    assert_eq!(*cancels.borrow(), vec![1, 2, 3, 4]);
}

#[test]
fn stale_setter_runs_cancel_immediately() {
    let source = lumivy_core::signal(1i64);
    let slot: Rc<RefCell<Option<ResourceSetter<i64, ()>>>> = Rc::new(RefCell::new(None));
    let store = Rc::clone(&slot);
    let _res = create_resource(
        move || source.get(),
        move |_value, setter: ResourceSetter<i64, ()>| {
            let mut s = store.borrow_mut();
            if s.is_none() {
                *s = Some(setter);
            }
        },
    );
    source.set(2);
    let stale = slot.borrow().unwrap();
    let ran = Rc::new(Cell::new(false));
    let flag = Rc::clone(&ran);
    stale.on_cancel(move || flag.set(true));
    assert!(ran.get());
}

#[test]
fn resolve_disarms_cancel_callback() {
    let ran = Rc::new(Cell::new(false));
    let flag = Rc::clone(&ran);
    let scope = Scope::new();
    let res = scope.run(|| {
        create_resource(
            || (),
            move |_, setter: ResourceSetter<i64, ()>| {
                let flag = Rc::clone(&flag);
                setter.on_cancel(move || flag.set(true));
                setter.resolve(7);
            },
        )
    });
    assert_eq!(res.ready(), Some(7));
    scope.dispose();
    assert!(!ran.get());
}

#[test]
fn late_completions_after_disposal_are_ignored() {
    use lumivy_core::ResourceState;

    // Resource::set invalidates an older setter.
    let scope = Scope::new();
    let (res, setter) = scope.run(|| {
        let source = lumivy_core::signal(1i64);
        let store = Rc::new(RefCell::new(None));
        let slot = Rc::clone(&store);
        let res = create_resource(
            move || source.get(),
            move |_, setter: ResourceSetter<i64, ()>| {
                *slot.borrow_mut() = Some(setter);
            },
        );
        let setter = store.borrow().unwrap();
        (res, setter)
    });
    res.set(7);
    assert!(setter.is_stale());
    setter.resolve(10);
    assert_eq!(res.state(), ResourceState::Ready(7));
    setter.reject(());
    assert_eq!(res.state(), ResourceState::Ready(7));

    // Resource::dispose invalidates the setter and late cancellation runs now.
    let scope = Scope::new();
    let (res, setter) = scope.run(|| {
        let source = lumivy_core::signal(1i64);
        let store = Rc::new(RefCell::new(None));
        let slot = Rc::clone(&store);
        let res = create_resource(
            move || source.get(),
            move |_, setter: ResourceSetter<i64, ()>| {
                *slot.borrow_mut() = Some(setter);
            },
        );
        let setter = store.borrow().unwrap();
        (res, setter)
    });
    res.dispose();
    assert!(setter.is_stale());
    setter.resolve(10);
    setter.reject(());
    assert_eq!(res.state(), ResourceState::Loading);
    let ran = Rc::new(Cell::new(false));
    let ran_cb = Rc::clone(&ran);
    setter.on_cancel(move || ran_cb.set(true));
    assert!(ran.get());

    // Scope disposal invalidates the active setter too.
    let scope = Scope::new();
    let (res, setter) = scope.run(|| {
        let source = lumivy_core::signal(1i64);
        let store = Rc::new(RefCell::new(None));
        let slot = Rc::clone(&store);
        let res = create_resource(
            move || source.get(),
            move |_, setter: ResourceSetter<i64, ()>| {
                *slot.borrow_mut() = Some(setter);
            },
        );
        let setter = store.borrow().unwrap();
        (res, setter)
    });
    scope.dispose();
    assert!(setter.is_stale());
    setter.resolve(10);
    setter.reject(());
    assert_eq!(res.state(), ResourceState::Loading);
}

#[test]
fn cancellation_callbacks_do_not_track_unrelated_signals() {
    let scope = Scope::new();
    let (noise, fetches, res) = scope.run(|| {
        let source = lumivy_core::signal(1i64);
        let noise = lumivy_core::signal(0i64);
        let fetches = Rc::new(Cell::new(0u32));
        let count = Rc::clone(&fetches);
        let res = create_resource(
            move || source.get(),
            move |_, setter: ResourceSetter<i64, ()>| {
                count.set(count.get() + 1);
                setter.on_cancel(move || {
                    let _ = noise.get();
                });
            },
        );
        (noise, fetches, res)
    });
    assert_eq!(fetches.get(), 1);
    res.refetch();
    assert_eq!(fetches.get(), 2);
    noise.set(5);
    assert_eq!(fetches.get(), 2);
}
