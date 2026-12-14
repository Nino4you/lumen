//! The code tour snippets. They are compiled here and tested, and the
//! tour shows these exact files.

mod counter;
mod form;
mod list;
mod routing;

use lumivy::{render_to_string, Scope};

fn ssr(f: impl FnOnce() -> lumivy::View) -> String {
    let scope = Scope::new();
    let html = scope.run(|| render_to_string(&f()));
    scope.dispose();
    html
}

#[test]
fn counter_renders() {
    assert!(ssr(counter::counter).contains("<p>Clicked 0 times</p>"));
}

#[test]
fn list_renders_rows() {
    let html = ssr(list::todo_list);
    assert!(html.contains("<li>Write the docs<button"), "{html}");
    assert!(html.contains("Ship 0.1"));
}

#[test]
fn form_selects_plan() {
    let html = ssr(form::signup);
    assert!(
        html.contains(r#"<option value="team" selected>Team</option>"#),
        "{html}"
    );
    assert!(html.contains("<button disabled>"), "{html}");
}

#[test]
fn routing_matches_params() {
    assert!(ssr(|| routing::app("/users/7")).contains("<h1>User 7</h1>"));
    assert!(ssr(|| routing::app("/nope")).contains("<h1>Not found</h1>"));
}
