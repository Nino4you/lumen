use lumivy_core::{
    create_resource, provide_context, signal, use_context, Computed, Effect, ResourceSetter,
    ResourceState, Scope,
};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Theme {
    mode: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ApiUrl(String);

#[test]
fn context_inherits_shadows_and_cleans_up() {
    let root = Scope::new();
    let child = root.child();
    let grandchild = child.child();

    root.provide_context(Theme { mode: "light" });
    root.provide_context(ApiUrl("https://root.example".into()));

    assert_eq!(child.use_context::<Theme>(), Some(Theme { mode: "light" }));
    assert_eq!(
        grandchild.use_context::<ApiUrl>(),
        Some(ApiUrl("https://root.example".into()))
    );

    // Shadow in child without mutating root.
    child.provide_context(Theme { mode: "dark" });
    assert_eq!(
        grandchild.use_context::<Theme>(),
        Some(Theme { mode: "dark" })
    );
    assert_eq!(root.use_context::<Theme>(), Some(Theme { mode: "light" }));

    // Missing type returns None.
    assert_eq!(grandchild.use_context::<u64>(), None);

    // Disposed scope returns None.
    child.dispose();
    assert_eq!(grandchild.use_context::<Theme>(), None);
    assert_eq!(root.use_context::<Theme>(), Some(Theme { mode: "light" }));

    root.dispose();
    assert_eq!(root.use_context::<Theme>(), None);
}

#[test]
fn free_provide_and_use_context_work_in_scopes_and_effects() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let root = Scope::new();
    let child = root.child();
    let trigger = signal(0i32);

    root.run(|| {
        provide_context(Theme { mode: "tonal" });
    });

    let seen_eff = seen.clone();
    child.run(|| {
        let comp = Computed::new(move || {
            let t = use_context::<Theme>().map(|x| x.mode).unwrap_or("none");
            format!("{t}:{}", trigger.get())
        });
        let _e = Effect::new(move || {
            let from_ctx = use_context::<Theme>().map(|x| x.mode).unwrap_or("missing");
            seen_eff
                .borrow_mut()
                .push(format!("{from_ctx}|{}", comp.get()));
        });
    });

    assert_eq!(*seen.borrow(), vec!["tonal|tonal:0"]);
    trigger.set(1);
    assert_eq!(*seen.borrow(), vec!["tonal|tonal:0", "tonal|tonal:1"]);
    root.dispose();
}

#[test]
fn resource_lifecycle_stale_guard_refetch_and_dispose() {
    let scope = Scope::new();
    let user_id = signal(1u32);
    type SetterLog = Vec<(u32, ResourceSetter<String, String>)>;
    let setters: Rc<RefCell<SetterLog>> = Rc::new(RefCell::new(Vec::new()));

    let res = scope.run(|| {
        let setters_c = setters.clone();
        create_resource(
            move || user_id.get(),
            move |id, setter| {
                setters_c.borrow_mut().push((id, setter));
            },
        )
    });

    assert!(res.loading());
    assert_eq!(res.state(), ResourceState::Loading);
    assert_eq!(setters.borrow().len(), 1);

    // Complete request 1
    let first_setter = setters.borrow()[0].1;
    first_setter.resolve("Ada".to_string());
    assert!(!res.loading());
    assert_eq!(res.ready(), Some("Ada".to_string()));

    // Trigger request 2 before request 3; then try resolving request 2 after 3 starts!
    user_id.set(2);
    assert!(res.loading());
    let second_setter = setters.borrow()[1].1;
    assert!(!second_setter.is_stale());

    user_id.set(3);
    assert!(second_setter.is_stale());
    second_setter.resolve("STALE".to_string());
    assert!(res.loading(), "stale completion must be ignored");

    // Reject request 3
    setters.borrow()[2].1.reject("not found".to_string());
    assert_eq!(res.error(), Some("not found".to_string()));

    // Refetch re-runs with current source (3)
    res.refetch();
    assert!(res.loading());
    assert_eq!(setters.borrow().len(), 4);
    assert_eq!(setters.borrow()[3].0, 3);

    // Optimistic set invalidates in-flight setter
    res.set("Optimistic".to_string());
    assert!(setters.borrow()[3].1.is_stale());
    assert_eq!(res.ready(), Some("Optimistic".to_string()));

    // Scope disposal stops future fetches on source changes
    scope.dispose();
    user_id.set(99);
    assert_eq!(setters.borrow().len(), 4);
}
