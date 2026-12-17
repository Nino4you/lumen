use lumivy::i18n::Locale;
use lumivy::{provide_ssr_data, render_to_string, Scope, SsrData, SSR_DATA_SCRIPT_ID};
use lumivy_fullstack_app::app::{build_app, lazy_chunk_for, mount_in_scope, Note};

#[test]
fn ssr_renders_routes_and_auth_guard_redirects_admin_to_login() {
    let scope = Scope::new();
    let (home, _, _) = mount_in_scope(scope, "/");
    let home_html = render_to_string(&home);
    assert!(home_html.contains("Lumivy Fullstack SSR + Hydration"));
    assert!(home_html.contains("Klicks: 0"));
    assert!(home_html.contains("API neu geladen"));
    assert!(home_html.contains("Client-Fetches: 1"));
    scope.dispose();

    // Direct SSR on protected /admin redirects to /login when logged_in == false.
    let scope_admin = Scope::new();
    let (admin_redirected, router, ctx) = mount_in_scope(scope_admin, "/admin");
    assert_eq!(router.path(), "/login");
    let redirect_html = render_to_string(&admin_redirected);
    assert!(redirect_html.contains("Anmeldung erforderlich"));

    // Log in and navigate to /admin -> allowed!
    ctx.logged_in.set(true);
    router.navigate("/admin");
    assert_eq!(router.path(), "/admin");
    assert!(render_to_string(&admin_redirected).contains("Geschützter Admin-Bereich"));
    scope_admin.dispose();
}

#[test]
fn ssr_data_skips_client_fetch_until_refetch() {
    let server = SsrData::new();
    server.insert("api_status", "Preloaded via SSR");
    let tag = server.to_script_tag();
    assert!(tag.contains(SSR_DATA_SCRIPT_ID));
    let json = &tag["<script id=\"__lumivy_ssr_data__\" type=\"application/json\">".len()
        ..tag.len() - "</script>".len()];

    let scope = Scope::new();
    let client_ssr = SsrData::from_json(json).expect("valid ssr payload");
    let (view, _, ctx) = scope.run(|| {
        provide_ssr_data(client_ssr);
        build_app("/", true)
    });
    let html = render_to_string(&view);
    assert!(html.contains("Preloaded via SSR"));
    assert!(html.contains("Client-Fetches: 0"));
    assert_eq!(ctx.fetch_count.get_untracked(), 0);

    ctx.api_status.refetch();
    assert_eq!(ctx.fetch_count.get_untracked(), 1);
    let updated = render_to_string(&view);
    assert!(updated.contains("Client-Fetches: 1"));
    assert!(updated.contains("API neu geladen (Fetch #1)"));
    scope.dispose();
}

#[test]
fn notes_i18n_dark_mode_and_resource_suspense_work_together() {
    let scope = Scope::new();
    let (view, _, ctx) = scope.run(|| build_app("/notes", false));

    // Unresolved resource shows Suspense loading state.
    assert!(render_to_string(&view).contains("Notizen (for_each + Context)"));

    // Toggle dark mode -> shell gets `dark` class in SSR.
    assert!(!render_to_string(&view).contains(r#"class="shell dark""#));
    ctx.dark.set(true);
    assert!(render_to_string(&view).contains(r#"class="shell dark""#));

    // Switch locale DE -> EN live.
    assert!(render_to_string(&view).contains(">DE</button>"));
    ctx.i18n.set_locale(Locale::En);
    let en_html = render_to_string(&view);
    assert!(en_html.contains("Notes (for_each + Context)"));
    assert!(en_html.contains(">EN</button>"));

    // Add note dynamically.
    ctx.notes.update(|n| {
        n.push(Note {
            id: 99,
            text: "Neuer Eintrag".into(),
        })
    });
    assert!(render_to_string(&view).contains("Neuer Eintrag"));

    scope.dispose();
}

#[test]
fn lazy_report_route_renders_on_ssr_and_preloads_from_links() {
    let scope = Scope::new();
    let (home, _, _) = mount_in_scope(scope, "/");
    let home_html = render_to_string(&home);
    assert!(home_html.contains(r#"data-lumivy-preload="report""#));
    scope.dispose();

    let scope = Scope::new();
    let (report, router, _) = mount_in_scope(scope, "/report");
    assert_eq!(router.path(), "/report");
    let html = render_to_string(&report);
    assert!(html.contains("Lazy-Bericht"));
    assert!(html.contains("Primzahlen bis 20000: 2262"));
    assert!(html.contains("Letzte 19997"));
    scope.dispose();
}

#[test]
fn lazy_chunk_lookup_uses_router_matching() {
    assert_eq!(lazy_chunk_for("/report"), Some("report".into()));
    assert_eq!(lazy_chunk_for("/report///"), Some("report".into()));
    assert_eq!(lazy_chunk_for("/%72eport"), Some("report".into()));
    assert_eq!(lazy_chunk_for("/"), None);
}

#[test]
fn islands_page_marks_only_the_interactive_parts() {
    let html = lumivy::render_app(lumivy_fullstack_app::islands::islands_page);
    assert_eq!(html.matches("<lumivy-island").count(), 7);
    assert!(html.contains(
        "<lumivy-island data-island=\"counter\" data-props=\"5\" \
         data-state=\"[&quot;5&quot;]\" style=\"display:contents\">"
    ));
    assert!(html.contains(
        "data-island=\"echo\" data-props=\"&quot;Echo&quot;\" data-hydrate=\"interaction\""
    ));
    assert!(html.contains(
        "data-island=\"slow-form\" data-props=\"&quot;Formular&quot;\" data-hydrate=\"interaction\""
    ));
    assert!(html.contains("<lumivy-island data-island=\"cleanup\" style=\"display:contents\">"));
    assert!(html.contains("data-island=\"virtual-list\" data-props=\"200\""));
    assert!(html.contains("class=\"virtual-row\" style=\"height:20px\">Zeile 0</div>"));
    assert!(html.contains("data-lumivy-virtual-spacer=\"before\" style=\"height:0px\""));
    assert!(html.contains("data-lumivy-virtual-spacer=\"after\" style=\"height:3860px\""));
    assert!(html
        .contains("data-props=\"100\" data-state=\"[&quot;100&quot;]\" data-hydrate=\"visible\""));
    assert!(html.contains("Zähler: 5"));
}
