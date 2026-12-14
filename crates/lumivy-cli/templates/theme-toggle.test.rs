#[test]
fn toggles_the_pressed_state_and_class() {
    with_ssr_scope(|| {
        let page = __APP__::app();
        let initial = render_to_string(&page);
        assert!(initial.contains("aria-pressed=\"false\""));
        testing::click(&page, "theme").unwrap();
        let dark = render_to_string(&page);
        assert!(dark.contains("class=\"dark\""));
        assert!(dark.contains("aria-pressed=\"true\""));
        testing::click(&page, "theme").unwrap();
        assert_eq!(render_to_string(&page), initial);
    });
}
