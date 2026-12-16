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
