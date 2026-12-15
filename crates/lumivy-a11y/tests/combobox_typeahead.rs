use lumivy_a11y::{ComboboxAction, ComboboxState, Key, KeyPress, MenuAction, MenuState, Typeahead};

const FRUITS: [&str; 6] = [
    "Apple",
    "Apricot",
    "Banana",
    "blueberry",
    "Cherry",
    "  Avocado",
];

fn alt(key: Key) -> KeyPress {
    let mut press = KeyPress::new(key);
    press.alt = true;
    press
}

#[test]
fn typeahead_extends_query_and_keeps_matching_item() {
    let mut t = Typeahead::new();
    assert_eq!(t.search('a', 1000, None, &FRUITS), Some(0));
    assert_eq!(
        t.search('p', 1100, Some(0), &FRUITS),
        Some(0),
        "\"ap\" still matches Apple"
    );
    assert_eq!(
        t.search('r', 1200, Some(0), &FRUITS),
        Some(1),
        "\"apr\" moves to Apricot"
    );
    assert_eq!(t.query(), "apr");
}

#[test]
fn typeahead_repeated_letter_cycles_and_ignores_case_and_indent() {
    let mut t = Typeahead::new();
    assert_eq!(t.search('A', 0, None, &FRUITS), Some(0));
    assert_eq!(t.search('a', 100, Some(0), &FRUITS), Some(1));
    assert_eq!(
        t.search('a', 200, Some(1), &FRUITS),
        Some(5),
        "leading spaces ignored"
    );
    assert_eq!(
        t.search('a', 300, Some(5), &FRUITS),
        Some(0),
        "wraps around"
    );
}

#[test]
fn typeahead_resets_after_timeout_and_skips_leading_space() {
    let mut t = Typeahead::new().with_timeout(300);
    assert_eq!(t.search('b', 0, None, &FRUITS), Some(2));
    assert_eq!(
        t.search('c', 1000, Some(2), &FRUITS),
        Some(4),
        "pause starts a new search"
    );
    assert_eq!(t.query(), "c");
    t.reset();
    assert_eq!(t.search(' ', 2000, Some(4), &FRUITS), None);
    assert_eq!(t.query(), "");
    assert_eq!(t.search('z', 2100, Some(4), &FRUITS), None);
}

#[test]
fn menu_handle_char_focuses_matching_item_only_when_open() {
    let mut menu = MenuState::new(FRUITS.len());
    assert_eq!(
        menu.handle_char('b', 0, &FRUITS),
        None,
        "closed menu ignores typing"
    );
    menu.open(None);
    assert_eq!(
        menu.handle_char('b', 10, &FRUITS),
        Some(MenuAction::Focus(2))
    );
    assert_eq!(
        menu.handle_char('l', 20, &FRUITS),
        Some(MenuAction::Focus(3))
    );
    assert_eq!(menu.active(), Some(3));
    menu.close();
    menu.open(None);
    assert_eq!(
        menu.handle_char('c', 30, &FRUITS),
        Some(MenuAction::Focus(4)),
        "closing reset the query"
    );
}

#[test]
fn combobox_arrows_open_then_move_highlight() {
    let mut c = ComboboxState::new(3);
    assert_eq!(
        c.handle_key(KeyPress::new(Key::ArrowDown)),
        Some(ComboboxAction::Open)
    );
    assert!(c.is_open());
    assert_eq!(c.active(), Some(0));
    assert_eq!(
        c.handle_key(KeyPress::new(Key::ArrowDown)),
        Some(ComboboxAction::Highlight(Some(1)))
    );
    assert_eq!(
        c.handle_key(KeyPress::new(Key::ArrowUp)),
        Some(ComboboxAction::Highlight(Some(0)))
    );
    assert_eq!(
        c.handle_key(KeyPress::new(Key::ArrowUp)),
        Some(ComboboxAction::Highlight(Some(2))),
        "wraps"
    );
    c.close();
    assert_eq!(
        c.handle_key(KeyPress::new(Key::ArrowUp)),
        Some(ComboboxAction::Open)
    );
    assert_eq!(c.active(), Some(2), "ArrowUp opens on the last option");
}

#[test]
fn combobox_enter_selects_and_escape_closes_then_clears() {
    let mut c = ComboboxState::new(3);
    assert_eq!(
        c.handle_key(KeyPress::new(Key::Enter)),
        None,
        "closed: let the form submit"
    );
    c.handle_key(KeyPress::new(Key::ArrowDown));
    c.handle_key(KeyPress::new(Key::ArrowDown));
    assert_eq!(
        c.handle_key(KeyPress::new(Key::Enter)),
        Some(ComboboxAction::Select(1))
    );
    assert!(!c.is_open());
    assert_eq!(c.selected(), Some(1));

    assert_eq!(
        c.handle_key(KeyPress::new(Key::ArrowDown)),
        Some(ComboboxAction::Open)
    );
    assert_eq!(c.active(), Some(1), "reopens on the selected option");
    assert_eq!(
        c.handle_key(KeyPress::new(Key::Escape)),
        Some(ComboboxAction::Close)
    );
    assert_eq!(
        c.handle_key(KeyPress::new(Key::Escape)),
        Some(ComboboxAction::Clear)
    );
    assert_eq!(c.selected(), None);
}

#[test]
fn combobox_typing_refilters_and_closes_on_empty_list() {
    let mut c = ComboboxState::new(5);
    assert_eq!(c.input_changed(2), ComboboxAction::Open);
    assert_eq!(c.active(), None, "no automatic highlight by default");
    assert_eq!(c.handle_key(KeyPress::new(Key::Enter)), None);
    assert_eq!(c.input_changed(0), ComboboxAction::Close);
    assert!(!c.is_open());
    assert_eq!(
        c.handle_key(KeyPress::new(Key::ArrowDown)),
        None,
        "nothing to show"
    );

    let mut auto = ComboboxState::new(5).with_auto_highlight(true);
    auto.input_changed(3);
    assert_eq!(auto.active(), Some(0));
    assert_eq!(
        auto.handle_key(KeyPress::new(Key::Enter)),
        Some(ComboboxAction::Select(0))
    );
}

#[test]
fn combobox_alt_arrows_tab_and_shrinking_lists() {
    let mut c = ComboboxState::new(4).with_loop(false);
    assert_eq!(
        c.handle_key(alt(Key::ArrowDown)),
        Some(ComboboxAction::Open)
    );
    assert_eq!(c.active(), None, "Alt+Down opens without highlighting");
    c.handle_key(KeyPress::new(Key::ArrowUp));
    assert_eq!(c.active(), Some(3));
    assert_eq!(
        c.handle_key(KeyPress::new(Key::ArrowDown)),
        Some(ComboboxAction::Highlight(Some(3))),
        "no wrap"
    );
    c.set_count(2);
    assert_eq!(c.active(), None, "highlight past the end is dropped");
    assert_eq!(c.handle_key(alt(Key::ArrowUp)), Some(ComboboxAction::Close));
    assert_eq!(
        c.handle_key(KeyPress::new(Key::Tab)),
        None,
        "closed: Tab moves on"
    );
    c.open();
    assert_eq!(
        c.handle_key(KeyPress::new(Key::Tab)),
        Some(ComboboxAction::Close)
    );
    assert_eq!(c.select(9), None);
    assert_eq!(c.select(1), Some(ComboboxAction::Select(1)));
    assert_eq!(
        c.handle_key(KeyPress::new(Key::Space)),
        None,
        "Space types a space"
    );
}
