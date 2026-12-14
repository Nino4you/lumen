//! Publish the same Markdown the CLI and the repository use.
use super::pages::Ctx;
use lumivy_website::content::href;
use pulldown_cmark::{Event, Parser, Tag};
use std::fs;
use std::path::{Component, Path};

// Exported chapters also appear at the root in llms-full.txt. Make their
// cross-file links independent of the directory, leaving code samples intact.
fn chapter(source: &str, dir: &str, url: impl Fn(&str) -> String) -> String {
    let mut exported = String::new();
    let mut from = 0;
    for (event, range) in Parser::new(source).into_offset_iter() {
        let Event::Start(Tag::Link { dest_url, .. }) = event else {
            continue;
        };
        if dest_url.starts_with(['#', '/']) || dest_url.contains(':') {
            continue;
        }
        let link = &source[range.clone()];
        let dest = super::markdown::repo_path(&dest_url, dir);
        exported.push_str(&source[from..range.start]);
        exported.push_str(&link.replace(&format!("]({dest_url})"), &format!("]({})", url(&dest))));
        from = range.end;
    }
    exported.push_str(&source[from..]);
    exported
}

pub fn write(out: &Path, ctx: &Ctx) -> Result<(), String> {
    let source = fs::read_to_string(ctx.repo.join("llms.txt")).map_err(|e| e.to_string())?;
    let url = |path: &str| match &ctx.site_url {
        Some(site) => format!("{site}/{path}"),
        None => href(path),
    };
    let mut index = source.clone();
    let mut full = String::new();
    for event in Parser::new(&source) {
        let Event::Start(Tag::Link { dest_url, .. }) = event else {
            continue;
        };
        let path = Path::new(dest_url.as_ref());
        if !path.components().all(|c| matches!(c, Component::Normal(_)))
            || !dest_url.ends_with(".md")
            || !(dest_url.starts_with("docs/") || dest_url.as_ref() == "crates/lumivy-cli/guide.md")
        {
            return Err(format!("invalid Markdown source in llms.txt: {dest_url}"));
        }
        let doc =
            fs::read_to_string(ctx.repo.join(path)).map_err(|e| format!("read {dest_url}: {e}"))?;
        // Root-level files such as `README.md` have no folder.
        let dir = dest_url.rsplit_once('/').map_or("", |(dir, _)| dir);
        let doc = chapter(&doc, dir, url);
        let file = out.join(path);
        fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
        fs::write(file, &doc).map_err(|e| e.to_string())?;
        index = index.replace(&format!("]({dest_url})"), &format!("]({})", url(&dest_url)));
        full.push_str(doc.trim_end());
        full.push_str("\n\n");
    }
    index.push_str(&format!(
        "\n## Combined reference\n\n- [Full Markdown]({})\n",
        url("llms-full.txt")
    ));
    fs::write(out.join("llms.txt"), index).map_err(|e| e.to_string())?;
    fs::write(out.join("llms-full.txt"), full).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_links_work_in_both_standalone_and_combined_markdown() {
        let source = "[local](syntax.md#forms) [guide](../crates/lumivy-cli/guide.md) [here](#a) [web](https://example.org) `[code](syntax.md#forms)`";
        assert_eq!(
            chapter(source, "docs", |p| format!("/base/{p}")),
            "[local](/base/docs/syntax.md#forms) [guide](/base/crates/lumivy-cli/guide.md) [here](#a) [web](https://example.org) `[code](syntax.md#forms)`"
        );
    }
}
