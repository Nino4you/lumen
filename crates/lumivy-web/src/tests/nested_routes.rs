use super::mock_dom::MockDom;
use crate::backend::DomBackend;
use lumivy_core::{signal, Scope};
use lumivy_router::{routes_view, Outlet, Routes};
use lumivy_view::view;

#[test]
fn layout_stays_mounted_while_children_change() {
    let layout_renders = signal(0u32);
    let typed = signal(String::from("kept"));
    let routes = Routes::new()
        .route("/", |_| view! { <h1>"Start"</h1> })
        .layout(
            "/settings",
            move |outlet: Outlet| {
                layout_renders.update(|n| *n += 1);
                view! { <section><p>{typed}</p>{outlet}</section> }
            },
            Routes::new()
                .route("", |_| view! { <p>"Index"</p> })
                .route("users/:id", |p| view! { <p>"User " {p["id"].clone()}</p> }),
        )
        .fallback(|| view! { <h1>"404"</h1> });

    let router = routes.router_at("/settings");
    let (dom, root) = MockDom::new();
    let scope = Scope::new();
    let nodes = scope.run(|| dom.build_view(&routes_view(&router, &routes), scope));
    dom.append_to_root(&root, nodes);
    assert_eq!(
        dom.render_native(&root),
        "<section><p>kept</p><p>Index</p></section>"
    );

    router.navigate("/settings/users/3");
    router.navigate("/settings/users/4");
    assert_eq!(
        dom.render_native(&root),
        "<section><p>kept</p><p>User 4</p></section>"
    );
    assert_eq!(layout_renders.get_untracked(), 1, "layout not rebuilt");

    router.navigate("/");
    assert_eq!(dom.render_native(&root), "<h1>Start</h1>");
    router.navigate("/nowhere");
    assert_eq!(dom.render_native(&root), "<h1>404</h1>");
    router.navigate("/settings/users/9");
    assert_eq!(
        layout_renders.get_untracked(),
        2,
        "re-entered layout renders again"
    );
    scope.dispose();
}

#[test]
fn nested_layouts_render_inside_each_other() {
    let routes = Routes::new().layout(
        "/a",
        |o: Outlet| view! { <main>{o}</main> },
        Routes::new().layout(
            "b",
            |o: Outlet| view! { <article>{o}</article> },
            Routes::new().route(":x", |p| view! { <i>{p["x"].clone()}</i> }),
        ),
    );
    assert_eq!(routes.patterns(), vec!["/a/b/:x".to_string()]);
    let router = routes.router_at("/a/b/1");
    let (dom, root) = MockDom::new();
    let scope = Scope::new();
    let nodes = scope.run(|| dom.build_view(&routes_view(&router, &routes), scope));
    dom.append_to_root(&root, nodes);
    assert_eq!(
        dom.render_native(&root),
        "<main><article><i>1</i></article></main>"
    );
    router.navigate("/a/b/2");
    assert_eq!(
        dom.render_native(&root),
        "<main><article><i>2</i></article></main>"
    );
    scope.dispose();
}
