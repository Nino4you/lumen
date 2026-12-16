//! `lumivy dev` template overrides: `tpl_view_hot` asks the installed lookup.

use lumivy_view::template::__hot::{self, Override};
use lumivy_view::{__view_convert, View};

fn lookup(file: &'static str, line: u32, col: u32, idx: u32) -> Option<Override> {
    (file == "src/app.rs" && line == 3 && col == 5 && idx == 1).then_some(("<p>new</p>", &[3], "p"))
}

fn build(idx: u32) -> View {
    __view_convert::tpl_view_hot(
        "src/app.rs",
        3,
        5,
        idx,
        "<div>old</div>",
        &[3, 0],
        "div",
        1,
        __view_convert::tpl_holes(),
    )
}

fn parts(v: &View) -> (&'static str, &'static [u8], &'static str) {
    match v {
        View::Template(t) => (t.html, t.walk, t.first_tag),
        _ => panic!("expected a template view"),
    }
}

#[test]
fn compiled_template_without_lookup() {
    __hot::set_lookup(None);
    assert_eq!(parts(&build(1)), ("<div>old</div>", &[3u8, 0][..], "div"));
}

#[test]
fn lookup_replaces_html_walk_and_tag_by_key() {
    __hot::set_lookup(Some(lookup));
    assert_eq!(parts(&build(1)), ("<p>new</p>", &[3u8][..], "p"));
    // Another index of the same invocation keeps the compiled template.
    assert_eq!(parts(&build(0)), ("<div>old</div>", &[3u8, 0][..], "div"));
    __hot::set_lookup(None);
}
