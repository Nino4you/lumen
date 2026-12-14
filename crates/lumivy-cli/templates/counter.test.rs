#[test]
fn increments_the_counter() {
    with_ssr_scope(|| {
        let page = __APP__::app();
        assert!(render_to_string(&page).contains("Count: 0"));
        testing::click(&page, "increment").unwrap();
        assert_eq!(testing::text(&page, "count").unwrap(), "Count: 1");
    });
}
