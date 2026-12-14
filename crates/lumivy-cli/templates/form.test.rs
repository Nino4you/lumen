#[test]
fn validates_then_clears_the_form() {
    with_ssr_scope(|| {
        let page = __APP__::app();
        testing::submit(&page, "contact").unwrap();
        assert_eq!(render_to_string(&page).matches("role=\"alert\"").count(), 2);
        testing::input(&page, "name", "Ada").unwrap();
        testing::input(&page, "email", "ada@example.org").unwrap();
        testing::submit(&page, "contact").unwrap();
        let html = render_to_string(&page);
        assert!(html.contains("Saved Ada &lt;ada@example.org&gt;"));
        assert!(!html.contains("role=\"alert\""));
        assert_eq!(html.matches("value=\"\"").count(), 2);
    });
}
