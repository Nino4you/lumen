//! Debug-build template keys for `lumivy dev` (template hot reload).

use lumivy_template::{expand, expand_with_templates, lex, HoleKind};

fn input(prefix: &str, body: &str) -> lumivy_template::tok::TokenStream {
    lex::lex(&format!("{prefix} {body}")).expect("lexes")
}

const BODY: &str = r#"
    <div class="row">
        <span>{name}</span>
        <button on:click={move || go()}>"Go"</button>
        {show_or(cond, || view! { <p>"inner"</p> }, || view! { <b>"x"</b> })}
    </div>
"#;

#[test]
fn templates_are_listed_in_key_order() {
    let (_, tpls) = expand_with_templates(input("@crate (::lumivy_view)", BODY));
    assert!(!tpls.is_empty());
    for (i, t) in tpls.iter().enumerate() {
        assert_eq!(t.index as usize, i);
    }
    let row = &tpls[0];
    assert_eq!(row.first_tag, "div");
    assert_eq!(row.root_count, 1);
    assert!(row.html.starts_with("<div class=\"row\">"), "{}", row.html);
    assert_eq!(
        row.holes,
        vec![HoleKind::Slot, HoleKind::Click(false), HoleKind::Slot]
    );
}

#[test]
fn indexes_restart_per_expansion() {
    let (_, a) = expand_with_templates(input("@crate (::lumivy_view)", BODY));
    let (_, b) = expand_with_templates(input("@crate (::lumivy_view)", BODY));
    assert_eq!(a, b);
}

#[test]
fn debug_builds_call_tpl_view_hot_with_the_invocation_site() {
    let out = expand(input("@crate (::lumivy_view)", BODY)).to_string();
    assert!(out.contains("tpl_view_hot"), "{out}");
    assert!(out.contains("file ! ()"), "{out}");
    assert!(out.contains("line ! ()"), "{out}");
    assert!(out.contains("column ! ()"), "{out}");
    assert!(out.contains("cfg (debug_assertions)"), "{out}");
    assert!(out.contains("cfg (not (debug_assertions))"), "{out}");
    // Without hooks there is no renderer to enable.
    assert!(!out.contains("enable_hot_templates"), "{out}");
}

#[test]
fn hooks_enable_hot_templates_only_when_a_template_is_emitted() {
    let with = expand(input("@crate (::lumivy_view) @hooks (::h)", BODY)).to_string();
    assert!(with.contains("enable_hot_templates"), "{with}");
    let without = expand(input("@crate (::lumivy_view) @hooks (::h)", "{name}")).to_string();
    assert!(!without.contains("enable_hot_templates"), "{without}");
    assert!(!without.contains("tpl_view_hot"), "{without}");
}

#[test]
fn skeleton_ignores_markup_but_not_code() {
    use lumivy_template::expand_skeleton;
    let sk = |body: &str| expand_skeleton(input("@crate (::lumivy_view) @hooks (::h)", body));
    let (a, ta) = sk(BODY);
    let (b, tb) = sk(&BODY
        .replace("\"Go\"", "\"Los\"")
        .replace("class=\"row\"", "class=\"row wide\" title=\"t\""));
    assert_eq!(a, b);
    assert_ne!(ta[0].html, tb[0].html);
    assert_eq!(ta[0].holes, tb[0].holes);
    assert!(!a.contains("Go"), "{a}");

    let (c, _) = sk(&BODY.replace("{name}", "{name.len()}"));
    assert_ne!(a, c);
    let (d, _) = sk(&BODY.replace("go()", "stop()"));
    assert_ne!(a, d);
    // The normal expansion is unaffected by an earlier skeleton run.
    assert!(expand(input("@crate (::lumivy_view)", BODY))
        .to_string()
        .contains("\"<div class=\\\"row\\\">"));
}
