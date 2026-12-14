//! Heading text and anchor slugs, shared by `build.rs` and the site
//! generator so search results and rendered headings agree.

/// Plain text of a Markdown heading line: drops code ticks, emphasis
/// stars and link targets (`[a](b)` -> `a`).
pub fn heading_text(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    let mut chars = md.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '`' | '*' => {}
            '\\' => {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            }
            ']' if chars.peek() == Some(&'(') => {
                for n in chars.by_ref() {
                    if n == ')' {
                        break;
                    }
                }
            }
            '[' => {}
            _ => out.push(c),
        }
    }
    out.trim().to_string()
}

/// GitHub-style anchor: lowercase, letters, digits, `-` and `_` kept,
/// spaces become `-`, everything else is dropped.
pub fn slugify(text: &str) -> String {
    let mut s = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_alphanumeric() || c == '-' || c == '_' {
            s.extend(c.to_lowercase());
        } else if c == ' ' {
            s.push('-');
        }
    }
    s
}

/// Makes slugs unique within one page the way GitHub does (`x`, `x-1`, ...).
#[derive(Default)]
pub struct Slugger {
    seen: Vec<String>,
}

impl Slugger {
    pub fn slug(&mut self, text: &str) -> String {
        let base = slugify(text);
        let mut slug = base.clone();
        let mut n = 0;
        while self.seen.contains(&slug) {
            n += 1;
            slug = format!("{base}-{n}");
        }
        self.seen.push(slug.clone());
        slug
    }
}
