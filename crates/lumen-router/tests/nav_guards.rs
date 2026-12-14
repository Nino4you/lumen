//! Navigation guards: allow / block / redirect, redirect loops,
//! per-pattern guards, and commit counting via `Effect` (a rejected
//! attempt must not re-run effects observing `Router::current`).

use lumen_core::{signal, Effect, Signal};
use lumen_router::{GuardDecision, NavOutcome, Router};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Effect re-running on every committed `current` change; `runs`
/// starts at 1 (the initial run). Keep the `Effect` alive.
fn counting(router: &Router) -> (Signal<usize>, Effect) {
    let runs = signal(0usize);
    let current = router.current.clone();
    let counter = runs.clone();
    let effect = Effect::new(move || {
        let _ = current.get();
        counter.set(counter.get_untracked() + 1);
    });
    (runs, effect)
}

#[test]
fn no_guards_behaves_like_plain_navigate() {
    let r = Router::with_path(&["/", "/a"], "/");
    let (runs, _effect) = counting(&r);

    r.navigate("/a");
    assert_eq!(r.path(), "/a");
    assert_eq!(runs.get_untracked(), 2);

    // Unmatched path still commits (404 handling stays app-side).
    assert_eq!(
        r.try_navigate("/nope?x=1"),
        NavOutcome::Allowed("/nope?x=1".to_string())
    );
    assert_eq!(r.path(), "/nope?x=1");
    assert_eq!(runs.get_untracked(), 3);
}

#[test]
fn global_block_leaves_current_and_effects_untouched() {
    let r = Router::with_path(&["/", "/admin"], "/");
    let (runs, _effect) = counting(&r);
    r.add_guard(|req| {
        if req.to.starts_with("/admin") {
            GuardDecision::Block
        } else {
            GuardDecision::Allow
        }
    });

    assert_eq!(r.try_navigate("/admin"), NavOutcome::Blocked);
    assert_eq!(r.path(), "/");
    assert_eq!(runs.get_untracked(), 1);

    // `navigate` is guarded too, not a bypass.
    r.navigate("/admin");
    assert_eq!(r.path(), "/");
    assert_eq!(runs.get_untracked(), 1);
}

#[test]
fn global_allow_sees_request_snapshot() {
    let r = Router::with_path(&["/", "/users/:id"], "/");
    let seen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let slot = seen.clone();
    r.add_guard(move |req| {
        slot.borrow_mut().push(format!(
            "{}->{}|{:?}|id={}|tab={}",
            req.from,
            req.to,
            req.pattern,
            req.params.get("id").map(String::as_str).unwrap_or("-"),
            req.query.get("tab").map(String::as_str).unwrap_or("-"),
        ));
        GuardDecision::Allow
    });

    assert_eq!(
        r.try_navigate("/users/42?tab=posts"),
        NavOutcome::Allowed("/users/42?tab=posts".to_string())
    );
    assert_eq!(
        seen.borrow().as_slice(),
        ["/->/users/42?tab=posts|Some(\"/users/:id\")|id=42|tab=posts"]
    );
}

#[test]
fn redirect_commits_final_only_once() {
    let r = Router::with_path(&["/", "/old", "/new"], "/");
    let (runs, _effect) = counting(&r);
    let observed: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let slot = observed.clone();
    let current = r.current.clone();
    let _observer = Effect::new(move || slot.borrow_mut().push(current.get()));

    r.add_guard(|req| {
        if req.to == "/old" {
            GuardDecision::Redirect("/new?from=old".to_string())
        } else {
            GuardDecision::Allow
        }
    });

    assert_eq!(
        r.try_navigate("/old"),
        NavOutcome::Allowed("/new?from=old".to_string())
    );
    assert_eq!(r.path(), "/new?from=old");
    assert_eq!(runs.get_untracked(), 2);
    // The intermediate hop was never committed/observed.
    assert_eq!(observed.borrow().as_slice(), ["/", "/new?from=old"]);
}

#[test]
fn redirect_preserves_original_from_across_hops() {
    let r = Router::with_path(&["/", "/users/:id", "/login"], "/home");
    let froms: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let slot = froms.clone();
    r.add_guard(move |req| {
        slot.borrow_mut().push(req.from.to_string());
        GuardDecision::Allow
    });
    r.add_route_guard("/users/:id", |req| {
        GuardDecision::Redirect(format!("/login?next={}", req.to))
    });

    assert_eq!(
        r.try_navigate("/users/42"),
        NavOutcome::Allowed("/login?next=/users/42".to_string())
    );
    assert_eq!(froms.borrow().as_slice(), ["/home", "/home"]);
}

#[test]
fn route_guard_fires_only_for_its_resolved_pattern() {
    // Specificity order is independent of registration order:
    // /users/new resolves to the static pattern, not /users/:id.
    let r = Router::with_path(&["/users/:id", "/users/new", "/files/*", "/"], "/");
    let order: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));

    let slot = order.clone();
    r.add_guard(move |_| {
        slot.borrow_mut().push("global");
        GuardDecision::Allow
    });
    r.add_route_guard("/users/:id", |_| GuardDecision::Block);
    let slot = order.clone();
    r.add_route_guard("/users/new", move |_| {
        slot.borrow_mut().push("route:/users/new");
        GuardDecision::Allow
    });
    r.add_route_guard("/files/*", |_| GuardDecision::Block);

    // Static route: :id guard must not fire; global runs first.
    assert_eq!(
        r.try_navigate("/users/new"),
        NavOutcome::Allowed("/users/new".to_string())
    );
    assert_eq!(order.borrow().as_slice(), ["global", "route:/users/new"]);

    // Param route: its guard blocks.
    assert_eq!(r.try_navigate("/users/42"), NavOutcome::Blocked);
    assert_eq!(r.path(), "/users/new");

    // Wildcard route: its guard blocks deep paths too.
    assert_eq!(r.try_navigate("/files/a/b.txt"), NavOutcome::Blocked);
    assert_eq!(r.path(), "/users/new");
}

#[test]
fn first_decision_short_circuits_later_guards() {
    let r = Router::with_path(&["/", "/a", "/b"], "/");
    let later_calls = Rc::new(Cell::new(0usize));
    let slot = later_calls.clone();
    r.add_guard(|req| {
        if req.to == "/a" {
            GuardDecision::Redirect("/b".to_string())
        } else {
            GuardDecision::Allow
        }
    });
    r.add_guard(move |_| {
        slot.set(slot.get() + 1);
        GuardDecision::Allow
    });

    assert_eq!(r.try_navigate("/a"), NavOutcome::Allowed("/b".to_string()));
    // Second guard skipped on the /a hop, ran once on the /b hop.
    assert_eq!(later_calls.get(), 1);
}

#[test]
fn self_redirect_is_a_loop_without_commit() {
    let r = Router::with_path(&["/", "/a"], "/");
    let (runs, _effect) = counting(&r);
    r.add_guard(|req| {
        if req.to == "/a" {
            GuardDecision::Redirect("/a".to_string())
        } else {
            GuardDecision::Allow
        }
    });

    assert_eq!(r.try_navigate("/a"), NavOutcome::RedirectLoop);
    assert_eq!(r.path(), "/");
    assert_eq!(runs.get_untracked(), 1);
}

#[test]
fn redirect_cycle_is_a_loop_without_commit() {
    let r = Router::with_path(&["/", "/a", "/b"], "/");
    let (runs, _effect) = counting(&r);
    r.add_guard(|req| match req.to {
        "/a" => GuardDecision::Redirect("/b".to_string()),
        "/b" => GuardDecision::Redirect("/a".to_string()),
        _ => GuardDecision::Allow,
    });

    assert_eq!(r.try_navigate("/a"), NavOutcome::RedirectLoop);
    assert_eq!(r.path(), "/");
    assert_eq!(runs.get_untracked(), 1);
}

#[test]
fn hop_cap_stops_long_distinct_chains_and_eight_hops_commit() {
    let calls = Rc::new(Cell::new(0usize));
    let slot = calls.clone();
    let r = Router::with_path(&["/", "/r0"], "/");
    let (runs, _effect) = counting(&r);
    r.add_guard(move |req| {
        slot.set(slot.get() + 1);
        let n: usize = req.to.trim_start_matches("/r").parse().unwrap_or(0);
        GuardDecision::Redirect(format!("/r{}", n + 1))
    });

    assert_eq!(r.try_navigate("/r0"), NavOutcome::RedirectLoop);
    // Hops /r0../r8 ran guards (9 calls); the 9th redirect exceeds 8.
    assert_eq!(calls.get(), 9);
    assert_eq!(r.path(), "/");
    assert_eq!(runs.get_untracked(), 1);

    // Exactly 8 redirects followed by an allow commits the final hop.
    let r = Router::with_path(&["/", "/r0"], "/");
    r.add_guard(|req| {
        let n: usize = req.to.trim_start_matches("/r").parse().unwrap_or(0);
        if n < 8 {
            GuardDecision::Redirect(format!("/r{}", n + 1))
        } else {
            GuardDecision::Allow
        }
    });
    assert_eq!(
        r.try_navigate("/r0"),
        NavOutcome::Allowed("/r8".to_string())
    );
    assert_eq!(r.path(), "/r8");
}

#[test]
fn block_after_a_redirect_hop_commits_nothing() {
    let r = Router::with_path(&["/", "/a", "/b"], "/start");
    let (runs, _effect) = counting(&r);
    r.add_guard(|req| {
        if req.to == "/a" {
            GuardDecision::Redirect("/b".to_string())
        } else {
            GuardDecision::Allow
        }
    });
    r.add_route_guard("/b", |_| GuardDecision::Block);

    assert_eq!(r.try_navigate("/a"), NavOutcome::Blocked);
    assert_eq!(r.path(), "/start");
    assert_eq!(runs.get_untracked(), 1);
}

#[test]
fn retry_after_block_reevaluates_guard_state() {
    let dirty = signal(true);
    let r = Router::with_path(&["/", "/edit", "/done"], "/");
    let flag = dirty.clone();
    r.add_guard(move |req| {
        if req.from == "/edit" && flag.get_untracked() {
            GuardDecision::Block
        } else {
            GuardDecision::Allow
        }
    });

    assert_eq!(
        r.try_navigate("/edit"),
        NavOutcome::Allowed("/edit".to_string())
    );
    assert_eq!(r.try_navigate("/done"), NavOutcome::Blocked);
    assert_eq!(r.path(), "/edit");

    dirty.set(false);
    assert_eq!(
        r.try_navigate("/done"),
        NavOutcome::Allowed("/done".to_string())
    );
}

#[test]
fn global_guard_can_redirect_unmatched_paths() {
    let r = Router::with_path(&["/", "/known"], "/");
    r.add_guard(|req| {
        if req.pattern.is_none() && req.to != "/404" {
            GuardDecision::Redirect("/404".to_string())
        } else {
            GuardDecision::Allow
        }
    });

    assert_eq!(
        r.try_navigate("/nope"),
        NavOutcome::Allowed("/404".to_string())
    );
    assert_eq!(r.path(), "/404");
}

#[test]
fn query_only_change_reruns_guards_and_commits() {
    let r = Router::with_path(&["/", "/search"], "/");
    let (runs, _effect) = counting(&r);
    let calls = Rc::new(Cell::new(0usize));
    let slot = calls.clone();
    r.add_guard(move |_| {
        slot.set(slot.get() + 1);
        GuardDecision::Allow
    });

    assert_eq!(
        r.try_navigate("/search?q=a"),
        NavOutcome::Allowed("/search?q=a".to_string())
    );
    assert_eq!(
        r.try_navigate("/search?q=b"),
        NavOutcome::Allowed("/search?q=b".to_string())
    );
    assert_eq!(calls.get(), 2);
    assert_eq!(runs.get_untracked(), 3);
}

#[test]
fn nested_attempt_inside_a_guard_is_blocked() {
    let r = Rc::new(Router::with_path(&["/", "/outer", "/inner"], "/"));
    let nested: Rc<RefCell<Option<NavOutcome>>> = Rc::new(RefCell::new(None));
    let slot = nested.clone();
    let inner = r.clone();
    r.add_guard(move |req| {
        if req.to == "/outer" {
            *slot.borrow_mut() = Some(inner.try_navigate("/inner"));
        }
        GuardDecision::Allow
    });

    assert_eq!(
        r.try_navigate("/outer"),
        NavOutcome::Allowed("/outer".to_string())
    );
    assert_eq!(*nested.borrow(), Some(NavOutcome::Blocked));
    assert_eq!(r.path(), "/outer");
}
