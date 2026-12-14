use super::report::Report;

const GUIDE: &str = include_str!("../guide.md");

#[derive(Debug, PartialEq, Eq)]
pub enum Query {
    Index,
    Topic(String),
    Search(String),
}

pub fn run(query: Query, json: bool) -> Result<Report, String> {
    // Split only at second-level headings. Normalize Windows checkouts.
    let guide = GUIDE.replace("\r\n", "\n");
    let mut sections = guide.split("\n## ");
    let intro = sections.next().unwrap();
    let mut index = match &query {
        Query::Search(text) => format!("Recipes matching {text:?}"),
        _ => intro.trim_end().to_owned(),
    };
    let mut topics = Vec::new();
    for section in sections {
        let (name, body) = section.split_once('\n').unwrap();
        if let Query::Search(text) = &query {
            if !section.to_ascii_lowercase().contains(text) {
                continue;
            }
        }
        topics.push(name);
        if matches!(&query, Query::Topic(topic) if topic == name) {
            let text = body.trim();
            if !json {
                println!("{text}");
            }
            return Ok(Report::success()
                .field("topic", name)
                .field("markdown", text));
        }
        index.push_str(&format!(
            "\n- `{name}` — {}",
            body.trim().lines().next().unwrap()
        ));
    }
    if let Query::Topic(name) = query {
        return Err(format!(
            "unknown topic `{name}`. Run `lumivy guide` to list topics or `lumivy guide --search <term>` to search"
        ));
    }
    if topics.is_empty() {
        index.push_str("\nNo matches. Run `lumivy guide` to list all topics.");
    }
    if !json {
        println!("{index}");
    }
    Ok(Report::success()
        .strings("topics", &topics)
        .field("markdown", &index))
}
