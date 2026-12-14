use lumivy::router::{link, router_view, Router};
use lumivy::{view, View};

pub fn app(path: &str) -> View {
    let router = Router::with_path(&["/", "/users/:id"], path);

    view! {
        <nav>{link(&router, "/", "Home")}{link(&router, "/users/7", "User 7")}</nav>
        <main>
            {router_view(&router, |matched| match matched {
                Some((route, params)) if route == "/users/:id" => {
                    let id = params.get("id").cloned().unwrap_or_default();
                    view! { <h1>"User " {id}</h1> }
                }
                Some(_) => view! { <h1>"Home"</h1> },
                None => view! { <h1>"Not found"</h1> },
            })}
        </main>
    }
}
