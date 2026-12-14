use lumivy_view::{html, render_to_string, ElementBuilder};

type TagBuilder = fn() -> ElementBuilder;

const TAGS: &[(&str, TagBuilder)] = &[
    ("a", html::a),
    ("abbr", html::abbr),
    ("address", html::address),
    ("area", html::area),
    ("article", html::article),
    ("aside", html::aside),
    ("audio", html::audio),
    ("b", html::b),
    ("base", html::base),
    ("bdi", html::bdi),
    ("bdo", html::bdo),
    ("blockquote", html::blockquote),
    ("body", html::body),
    ("br", html::br),
    ("button", html::button),
    ("canvas", html::canvas),
    ("caption", html::caption),
    ("cite", html::cite),
    ("code", html::code),
    ("col", html::col),
    ("colgroup", html::colgroup),
    ("data", html::data),
    ("datalist", html::datalist),
    ("dd", html::dd),
    ("del", html::del),
    ("details", html::details),
    ("dfn", html::dfn),
    ("dialog", html::dialog),
    ("div", html::div),
    ("dl", html::dl),
    ("dt", html::dt),
    ("em", html::em),
    ("embed", html::embed),
    ("fieldset", html::fieldset),
    ("figcaption", html::figcaption),
    ("figure", html::figure),
    ("footer", html::footer),
    ("form", html::form),
    ("h1", html::h1),
    ("h2", html::h2),
    ("h3", html::h3),
    ("h4", html::h4),
    ("h5", html::h5),
    ("h6", html::h6),
    ("head", html::head),
    ("header", html::header),
    ("hgroup", html::hgroup),
    ("hr", html::hr),
    ("html", html::html),
    ("i", html::i),
    ("iframe", html::iframe),
    ("img", html::img),
    ("input", html::input),
    ("ins", html::ins),
    ("kbd", html::kbd),
    ("label", html::label),
    ("legend", html::legend),
    ("li", html::li),
    ("link", html::link),
    ("main", html::main),
    ("map", html::map),
    ("mark", html::mark),
    ("menu", html::menu),
    ("meta", html::meta),
    ("meter", html::meter),
    ("nav", html::nav),
    ("noscript", html::noscript),
    ("object", html::object),
    ("ol", html::ol),
    ("optgroup", html::optgroup),
    ("option", html::option),
    ("output", html::output),
    ("p", html::p),
    ("picture", html::picture),
    ("pre", html::pre),
    ("progress", html::progress),
    ("q", html::q),
    ("rp", html::rp),
    ("rt", html::rt),
    ("ruby", html::ruby),
    ("s", html::s),
    ("samp", html::samp),
    ("search", html::search),
    ("section", html::section),
    ("select", html::select),
    ("slot", html::slot),
    ("small", html::small),
    ("source", html::source),
    ("span", html::span),
    ("strong", html::strong),
    ("sub", html::sub),
    ("summary", html::summary),
    ("sup", html::sup),
    ("table", html::table),
    ("tbody", html::tbody),
    ("td", html::td),
    ("template", html::template),
    ("textarea", html::textarea),
    ("tfoot", html::tfoot),
    ("th", html::th),
    ("thead", html::thead),
    ("time", html::time),
    ("title", html::title),
    ("tr", html::tr),
    ("track", html::track),
    ("u", html::u),
    ("ul", html::ul),
    ("var", html::var),
    ("video", html::video),
    ("wbr", html::wbr),
];

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

#[test]
fn html_module_covers_the_standard_elements() {
    assert_eq!(TAGS.len(), 110);
    for (i, (name, _)) in TAGS.iter().enumerate() {
        assert!(
            !TAGS[..i].iter().any(|(seen, _)| seen == name),
            "duplicate tag {name}"
        );
    }
    for (tag, builder) in TAGS {
        let rendered = render_to_string(&builder().build());
        if VOID.contains(tag) {
            assert_eq!(rendered, format!("<{tag}>"), "void tag {tag}");
        } else {
            assert_eq!(rendered, format!("<{tag}></{tag}>"), "tag {tag}");
        }
    }
}

#[test]
fn html_builders_chain_like_el() {
    let v = html::table()
        .child(html::tbody().child(html::tr().child(html::td().child("x"))))
        .build();
    assert_eq!(
        render_to_string(&v),
        "<table><tbody><tr><td>x</td></tr></tbody></table>"
    );
}

#[test]
fn form_controls_render() {
    let v = html::select()
        .child(html::option().attr("value", "a").child("A"))
        .build();
    assert_eq!(
        render_to_string(&v),
        r#"<select><option value="a">A</option></select>"#
    );
}
