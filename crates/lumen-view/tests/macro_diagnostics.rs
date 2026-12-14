//! Compile-error diagnostics for `view!`: void elements and duplicates.

use lumen_view::{el, render_to_string, view};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

const CASES: &[(&str, &str, &str)] = &[
    (
        "void_children",
        r##"view! { <br>"x"</br> }"##,
        "void element `<br>` cannot have children: write `<br />` and move the content outside",
    ),
    (
        "void_unclosed",
        r##"view! { <div><input type="text"><p>"a"</p></div> }"##,
        "void element `<input>` must be self-closed: end the tag with `/>`",
    ),
    (
        "void_unclosed_eof",
        r##"view! { <img src="a.png"> }"##,
        "void element `<img>` must be self-closed: end the tag with `/>`",
    ),
    (
        "dup_attr",
        r##"view! { <div id="a" id="b"></div> }"##,
        "duplicate attribute `id` on `<div>`",
    ),
    (
        "dup_attr_expr",
        r##"view! { <a href="/x" href={String::from("/y")}></a> }"##,
        "duplicate attribute `href` on `<a>`",
    ),
    (
        "dup_bare_attr",
        r##"view! { <input disabled disabled /> }"##,
        "duplicate attribute `disabled` on `<input>`",
    ),
    (
        "dup_class_toggle",
        r##"view! { <span class:on={true} class:on={false}></span> }"##,
        "duplicate `class:on` on `<span>`",
    ),
    (
        "dup_style_prop",
        r##"view! { <p style:color="red" style:color="blue"></p> }"##,
        "duplicate `style:color` on `<p>`",
    ),
    (
        "mismatch_plain",
        r##"view! { <div><p></div> }"##,
        "mismatched closing tag `</div>`, expected `</p>`",
    ),
    (
        "dup_class_expr",
        r##"view! { <p class={String::new()} class={String::new()}></p> }"##,
        "duplicate `class={..}` on `<p>`: use one expression, or `class:name={cond}` per toggled class",
    ),
    (
        "attr_unsupported_type",
        r##"view! { <p title={vec![1u8]}></p> }"##,
        "__lumen_into_attr",
    ),
];

#[test]
fn view_macro_reports_exact_diagnostics() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("macro_diagnostics");
    let src = root.join("src");
    if src.exists() {
        fs::remove_dir_all(&src).expect("remove scratch src");
    }
    let bin_dir = src.join("bin");
    fs::create_dir_all(&bin_dir).expect("create src/bin");

    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let cargo_toml = format!(
        "[package]\nname = \"diag\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n[workspace]\n\n[dependencies]\nlumen-view = {{ path = \"{manifest_dir}\" }}\nlumen-core = {{ path = \"{manifest_dir}/../lumen-core\" }}\n"
    );
    fs::write(root.join("Cargo.toml"), cargo_toml).expect("write Cargo.toml");

    for (name, body, _expected) in CASES {
        let source = format!("use lumen_view::view;\nfn main() {{ let _ = {body}; }}\n");
        fs::write(bin_dir.join(format!("{name}.rs")), source).expect("write case");
    }

    let output = Command::new(env!("CARGO"))
        .args([
            "check",
            "--offline",
            "--bins",
            "--keep-going",
            "--message-format=short",
        ])
        .current_dir(&root)
        .env("CARGO_TARGET_DIR", root.join("target"))
        .env_remove("RUSTFLAGS")
        .output()
        .expect("run nested cargo check");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "nested cargo check should fail\nstderr:\n{stderr}"
    );

    for (name, _body, expected) in CASES {
        let prefix = format!("src/bin/{name}.rs:");
        let matching: Vec<&str> = stderr
            .lines()
            .filter(|line| line.starts_with(&prefix) && line.contains(expected))
            .collect();
        assert!(
            !matching.is_empty(),
            "case `{name}`: expected `{expected}`\nmatching lines:\n{}\nfull stderr:\n{stderr}",
            stderr
                .lines()
                .filter(|line| line.starts_with(&prefix))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

#[test]
fn empty_explicit_close_on_void_is_still_accepted() {
    let v = view! { <div><br></br><input type="text"></input></div> };
    assert_eq!(
        render_to_string(&v),
        r#"<div><br><input type="text"></div>"#
    );
}

#[test]
fn self_closed_void_elements_compile() {
    let v = view! { <p><br/><hr/><img src="a.png"/><input type="text"/></p> };
    assert_eq!(
        render_to_string(&v),
        r#"<p><br><hr><img src="a.png"><input type="text"></p>"#
    );
}

#[test]
fn class_literals_still_merge() {
    let v = view! { <p class="a" class="b"></p> };
    assert_eq!(render_to_string(&v), r#"<p class="a b"></p>"#);
}

#[test]
fn same_attribute_on_nested_elements_is_fine() {
    let v = view! { <div id="a"><span id="b"></span></div> };
    assert_eq!(
        render_to_string(&v),
        r#"<div id="a"><span id="b"></span></div>"#
    );
}

#[test]
fn macro_void_list_matches_ssr() {
    for tag in [
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source",
        "track", "wbr",
    ] {
        assert_eq!(
            render_to_string(&el(tag).child("x").build()),
            format!("<{tag}>"),
            "tag {tag}"
        );
    }
}
