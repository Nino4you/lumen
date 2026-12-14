#[test]
fn removes_only_the_requested_task() {
    with_ssr_scope(|| {
        let page = __APP__::app();
        for label in ["Read", "Write"] {
            testing::input(&page, "draft", label).unwrap();
            testing::submit(&page, "tasks").unwrap();
        }
        testing::click(&page, "remove-1").unwrap();
        let html = render_to_string(&page);
        assert!(!html.contains("Read"));
        assert!(html.contains("Write"));
        testing::click(&page, "remove-2").unwrap();
        assert!(render_to_string(&page).contains("No tasks yet."));
    });
}
