use lumivy_core::task::{run_until_stalled, set_scheduler, spawn_local};
use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

static SCHEDULED: AtomicUsize = AtomicUsize::new(0);

fn note_schedule() {
    SCHEDULED.fetch_add(1, Ordering::SeqCst);
}

struct OnDrop(Rc<Cell<bool>>);

impl Drop for OnDrop {
    fn drop(&mut self) {
        self.0.set(true);
    }
}

#[test]
fn panic_reschedules_restored_ready_tasks() {
    let completed = Rc::new(Cell::new(false));
    let guard = OnDrop(completed.clone());
    let first = spawn_local(async {
        panic!("first task panic");
    });
    let second = spawn_local(async move {
        let _guard = guard;
    });
    set_scheduler(note_schedule);
    SCHEDULED.store(0, Ordering::SeqCst);
    let caught = catch_unwind(AssertUnwindSafe(run_until_stalled));
    assert!(caught.is_err());
    assert!(!completed.get());
    assert!(
        SCHEDULED.load(Ordering::SeqCst) > 0,
        "restored tasks must notify the scheduler"
    );
    run_until_stalled();
    assert!(completed.get());
    assert!(!first.is_pending());
    assert!(!second.is_pending());
}
