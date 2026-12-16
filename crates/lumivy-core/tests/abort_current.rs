use lumivy_core::task::{abort_current, run_until_stalled, spawn_local};
use std::cell::Cell;
use std::future::pending;
use std::rc::Rc;

struct OnDrop(Rc<Cell<bool>>);

impl Drop for OnDrop {
    fn drop(&mut self) {
        self.0.set(true);
    }
}

#[test]
fn abort_current_frees_a_pending_task_and_drops_its_future() {
    let dropped = Rc::new(Cell::new(false));
    let guard = OnDrop(dropped.clone());
    let handle = spawn_local(async move {
        let _guard = guard;
        abort_current();
        pending::<()>().await;
    });
    run_until_stalled();
    assert!(!handle.is_pending());
    assert!(dropped.get());
}

#[test]
fn nested_panic_does_not_cancel_the_outer_task() {
    let handle = spawn_local(async {
        let inner = spawn_local(async {
            abort_current();
            panic!("inner task panic");
        });
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run_until_stalled));
        assert!(caught.is_err());
        assert!(!inner.is_pending(), "panicked task slot must be reclaimed");
        pending::<()>().await;
    });
    run_until_stalled();
    assert!(
        handle.is_pending(),
        "outer task must not inherit inner abort"
    );
    handle.abort();
    run_until_stalled();
}

#[test]
fn panic_preserves_later_ready_tasks() {
    let completed = Rc::new(Cell::new(false));
    let guard = OnDrop(completed.clone());
    let first = spawn_local(async {
        panic!("first task panic");
    });
    let second = spawn_local(async move {
        let _guard = guard;
    });
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run_until_stalled));
    assert!(caught.is_err());
    assert!(!completed.get(), "later ready task must survive the panic");
    run_until_stalled();
    assert!(completed.get());
    assert!(!first.is_pending());
    assert!(!second.is_pending());
}
