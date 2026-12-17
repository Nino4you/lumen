use lumivy_router::{link, nav_link, routes_view, Params, Routes};
use lumivy_view::{render_to_string, view, View};

#[test]
fn lazy_route_renders_page_and_params() {
    let routes = Routes::new()
        .route("/", |_| view! { <h1>"Start"</h1> })
        .lazy_route(
            "/report/:id",
            "report",
            |p: Params| async move {
                let id = p.get("id").cloned().unwrap_or_default();
                view! { <p>"Bericht "{id}</p> }
            },
            || view! { <p>"Lade Bericht..."</p> },
        );
    let router = routes.router_at("/report/7");
    assert_eq!(
        render_to_string(&routes_view(&router, &routes)),
        "<lumivy-route data-lumivy-preload=\"report\" style=\"display:contents\"><p>Bericht 7</p></lumivy-route>"
    );
}

#[test]
fn pending_lazy_route_renders_fallback() {
    let routes = Routes::new().lazy_route(
        "/slow",
        "slow",
        |_| std::future::pending::<View>(),
        || view! { <p>"wartet"</p> },
    );
    let router = routes.router_at("/slow");
    assert_eq!(
        render_to_string(&routes_view(&router, &routes)),
        "<lumivy-route data-lumivy-preload=\"slow\" style=\"display:contents\"><p>wartet</p></lumivy-route>"
    );
}

#[test]
fn earlier_eager_route_wins_over_lazy_duplicate() {
    let routes = Routes::new()
        .route("/report", |_| view! { <p>"sofort"</p> })
        .lazy_route(
            "/report",
            "report",
            |_| async {
                view! { <p>"spaeter"</p> }
            },
            || View::Empty,
        );
    let router = routes.router_at("/report");
    assert_eq!(router.lazy_chunk("/report"), None);
    assert_eq!(
        render_to_string(&routes_view(&router, &routes)),
        "<p>sofort</p>"
    );
    assert!(!render_to_string(&link(&router, "/report", "Bericht")).contains("data-lumivy-preload"));
}

#[test]
fn links_to_lazy_routes_carry_the_chunk_preload_attribute() {
    let routes = Routes::new()
        .route("/", |_| view! { <h1>"Start"</h1> })
        .route("/about", |_| view! { <h1>"About"</h1> })
        .lazy_route(
            "/report/:id",
            "report",
            |_| async {
                view! { <p>"Bericht"</p> }
            },
            || View::Empty,
        );
    let router = routes.router_at("/");
    assert_eq!(router.lazy_chunk("/report/7"), Some("report"));
    assert_eq!(router.lazy_chunk("/%72eport/7"), Some("report"));
    assert_eq!(router.lazy_chunk("/about"), None);
    assert_eq!(
        render_to_string(&link(&router, "/report/7", "Bericht")),
        r#"<a href="/report/7" data-lumivy-link="" data-lumivy-preload="report">Bericht</a>"#
    );
    assert_eq!(
        render_to_string(&nav_link(&router, "/about", "active", "About")),
        r#"<a href="/about" data-lumivy-link="" aria-current="">About</a>"#
    );
}
