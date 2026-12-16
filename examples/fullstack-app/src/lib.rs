//! WASM browser entry: hydrates the SSR-rendered DOM inside `#app` and
//! attaches browser history (`popstate`) to the `Scope`. On `/islands` it
//! hydrates only the islands.

pub mod app;
pub mod guestbook;
pub mod islands;
pub mod report;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    let path = web_sys::window()
        .and_then(|w| w.location().pathname().ok())
        .unwrap_or_else(|| "/".into());
    // The islands page hydrates its islands only, not the whole app.
    if path == "/islands" {
        islands::registry().start();
        return;
    }
    let ssr = lumivy::read_ssr_data();
    let mut segments = path.split('/').filter(|s| !s.is_empty());
    if segments.next() == Some("report") && segments.next().is_none() {
        // Load the lazy route chunk before hydrating so SSR and client match.
        let _ = lumivy::spawn_local(async move {
            let _ = report::report_page().await;
            mount(path, ssr);
        });
        return;
    }
    mount(path, ssr);
}

#[cfg(target_arch = "wasm32")]
fn mount(path: String, ssr: lumivy::SsrData) {
    let path_for_build = path.clone();
    let build = || {
        lumivy::provide_ssr_data(ssr);
        let (page, router, _) = app::build_app(&path_for_build, true);
        router.attach_popstate(lumivy::current_scope().expect("app scope"));
        page
    };
    let has_html = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("app"))
        .and_then(|root| root.first_element_child())
        .is_some();
    let mounted = if has_html {
        lumivy::hydrate_app("app", build)
    } else {
        lumivy::mount_app("app", build)
    };
    mounted
        .unwrap_or_else(|message| panic!("{message}"))
        .forget();
}
