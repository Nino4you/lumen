# lumen-core

Fine-grained reactivity — the performance core of Lumen. Without a virtual DOM, an effect that reads a `Signal` is subscribed to it, so when the value changes only the affected effects (for example one text node or one attribute) re-run; cost per update is O(affected), not O(page).

```rust
use lumen_core::{signal, Effect};

let count = signal(0);
let seen = signal(String::new());
let _e = Effect::new({
    let c = count.clone();
    let s = seen.clone();
    move || s.set(c.get().to_string())
});

count.set(41);
assert_eq!(seen.get(), "41");
```

See the [workspace signals documentation](../../docs/signals.md).

Licensed under the MIT License.
