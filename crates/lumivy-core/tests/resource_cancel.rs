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
