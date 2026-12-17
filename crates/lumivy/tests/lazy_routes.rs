use lumivy::router::{link, routes_view, Routes};
use lumivy::{lazy_view, preload_chunk, render_to_string, view, View};

#[test]
fn facade_exposes_lazy_view_preload_chunk_and_lazy_routes() {
    preload_chunk("report");
    let ready = lazy_view(
        async {
            view! { <p>"sofort"</p> }
        },
        || View::Empty,
    );
    assert_eq!(render_to_string(&ready), "<p>sofort</p>");

    let routes = Routes::new().lazy_route(
        "/report",
        "report",
        |_| async {
            view! { <h1>"Bericht"</h1> }
        },
        || view! { <p>"Lade..."</p> },
    );
    let router = routes.router_at("/report");
    assert_eq!(
        render_to_string(&routes_view(&router, &routes)),
        "<lumivy-route data-lumivy-preload=\"report\" style=\"display:contents\"><h1>Bericht</h1></lumivy-route>"
    );
    assert!(render_to_string(&link(&router, "/report", "Bericht"))
        .contains(r#"data-lumivy-preload="report""#));
}
