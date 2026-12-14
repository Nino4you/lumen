#[test]
fn controls_share_state_and_reset_only_the_count() {
    with_ssr_scope(|| {
        let page = __APP__::app();
        for action in ["plus", "plus", "minus", "mode"] {
            testing::click(&page, action).unwrap();
        }
        assert!(render_to_string(&page).contains("Clicks: 1 (dark mode)"));
        testing::click(&page, "reset").unwrap();
        assert!(render_to_string(&page).contains("Clicks: 0 (dark mode)"));
    });
}
