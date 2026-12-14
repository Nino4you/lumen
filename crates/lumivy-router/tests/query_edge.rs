use lumivy_router::{parse_query, Params};

fn params(pairs: &[(&str, &str)]) -> Params {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn empty_string_yields_empty_params() {
    assert_eq!(parse_query(""), Params::new());
}

#[test]
fn lone_question_mark_yields_empty_params() {
    assert_eq!(parse_query("?"), Params::new());
}

#[test]
fn key_without_equals_is_dropped() {
    // No '=' -> split_once fails -> filter_map drops the pair.
    assert_eq!(parse_query("flag"), Params::new());
    assert_eq!(parse_query("?flag"), Params::new());
    // Mixed with a valid pair: only the valid pair survives.
    assert_eq!(parse_query("flag&b=2"), params(&[("b", "2")]));
    assert_eq!(parse_query("b=2&flag"), params(&[("b", "2")]));
}

#[test]
fn key_with_empty_value_keeps_empty_string() {
    assert_eq!(parse_query("a="), params(&[("a", "")]));
    assert_eq!(parse_query("?a="), params(&[("a", "")]));
}

#[test]
fn duplicate_keys_last_value_wins() {
    // Actual behaviour: pairs are collected into a BTreeMap in order,
    // so a later duplicate overwrites the earlier value (no multi-map,
    // no error, no first-wins).
    assert_eq!(parse_query("a=1&a=2"), params(&[("a", "2")]));
    assert_eq!(parse_query("?a=1&a=2&a=3"), params(&[("a", "3")]));
    // Other keys are unaffected by the overwrite.
    assert_eq!(
        parse_query("a=1&b=x&a=2"),
        params(&[("a", "2"), ("b", "x")])
    );
}

#[test]
fn value_containing_equals_is_kept_intact() {
    // split_once splits only on the first '=', rest belongs to the value.
    assert_eq!(parse_query("a=b=c"), params(&[("a", "b=c")]));
    assert_eq!(
        parse_query("?a=b=c&d=e"),
        params(&[("a", "b=c"), ("d", "e")])
    );
    assert_eq!(parse_query("a=="), params(&[("a", "=")]));
}
