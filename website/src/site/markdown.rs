//! Markdown to HTML for the docs: heading anchors, highlighted code
//! blocks with copy buttons, scrollable tables and site-relative links.

use lumivy::render_to_string;
use lumivy_website::content::{doc_path, href, DOCS, GITHUB_BLOB};
use lumivy_website::highlight::code_block;
use lumivy_website::slug::Slugger;
use pulldown_cmark::{CodeBlockKind, CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

pub struct Heading {
    pub level: u8,
    pub text: String,
    pub id: String,
}

pub struct Doc {
    pub title: String,
    pub html: String,
    pub headings: Vec<Heading>,
}

pub(super) fn repo_path(path: &str, dir: &str) -> String {
    // Resolve against the source folder.
    let mut parts: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// Where a Markdown link points, given the folder of the source file
/// (`docs` or the repository root).
fn rewrite_link(dest: &str, dir: &str) -> String {
    if dest.starts_with("http://")
        || dest.starts_with("https://")
        || dest.starts_with('#')
        || dest.starts_with("mailto:")
    {
        return dest.to_string();
    }
    let (path, frag) = match dest.split_once('#') {
        Some((p, f)) => (p, format!("#{f}")),
        None => (dest, String::new()),
    };
    let repo_path = repo_path(path, dir);
    let site = match repo_path.as_str() {
        "crates/lumivy-cli/guide.md" => Some(format!("/{repo_path}")),
        "CHANGELOG.md" => Some("/changelog/".to_string()),
        "docs/perf-budget.md" => Some("/performance/".to_string()),
        p => p
            .strip_prefix("docs/")
            .and_then(|f| DOCS.iter().find(|d| d.file == f))
            .map(|d| doc_path(d.slug)),
    };
    match site {
        Some(p) => format!("{}{frag}", href(&p)),
        None => format!("{GITHUB_BLOB}/{repo_path}{frag}"),
    }
}

fn level_num(l: HeadingLevel) -> u8 {
    match l {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// Renders `md`. `dir` is the source folder for links; `drop_h1` removes
/// the first `#` heading (pages that print their own title).
pub fn render(md: &str, dir: &str, drop_h1: bool) -> Doc {
    let md = md.replace("\r\n", "\n");
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let mut events: Vec<Event> = Vec::new();
    let mut headings = Vec::new();
    let mut slugger = Slugger::default();
    let mut title = String::new();

    let mut heading: Option<(u8, Vec<Event>)> = None;
    let mut code: Option<(String, String)> = None;

    for ev in Parser::new_ext(&md, opts) {
        if let Some((_, buf)) = code.as_mut() {
            match ev {
                Event::Text(t) => buf.push_str(&t),
                Event::End(TagEnd::CodeBlock) => {
                    let (lang, text) = code.take().unwrap_or_default();
                    let text = if lang == "rust" {
                        // Hidden doctest lines.
                        text.lines()
                            .filter(|l| !(l.starts_with("# ") || *l == "#"))
                            .collect::<Vec<_>>()
                            .join("\n")
                    } else {
                        text
                    };
                    let view = code_block(&lang, text.trim_end(), "Copy");
                    events.push(Event::Html(CowStr::from(render_to_string(&view))));
                }
                _ => {}
            }
            continue;
        }
        if let Some((level, buf)) = heading.as_mut() {
            if let Event::End(TagEnd::Heading(_)) = ev {
                let level = *level;
                let inner = std::mem::take(buf);
                heading = None;
                let text: String = inner
                    .iter()
                    .filter_map(|e| match e {
                        Event::Text(t) | Event::Code(t) => Some(t.to_string()),
                        _ => None,
                    })
                    .collect();
                if level == 1 && title.is_empty() {
                    title = text.clone();
                    if drop_h1 {
                        continue;
                    }
                }
                let id = slugger.slug(&text);
                let mut inner_html = String::new();
                pulldown_cmark::html::push_html(&mut inner_html, inner.into_iter());
                if level == 2 || level == 3 {
                    headings.push(Heading {
                        level,
                        text,
                        id: id.clone(),
                    });
                }
                let anchor = if level > 1 {
                    format!("<a class=\"anchor\" href=\"#{id}\" aria-hidden=\"true\" tabindex=\"-1\">#</a>")
                } else {
                    String::new()
                };
                events.push(Event::Html(CowStr::from(format!(
                    "<h{level} id=\"{id}\">{inner_html}{anchor}</h{level}>"
                ))));
            } else {
                buf.push(ev);
            }
            continue;
        }
        match ev {
            Event::Start(Tag::Heading { level, .. }) => {
                heading = Some((level_num(level), Vec::new()))
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split([' ', ',']).next().unwrap_or("").to_string()
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                code = Some((lang, String::new()));
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                let dest = rewrite_link(&dest_url, dir);
                events.push(Event::Start(Tag::Link {
                    link_type,
                    dest_url: CowStr::from(dest),
                    title,
                    id,
                }));
            }
            Event::Start(Tag::Table(a)) => {
                events.push(Event::Html(CowStr::from(
                    "<div class=\"table-wrap\" tabindex=\"0\">",
                )));
                events.push(Event::Start(Tag::Table(a)));
            }
            Event::End(TagEnd::Table) => {
                events.push(Event::End(TagEnd::Table));
                events.push(Event::Html(CowStr::from("</div>")));
            }
            other => events.push(other),
        }
    }

    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, events.into_iter());
    Doc {
        title,
        html,
        headings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_map_to_site_pages() {
        lumivy_website::content::set_base("/");
        assert_eq!(rewrite_link("syntax.md", "docs"), "/docs/syntax/");
        assert_eq!(rewrite_link("README.md", "docs"), "/docs/");
        assert_eq!(
            rewrite_link("tutorial.md#2-x", "docs"),
            "/docs/tutorial/#2-x"
        );
        assert_eq!(rewrite_link("perf-budget.md", "docs"), "/performance/");
        assert_eq!(rewrite_link("#5-events", "docs"), "#5-events");
        assert_eq!(
            rewrite_link("../crates/lumivy-view/tests/ssr_alloc_count.rs", "docs"),
            format!("{GITHUB_BLOB}/crates/lumivy-view/tests/ssr_alloc_count.rs")
        );
        assert_eq!(rewrite_link("docs/README.md", ""), "/docs/");
        lumivy_website::content::set_base("/lumivy/");
        assert_eq!(rewrite_link("syntax.md", "docs"), "/lumivy/docs/syntax/");
        lumivy_website::content::set_base("/");
    }

    #[test]
    fn headings_code_and_tables() {
        let md = "# Title\n\n## 5. Events\n\nText `x`.\n\n```rust\n# use hidden;\nlet a = 1;\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";
        let doc = render(md, "docs", true);
        assert_eq!(doc.title, "Title");
        assert!(!doc.html.contains("<h1"));
        assert!(
            doc.html
                .contains("<h2 id=\"5-events\">5. Events<a class=\"anchor\" href=\"#5-events\""),
            "{}",
            doc.html
        );
        assert!(
            doc.html.contains("<span class=\"k\">let</span>"),
            "{}",
            doc.html
        );
        assert!(!doc.html.contains("use hidden"));
        assert!(doc
            .html
            .contains("<div class=\"table-wrap\" tabindex=\"0\"><table>"));
        assert_eq!(doc.headings.len(), 1);
        assert_eq!(doc.headings[0].id, "5-events");
    }
}
