use lumivy_core::Scope;
use lumivy_router::{link, nav_link, router_view, Router};
use lumivy_view::{render_to_string, view, View};

#[test]
fn link_and_nav_link_navigate_and_toggle_active_class() {
    let router = Router::with_path(&["/", "/about", "/users/:id"], "/");

    let home_link = link(&router, "/about", "About");
    let nav = nav_link(&router, "/users/42", "is-active", "Ada");

    assert_eq!(
        render_to_string(&home_link),
        r#"<a href="/about" data-lumivy-link="">About</a>"#
    );
    assert_eq!(
        render_to_string(&nav),
        r#"<a href="/users/42" data-lumivy-link="" aria-current="">Ada</a>"#
    );

    // Click home_link -> navigates to /about.
    let View::Element(a) = &home_link else {
        panic!("expected <a>");
    };
    a.on_click.as_ref().unwrap()();
    assert_eq!(router.path(), "/about");

    // Click nav_link -> navigates to /users/42 and adds active class.
    let View::Element(nav_el) = &nav else {
        panic!("expected <a>");
    };
    nav_el.on_click.as_ref().unwrap()();
    assert_eq!(router.path(), "/users/42");
    assert_eq!(
        render_to_string(&nav),
        r#"<a href="/users/42" data-lumivy-link="" aria-current="page" class="is-active">Ada</a>"#
    );
}

#[test]
fn router_view_switches_pages_and_404_and_attach_popstate_is_safe() {
    let scope = Scope::new();
    let router = Router::with_path(&["/", "/users/:id"], "/");
    router.attach_popstate(scope);

    let outlet = router_view(&router, |matched| match matched.as_ref() {
        Some((pat, _)) if pat == "/" => view! { <h1>"Home"</h1> },
        Some((pat, params)) if pat == "/users/:id" => {
            let id = params.get("id").cloned().unwrap_or_default();
            view! { <h1>"User: "{id}</h1> }
        }
        _ => view! { <h1>"404"</h1> },
    });

    assert_eq!(render_to_string(&outlet), "<h1>Home</h1>");
    router.navigate("/users/7");
    assert_eq!(render_to_string(&outlet), "<h1>User: 7</h1>");
    router.navigate("/missing");
    assert_eq!(render_to_string(&outlet), "<h1>404</h1>");

    scope.dispose();
}
