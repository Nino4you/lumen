use lumivy_core::transfer::{JsonReader, Transfer};
use lumivy_core::{
    create_hydrated_resource, create_hydrated_transfer_resource, provide_ssr_data, transfer,
    ResourceState, Scope, SsrData,
};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq)]
struct Post {
    id: u32,
    title: String,
    tags: Vec<String>,
    draft: Option<bool>,
}
transfer!(Post {
    id,
    title,
    tags,
    draft
});

fn post() -> Post {
    Post {
        id: 7,
        title: "Hi </script><b> & \"du\"".into(),
        tags: vec!["rust".into(), "ssr\n".into()],
        draft: None,
    }
}

fn inner_json(tag: &str) -> &str {
    let open = "<script id=\"__lumivy_ssr_data__\" type=\"application/json\">";
    &tag[open.len()..tag.len() - "</script>".len()]
}

#[test]
fn string_entries_keep_the_previous_wire_format() {
    let data = SsrData::new();
    data.insert("a", "x<y");
    data.insert("b", "plain");
    assert_eq!(data.to_json(), r#"{"a":"x\u003cy","b":"plain"}"#);

    let parsed = SsrData::from_json(r#"{"a":"x\u003cy", "b" : "plain"}"#).unwrap();
    assert_eq!(parsed.get("a").as_deref(), Some("x<y"));
    assert_eq!(parsed.get_value::<String>("b").as_deref(), Some("plain"));
}

#[test]
fn transfer_values_roundtrip_through_script_tag() {
    let data = SsrData::new();
    data.insert_value("post", &post());
    data.insert_value("count", &42u64);
    data.insert("note", "text");

    let tag = data.to_script_tag();
    let inner = inner_json(&tag);
    assert!(!inner.contains('<') && !inner.contains('>') && !inner.contains('&'));
    assert_eq!(
        Post::from_transfer(&data.get("post").unwrap()),
        Some(post())
    );

    let client = SsrData::from_json(inner).unwrap();
    assert_eq!(client.len(), 3);
    assert_eq!(client.get_value::<Post>("post"), Some(post()));
    assert_eq!(client.get_value::<u64>("count"), Some(42));
    assert_eq!(client.get("count").as_deref(), Some("42"));
    assert_eq!(client.get_value::<String>("note").as_deref(), Some("text"));
    assert_eq!(client.to_json(), data.to_json());
}

struct RawHtml;

impl Transfer for RawHtml {
    fn write_json(&self, out: &mut String) {
        out.push_str(r#"{"html":"<i>&</i>"}"#);
    }
    fn read_json(r: &mut JsonReader<'_>) -> Option<Self> {
        r.skip_value().map(|_| RawHtml)
    }
}

#[test]
fn hand_written_transfer_output_is_made_html_safe() {
    let data = SsrData::new();
    data.insert_value("raw", &RawHtml);
    assert_eq!(
        data.to_json(),
        r#"{"raw":{"html":"\u003ci\u003e\u0026\u003c/i\u003e"}}"#
    );
    assert!(data.get_value::<RawHtml>("raw").is_some());
}

#[test]
fn from_json_accepts_any_value_and_escapes_html() {
    let input = r#"{ "n": -1.5e3, "t": true, "z": null, "arr": [1, "a<b", {"k": []}],
        "s": "line\nnext \ud834\udd1e", "h": "</script>" }"#;
    let data = SsrData::from_json(input).unwrap();
    assert_eq!(data.len(), 6);
    assert_eq!(data.get_value::<f64>("n"), Some(-1500.0));
    assert_eq!(data.get_value::<bool>("t"), Some(true));
    assert_eq!(data.get_value::<Option<u8>>("z"), Some(None));
    assert_eq!(
        data.get("arr").as_deref(),
        Some(r#"[1, "a\u003cb", {"k": []}]"#)
    );
    assert_eq!(data.get("s").as_deref(), Some("line\nnext \u{1d11e}"));
    assert_eq!(data.get("h").as_deref(), Some("</script>"));

    let out = data.to_script_tag();
    assert!(!inner_json(&out).contains('<'));
    let again = SsrData::from_json(inner_json(&out)).unwrap();
    assert_eq!(again.get("h").as_deref(), Some("</script>"));
}

#[test]
fn from_json_rejects_malformed_values() {
    for bad in [
        r#"{"a":}"#,
        r#"{"a":"\x"}"#,
        r#"{"a":"\ud800"}"#,
        r#"{"a":"\udc00"}"#,
        r#"{"a":"open}"#,
        "{\"a\":\"tab\tbyte\"}",
        r#"{"a":[1,}"#,
        r#"{"a":tru}"#,
        r#"{"a":1} x"#,
    ] {
        assert!(SsrData::from_json(bad).is_err(), "accepted {bad}");
    }
}

#[test]
fn take_value_removes_entry_even_on_type_mismatch() {
    let data = SsrData::from_json(r#"{"a":"text","b":[1]}"#).unwrap();
    assert_eq!(data.take_value::<u32>("a"), None);
    assert!(data.get("a").is_none());
    assert_eq!(data.take_value::<Vec<u8>>("b"), Some(vec![1]));
    assert!(data.is_empty());
}

#[test]
fn transfer_resource_keeps_server_entry_and_consumes_client_entry() {
    let server = SsrData::new();
    server.insert_value("post", &post());
    let fetches = Rc::new(Cell::new(0u32));

    Scope::new().run(|| {
        provide_ssr_data(server.clone());
        let f = fetches.clone();
        let res = create_hydrated_transfer_resource::<_, Post, String>(
            "post",
            || (),
            move |_, _| f.set(f.get() + 1),
        );
        assert_eq!(res.state(), ResourceState::Ready(post()));
    });
    assert_eq!(server.len(), 1);

    let client = SsrData::from_json(inner_json(&server.to_script_tag())).unwrap();
    Scope::new().run(|| {
        provide_ssr_data(client.clone());
        let f = fetches.clone();
        let res = create_hydrated_transfer_resource::<_, Post, String>(
            "post",
            || (),
            move |_, _| f.set(f.get() + 1),
        );
        assert_eq!(res.state(), ResourceState::Ready(post()));
        res.refetch();
    });
    assert!(client.is_empty());
    assert_eq!(fetches.get(), 1);
}

#[test]
fn transfer_resource_fetches_when_entry_is_missing_or_wrong_type() {
    let client = SsrData::from_json(r#"{"post":"not a post"}"#).unwrap();
    Scope::new().run(|| {
        provide_ssr_data(client.clone());
        let res = create_hydrated_transfer_resource::<_, Post, String>(
            "post",
            || (),
            |_, setter| setter.reject("fetched".into()),
        );
        assert_eq!(res.state(), ResourceState::Error("fetched".into()));
        let other = create_hydrated_transfer_resource::<_, u32, String>(
            "missing",
            || (),
            |_, setter| setter.resolve(5),
        );
        assert_eq!(other.state(), ResourceState::Ready(5));
    });
}

#[test]
fn legacy_decoder_receives_raw_json_for_non_string_entries() {
    let client = SsrData::from_json(r#"{"ids":[1,2]}"#).unwrap();
    Scope::new().run(|| {
        provide_ssr_data(client.clone());
        let res = create_hydrated_resource::<_, _, String>(
            "ids",
            || (),
            Vec::<u32>::from_transfer,
            |_, setter| setter.resolve(Vec::new()),
        );
        assert_eq!(res.state(), ResourceState::Ready(vec![1, 2]));
    });
}
