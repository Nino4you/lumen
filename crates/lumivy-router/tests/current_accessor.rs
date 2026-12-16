//! `Router::current()` accessor, the deprecated field alias, and
//! `MemoryHistory` back stack.

use lumivy_core::{signal, Effect};
use lumivy_router::{MemoryHistory, Router};

#[test]
fn accessor_tracks_navigation() {
    let r = Router::with_path(&["/", "/a"], "/");
    let cur = r.current();
    let runs = signal(0usize);
    let _e = Effect::new(move || {
        cur.with(|_| ());
        runs.set(runs.get_untracked() + 1);
    });
    assert_eq!(cur.get_untracked(), "/");
    r.navigate("/a");
    assert_eq!(cur.get_untracked(), "/a");
    assert!(cur.with_untracked(|p| p == "/a"));
    assert_eq!(runs.get_untracked(), 2);
}

#[test]
#[allow(deprecated)]
fn deprecated_field_shares_state() {
    let r = Router::with_path(&["/", "/a"], "/");
    r.navigate("/a");
    assert_eq!(r.current.get_untracked(), "/a");
    r.current.set("/".to_string());
    assert_eq!(r.current().get_untracked(), "/");
    assert_eq!(r.path(), "/");
}

#[test]
fn memory_history_back_restores_previous() {
    let h = MemoryHistory::new("/");
    assert!(!h.can_go_back());
    h.push("/a");
    h.push("/b");
    assert_eq!(h.current.get_untracked(), "/b");
    h.back();
    assert_eq!(h.current.get_untracked(), "/a");
    h.back();
    assert_eq!(h.current.get_untracked(), "/");
    assert!(!h.can_go_back());
}

#[test]
fn memory_history_back_at_start_is_noop() {
    let h = MemoryHistory::new("/start");
    let runs = signal(0usize);
    let cur = h.current;
    let _e = Effect::new(move || {
        let _ = cur.get();
        runs.set(runs.get_untracked() + 1);
    });
    h.back();
    assert_eq!(h.current.get_untracked(), "/start");
    assert_eq!(runs.get_untracked(), 1);
}
