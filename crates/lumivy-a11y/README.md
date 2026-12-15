# lumivy-a11y

Optional, dependency-free headless accessibility state machines for Lumivy.
They produce focus/selection actions and leave rendering and focus calls to the
application.

- `DialogFocus` — focus trap, tab cycling, Escape dismissal and focus restore.
- `TabsState` — roving tabindex, horizontal/vertical arrow keys, optional
  automatic or manual activation.
- `MenuState` — menu open/close, arrow/Home/End navigation and activation.

Enable the optional facade feature to use it through `lumivy`:

```toml
lumivy = { version = "0.2.0", features = ["a11y"] }
```

```rust
use lumivy::a11y::{DialogAction, DialogFocus, Key, KeyPress};

let mut dialog = DialogFocus::new();
assert_eq!(dialog.open(3, None, 7), Some(0));
assert_eq!(
    dialog.handle_key(KeyPress::shift(Key::Tab)),
    Some(DialogAction::Focus(2))
);
```
