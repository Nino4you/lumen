use lumivy_a11y::{
    Activation, DialogAction, DialogFocus, Key, KeyPress, MenuAction, MenuState, Orientation,
    TabsState,
};

#[test]
fn dialog_focus_trap_cycles_and_restores() {
    let mut dialog = DialogFocus::new();
    assert!(!dialog.is_open());
    assert_eq!(dialog.open(3, None, 7), Some(0));
    assert!(dialog.is_open());
    assert_eq!(dialog.active(), Some(0));

    assert_eq!(
        dialog.handle_key(KeyPress::new(Key::Tab)),
        Some(DialogAction::Focus(1))
    );
    assert_eq!(
        dialog.handle_key(KeyPress::new(Key::Tab)),
        Some(DialogAction::Focus(2))
    );
    assert_eq!(
        dialog.handle_key(KeyPress::new(Key::Tab)),
        Some(DialogAction::Focus(0))
    );
    assert_eq!(
        dialog.handle_key(KeyPress::shift(Key::Tab)),
        Some(DialogAction::Focus(2))
    );
    assert_eq!(
        dialog.handle_key(KeyPress::new(Key::Escape)),
        Some(DialogAction::Dismiss)
    );
    assert!(dialog.is_open());
    assert_eq!(dialog.close(), Some(7));
    assert!(!dialog.is_open());
    assert_eq!(dialog.close(), None);

    let mut modified = KeyPress::new(Key::Tab);
    modified.ctrl = true;
    assert_eq!(dialog.open(3, Some(9), 4), Some(2));
    assert_eq!(modified.key, Key::Tab);
    assert_eq!(dialog.handle_key(modified), None);
}

#[test]
fn dialog_handles_empty_and_shrinking_traps() {
    let mut dialog = DialogFocus::new();
    assert_eq!(dialog.open(0, Some(1), 2), None);
    assert_eq!(dialog.handle_key(KeyPress::new(Key::Tab)), None);

    dialog.open(4, Some(3), 0);
    dialog.set_focusable(2);
    assert_eq!(dialog.active(), Some(1));
    assert_eq!(
        dialog.handle_key(KeyPress::shift(Key::Tab)),
        Some(DialogAction::Focus(0))
    );
    dialog.set_focusable(0);
    assert_eq!(dialog.active(), None);
    assert_eq!(dialog.handle_key(KeyPress::new(Key::Tab)), None);
}

#[test]
fn tabs_automatic_and_manual_activation() {
    let mut tabs = TabsState::new(3, 0);
    assert_eq!(tabs.selected(), 0);
    assert_eq!(tabs.tab_index(0), 0);
    assert_eq!(tabs.tab_index(1), -1);

    assert_eq!(
        tabs.handle_key(KeyPress::new(Key::ArrowRight)),
        lumivy_a11y::TabsAction {
            focus: Some(1),
            selected: Some(1)
        }
    );
    assert_eq!(tabs.selected(), 1);
    assert_eq!(tabs.active(), 1);
    assert!(tabs.is_selected(1));
    assert_eq!(tabs.tab_index(1), 0);
    assert_eq!(tabs.tab_index(0), -1);

    assert_eq!(
        tabs.handle_key(KeyPress::new(Key::End)),
        lumivy_a11y::TabsAction {
            focus: Some(2),
            selected: Some(2)
        }
    );
    assert_eq!(
        tabs.handle_key(KeyPress::new(Key::Home)),
        lumivy_a11y::TabsAction {
            focus: Some(0),
            selected: Some(0)
        }
    );
    assert_eq!(
        tabs.handle_key(KeyPress::new(Key::ArrowLeft)),
        lumivy_a11y::TabsAction {
            focus: Some(2),
            selected: Some(2)
        }
    );
    // Cross-axis arrows are ignored.
    assert_eq!(
        tabs.handle_key(KeyPress::new(Key::ArrowDown)),
        lumivy_a11y::TabsAction::default()
    );

    let mut vertical = TabsState::new(3, 0)
        .with_orientation(Orientation::Vertical)
        .with_activation(Activation::Manual);
    assert_eq!(
        vertical.handle_key(KeyPress::new(Key::ArrowRight)),
        lumivy_a11y::TabsAction::default()
    );
    assert_eq!(
        vertical.handle_key(KeyPress::new(Key::ArrowDown)),
        lumivy_a11y::TabsAction {
            focus: Some(1),
            selected: None
        }
    );
    assert_eq!(vertical.active(), 1);
    assert_eq!(vertical.selected(), 0);
    assert_eq!(vertical.tab_index(1), 0);
    assert_eq!(
        vertical.handle_key(KeyPress::new(Key::Enter)),
        lumivy_a11y::TabsAction {
            focus: None,
            selected: Some(1)
        }
    );
    assert_eq!(vertical.selected(), 1);
    assert!(vertical.select(2));
    assert!(!vertical.select(3));
    assert_eq!(vertical.selected(), 2);
    vertical.set_count(1);
    assert_eq!(vertical.selected(), 0);
    assert_eq!(vertical.active(), 0);
}

#[test]
fn menu_navigation_activation_and_close() {
    let mut menu = MenuState::new(3);
    assert!(!menu.is_open());
    assert_eq!(menu.handle_key(KeyPress::new(Key::ArrowDown)), None);
    assert_eq!(menu.open(None), Some(0));
    assert!(menu.is_open());

    assert_eq!(
        menu.handle_key(KeyPress::new(Key::ArrowDown)),
        Some(MenuAction::Focus(1))
    );
    assert_eq!(
        menu.handle_key(KeyPress::new(Key::ArrowUp)),
        Some(MenuAction::Focus(0))
    );
    assert_eq!(
        menu.handle_key(KeyPress::new(Key::ArrowUp)),
        Some(MenuAction::Focus(2))
    );
    assert_eq!(
        menu.handle_key(KeyPress::new(Key::Home)),
        Some(MenuAction::Focus(0))
    );
    assert_eq!(
        menu.handle_key(KeyPress::new(Key::End)),
        Some(MenuAction::Focus(2))
    );
    assert_eq!(
        menu.handle_key(KeyPress::new(Key::Enter)),
        Some(MenuAction::Activate(2))
    );
    assert_eq!(
        menu.handle_key(KeyPress::new(Key::Space)),
        Some(MenuAction::Activate(2))
    );
    assert_eq!(
        menu.handle_key(KeyPress::new(Key::Escape)),
        Some(MenuAction::Close)
    );
    assert!(!menu.is_open());
    assert_eq!(menu.active(), None);

    let mut clamped = MenuState::new(3).with_loop(false);
    clamped.open(Some(0));
    assert_eq!(
        clamped.handle_key(KeyPress::new(Key::ArrowUp)),
        Some(MenuAction::Focus(0))
    );
    assert_eq!(
        clamped.handle_key(KeyPress::new(Key::End)),
        Some(MenuAction::Focus(2))
    );
    assert_eq!(
        clamped.handle_key(KeyPress::new(Key::ArrowDown)),
        Some(MenuAction::Focus(2))
    );
    clamped.close();
    assert_eq!(clamped.open(Some(10)), Some(2));
    clamped.set_count(0);
    assert_eq!(clamped.active(), None);
    assert_eq!(
        clamped.handle_key(KeyPress::new(Key::Tab)),
        Some(MenuAction::Close)
    );
}
