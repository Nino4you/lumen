use lumen::i18n::Locale;
use lumen::{render_to_string, Scope};
use lumen_fullstack_app::app::{build_app, mount_in_scope, Note};

#[test]
fn ssr_renders_routes_and_auth_guard_redirects_admin_to_login() {
    let scope = Scope::new();
    let (home, _, _) = mount_in_scope(scope, "/");
    let home_html = render_to_string(&home);
    assert!(home_html.contains("Lumen Fullstack SSR + Hydration"));
    assert!(home_html.contains("Klicks: 0"));
    assert!(home_html.contains("API bereit"));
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
    ctx.i18n.set_locale(Locale::En);
    assert!(render_to_string(&view).contains("Notes (for_each + Context)"));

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
