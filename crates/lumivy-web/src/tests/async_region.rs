use super::mock_dom::{MockDom, MockNode};
use crate::backend::DomBackend;
use crate::hydrate::hydrate_view;
use lumivy_core::task::run_until_stalled;
use lumivy_core::{signal, Scope};
use lumivy_view::{suspense_future, suspense_stream, view, View};
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

/// Resolves once `open` is set and its stored waker is woken; counts polls.
struct Gate {
    open: Rc<Cell<bool>>,
    polls: Rc<Cell<u32>>,
    waker: Rc<RefCell<Option<Waker>>>,
}

impl Gate {
    fn new(open: &Rc<Cell<bool>>, polls: &Rc<Cell<u32>>) -> (Self, Rc<RefCell<Option<Waker>>>) {
        let waker = Rc::new(RefCell::new(None));
        (
            Gate {
                open: open.clone(),
                polls: polls.clone(),
                waker: waker.clone(),
            },
            waker,
        )
    }
}

impl Future for Gate {
    type Output = ();
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        self.polls.set(self.polls.get() + 1);
        if self.open.get() {
            Poll::Ready(())
        } else {
            *self.waker.borrow_mut() = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

fn greeting(
    load: impl Future<Output = String> + 'static,
    clicks: lumivy_core::Signal<u32>,
) -> View {
    suspense_stream(
        "greet",
        load,
        || view! { <p>"Laden"</p> },
        move |text: String| {
            view! { <button on:click={move || clicks.update(|n| *n += 1)}>{text}</button> }
        },
    )
}

fn hydrate_root(dom: &MockDom, root: &MockNode, v: &View, scope: Scope) {
    let mut cursor = dom.first_child(root);
    scope.run(|| {
        let _ = hydrate_view(dom, v, root, &mut cursor, scope);
    });
    dom.flush_mounts();
}

#[test]
fn mount_shows_fallback_then_resolved_view() {
    let (dom, root) = MockDom::new();
    let open = Rc::new(Cell::new(false));
    let (gate, waker) = Gate::new(&open, &Rc::new(Cell::new(0)));
    let v = suspense_future(
        async move {
            gate.await;
            view! { <p>"fertig"</p> }
        },
        || view! { <p>"Laden"</p> },
    );
    let scope = Scope::new();
    let nodes = scope.run(|| dom.build_view(&v, scope));
    dom.append_to_root(&root, nodes);
    assert_eq!(dom.render_native(&root), "<p>Laden</p>");

    run_until_stalled();
    assert_eq!(dom.render_native(&root), "<p>Laden</p>");
    open.set(true);
    waker.borrow_mut().take().unwrap().wake();
    run_until_stalled();
    assert_eq!(dom.render_native(&root), "<p>fertig</p>");
    scope.dispose();
    assert_eq!(dom.render_native(&root), "");
}

#[test]
fn hydrates_arrived_chunk_from_value_without_loading() {
    let (dom, root) = MockDom::new();
    let start = dom.alloc_comment("lumivy:b:greet");
    let btn = dom.alloc_el("button".into());
    let txt = dom.alloc_text("Hallo".into());
    dom.append_to_root(&btn, vec![txt]);
    let end = dom.alloc_comment("/lumivy:b:greet");
    dom.append_to_root(&root, vec![start, btn.clone(), end]);
    dom.state
        .borrow_mut()
        .chunk_values
        .insert("greet".into(), "\"Hallo\"".into());

    let polls = Rc::new(Cell::new(0));
    let (gate, _w) = Gate::new(&Rc::new(Cell::new(false)), &polls);
    let clicks = signal(0u32);
    let v = greeting(
        async move {
            gate.await;
            "never".to_string()
        },
        clicks,
    );
    let before = dom.state.borrow().ops.elements;
    let scope = Scope::new();
    hydrate_root(&dom, &root, &v, scope);
    run_until_stalled();

    assert_eq!(dom.state.borrow().ops.elements, before, "DOM reused");
    assert_eq!(polls.get(), 0, "value came from the stream");
    dom.click(&btn);
    assert_eq!(clicks.get_untracked(), 1, "button hydrated");
    assert_eq!(
        dom.render_native(&root),
        "<!--lumivy:b:greet--><button>Hallo</button><!--/lumivy:b:greet-->"
    );
    scope.dispose();
}

#[test]
fn adopts_chunk_that_arrives_after_hydration() {
    let (dom, root) = MockDom::new();
    let start = dom.alloc_comment("lumivy:b:greet");
    let p = dom.alloc_el("p".into());
    let t = dom.alloc_text("Laden".into());
    dom.append_to_root(&p, vec![t]);
    let end = dom.alloc_comment("/lumivy:b:greet");
    dom.append_to_root(&root, vec![start, p, end]);

    let clicks = signal(0u32);
    let v = greeting(async { "never".to_string() }, clicks);
    let scope = Scope::new();
    hydrate_root(&dom, &root, &v, scope);
    assert_eq!(
        dom.render_native(&root),
        "<!--lumivy:b:greet--><p>Laden</p><!--/lumivy:b:greet-->"
    );

    let btn = dom.alloc_el("button".into());
    let txt = dom.alloc_text("Servus".into());
    dom.append_to_root(&btn, vec![txt]);
    dom.swap_chunk(&root, "greet", vec![btn.clone()], Some("\"Servus\""));

    assert_eq!(
        dom.render_native(&root),
        "<!--lumivy:b:greet--><button>Servus</button><!--/lumivy:b:greet-->"
    );
    dom.click(&btn);
    assert_eq!(clicks.get_untracked(), 1, "swapped content hydrated");
    scope.dispose();
}

#[test]
fn without_markers_the_client_loads_itself() {
    let (dom, root) = MockDom::new();
    let p = dom.alloc_el("p".into());
    let t = dom.alloc_text("Laden".into());
    dom.append_to_root(&p, vec![t]);
    dom.append_to_root(&root, vec![p]);

    let clicks = signal(0u32);
    let v = greeting(async { "Client".to_string() }, clicks);
    let scope = Scope::new();
    hydrate_root(&dom, &root, &v, scope);
    assert_eq!(dom.render_native(&root), "<p>Laden</p>");
    run_until_stalled();
    assert_eq!(dom.render_native(&root), "<button>Client</button>");
    scope.dispose();
}

#[test]
fn unkeyed_boundary_drops_streamed_html_and_markers() {
    let (dom, root) = MockDom::new();
    let v = suspense_future(
        async {
            view! { <p>"neu"</p> }
        },
        || view! { <p>"Laden"</p> },
    );
    let label = match &v {
        View::AsyncSuspense(s) => s.label(),
        _ => unreachable!(),
    };
    let start = dom.alloc_comment(&format!("lumivy:b:{label}"));
    let old = dom.alloc_el("p".into());
    let end = dom.alloc_comment(&format!("/lumivy:b:{label}"));
    dom.append_to_root(&root, vec![start, old, end]);

    let scope = Scope::new();
    hydrate_root(&dom, &root, &v, scope);
    assert_eq!(dom.render_native(&root), "<p>Laden</p>");
    run_until_stalled();
    assert_eq!(dom.render_native(&root), "<p>neu</p>");
    scope.dispose();
}

#[test]
fn pending_lazy_view_keeps_context_when_it_resolves() {
    use lumivy_core::{provide_context, use_context};
    use lumivy_view::lazy_view;

    #[derive(Clone)]
    struct Tag(&'static str);

    let (dom, root) = MockDom::new();
    let open = Rc::new(Cell::new(false));
    let (gate, waker) = Gate::new(&open, &Rc::new(Cell::new(0)));
    let scope = Scope::new();
    let v = scope.run(|| {
        provide_context(Tag("ctx"));
        lazy_view(
            async move {
                gate.await;
                let tag = use_context::<Tag>().expect("context stays active");
                view! { <p>{tag.0}</p> }
            },
            || view! { <p>"Laden"</p> },
        )
    });
    let nodes = scope.run(|| dom.build_view(&v, scope));
    dom.append_to_root(&root, nodes);
    assert_eq!(dom.render_native(&root), "<p>Laden</p>");
    run_until_stalled();
    open.set(true);
    waker
        .borrow_mut()
        .take()
        .expect("poll registered waker")
        .wake();
    run_until_stalled();
    assert_eq!(dom.render_native(&root), "<p>ctx</p>");
    scope.dispose();
}

#[test]
fn disposing_the_owner_cancels_loading() {
    let (dom, root) = MockDom::new();
    let polls = Rc::new(Cell::new(0));
    let (gate, waker) = Gate::new(&Rc::new(Cell::new(false)), &polls);
    let v = suspense_future(
        async move {
            gate.await;
            view! { <p>"x"</p> }
        },
        || view! { <p>"Laden"</p> },
    );
    let scope = Scope::new();
    let nodes = scope.run(|| dom.build_view(&v, scope));
    dom.append_to_root(&root, nodes);
    run_until_stalled();
    let seen = polls.get();
    assert!(seen >= 1);
    scope.dispose();
    waker.borrow_mut().take().unwrap().wake();
    run_until_stalled();
    assert_eq!(polls.get(), seen, "task aborted");
    assert_eq!(dom.render_native(&root), "");
}
