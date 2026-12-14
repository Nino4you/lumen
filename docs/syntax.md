# Lumen syntax guide

`view!` builds a `View` tree. SSR renders it to a string. The browser renderer mounts or hydrates the same tree.

Rules that cover most code:

- Put reactive reads in children, attributes, or closures. The renderer binds one effect per reactive node or attribute.
- Signals are `Copy`. Capture a signal by copy inside a closure. Do not clone it.
- A signal read at build time is read once. A signal read inside a bound expression updates.

Rust samples below are compiled as doctests. Samples that must not compile use `compile_fail`.

## 1. Quick start

A counter is a signal, a text binding, and a click handler.

```rust
use lumen::{render_to_string, signal, view};

let count = signal(0);
let v = view! {
    <div>
        <p>"Count: " {count}</p>
        <button type="button" on:click={move || count.update(|n| *n += 1)}>"Increment"</button>
    </div>
};
assert_eq!(
    render_to_string(&v),
    r#"<div><p>Count: 0</p><button type="button">Increment</button></div>"#
);

count.set(1);
assert_eq!(
    render_to_string(&v),
    r#"<div><p>Count: 1</p><button type="button">Increment</button></div>"#
);
```

SSR reads current signal values. In the browser, the text effect rewrites only that text node when `count` changes.

## 2. Children

Write a string literal directly for fixed text. Write `{expr}` for a value.

| You write in a child position | Node kind | Updates |
| --- | --- | --- |
| `"text"` (no braces) | `View::StaticText` | No |
| `{"text"}`, `{&str}`, `{String}` | `View::Text` | No |
| `{age}` for `age: i32`, other numbers, `char` | `View::Text`, formatted once at build | No |
| `{Signal<String>}`, `{Computed<String>}` | `View::Dynamic` | Yes |
| `{Signal<T: Display>}`, `{Computed<T>}` | `View::DynamicText` | Yes |
| `{move \|\| expr}` where `expr: Display` | `View::DynamicText` | Yes, when a read signal changes |
| `{view}`, `{el(..).build()}`, a component call | `View::Element` (or the returned view) | Only inner bindings update |
| `{Option<View>}` | The inner view, or `View::Empty` for `None` | Inner bindings only |
| `{Vec<View>}` | `View::Fragment` | Inner bindings only |

`Computed<T>` in a child position requires `T: Display + Clone + PartialEq + 'static`.

```rust
use lumen::{computed, render_to_string, signal, view, View};

fn badge(text: &str) -> View {
    view! { <span class="badge">{text}</span> }
}

let label = "World".to_string();
let name = signal("Ada".to_string());
let n = signal(2i32);
let doubled = computed(move || n.get() * 2);
let extra = view! { <b>"extra"</b> };
let opt = Some(view! { <i>"opt"</i> });
let rows: Vec<View> = vec![view! { <u>"a"</u> }];

let v = view! {
    <div>
        "lit"
        <p>{label}</p>
        <p>{name}</p>
        <p>{n}</p>
        <p>{doubled}</p>
        <p>{move || format!("n={}", n.get())}</p>
        {badge("new")}
        {extra}
        {opt}
        {rows}
    </div>
};
assert_eq!(
    render_to_string(&v),
    r#"<div>lit<p>World</p><p>Ada</p><p>2</p><p>4</p><p>n=2</p><span class="badge">new</span><b>extra</b><i>opt</i><u>a</u></div>"#
);
```

A plain number or `char` as a child formats once, at build time. It is a snapshot, like any other value read at build time. Bind a signal or a closure when the number must update.

```rust
use lumen::{el, render_to_string, view};

let age = 42i32;
let items = vec!["a", "b"];

let v = view! { <p>"Age: " {age}</p> };
assert_eq!(render_to_string(&v), "<p>Age: 42</p>");

let v = el("p").child(items.len()).build();
assert_eq!(render_to_string(&v), "<p>2</p>");
```

## 3. Attributes

Attributes accept the same shapes as children, plus presence semantics for booleans.

A boolean attribute is present or absent. It never renders `="true"` or `="false"`.

| You write | Renders in SSR | Updates in the browser |
| --- | --- | --- |
| `title="lit"` | `title="lit"` | No |
| `disabled` (bare name) | `disabled=""` | No |
| `title={&str}`, `title={String}` | `title="value"` | No |
| `tabindex={3}`, `data-c={'x'}`, `tabindex={n}` for a number variable | `tabindex="3"` | No |
| `disabled={true}` / `disabled={false}` | `disabled` / omitted | No |
| `title={None::<&str>}` / `title={Some("x")}` | Omitted / `title="x"` | No for a static `Option`. Yes if the inner value is a signal. |
| `title={sig}` for `Signal<String>` | `title="current value"` | Yes |
| `disabled={sig}` for `Signal<bool>` | `disabled` if true, omitted if false | Yes |
| `title={sig}` for `Signal<T: Display>` (for example `Signal<i32>`) | `title="current value"` | Yes |
| `title={comp}` for `Computed<T>` | `title="current value"` | Yes |
| `title={move \|\| format!(..)}` | `title="current value"`, always present | Yes |
| `disabled={move \|\| cond}` | `disabled` if true, omitted if false | Yes |

Notes:

- `Signal<String>`, `Computed<String>`, `Signal<bool>`, and `Computed<bool>` keep the fast paths `AttrValue::Bound` and `AttrValue::BoundBool`.
- Other reactive text attributes use `AttrValue::Dynamic`. A closure returning `bool` uses `AttrValue::DynamicBool`.
- A static `bool` uses `AttrValue::StaticBool`.
- A closure attribute always renders, even when it returns an empty string.
- A static `Option` is read once, at build time. It is not a reactive binding.

```rust
use lumen::{render_to_string, view};

let who = "hi";
let owned = "own".to_string();

let v = view! { <div title="lit" data-who={who} data-owned={owned} disabled>"x"</div> };
assert_eq!(
    render_to_string(&v),
    r#"<div title="lit" data-who="hi" data-owned="own" disabled="">x</div>"#
);
```

```rust
use lumen::{render_to_string, view};

let n = 3i32;
let ch = 'x';

let v = view! { <div tabindex={n} data-ch={ch} hidden={true} data-off={false}>"x"</div> };
assert_eq!(
    render_to_string(&v),
    r#"<div tabindex="3" data-ch="x" hidden>x</div>"#
);
```

```rust
use lumen::{computed, render_to_string, signal, view};

let title = signal("hi".to_string());
let count = signal(2i32);
let doubled = computed(move || count.get() * 2);
let off = signal(false);

let v = view! {
    <button
        type="button"
        title={title}
        tabindex={count}
        data-double={doubled}
        data-label={move || format!("n={}", count.get())}
        disabled={off}
    >"x"</button>
};
assert_eq!(
    render_to_string(&v),
    r#"<button type="button" title="hi" tabindex="2" data-double="4" data-label="n=2">x</button>"#
);

count.set(3);
assert_eq!(
    render_to_string(&v),
    r#"<button type="button" title="hi" tabindex="3" data-double="6" data-label="n=3">x</button>"#
);
```

```rust
use lumen::{render_to_string, signal, view};

let off = signal(false);
let v = view! {
    <div hidden={move || off.get()} data-on={off}>"x"</div>
};
assert_eq!(render_to_string(&v), "<div>x</div>");

off.set(true);
assert_eq!(render_to_string(&v), "<div hidden data-on>x</div>");
```

```rust
use lumen::{render_to_string, view};

let v = view! { <div title={None::<&str>} data-x={Some("yes")}>"x"</div> };
assert_eq!(render_to_string(&v), r#"<div data-x="yes">x</div>"#);

let v = view! { <div title={Some("yes".to_string())}>"y"</div> };
assert_eq!(render_to_string(&v), r#"<div title="yes">y</div>"#);
```

The reactive sample above mixes the fast paths (`title={title}` for `Signal<String>`, `disabled={off}` for `Signal<bool>`) with the general forms (`tabindex={count}`, `data-double={doubled}`, the `format!` closure). Both render the same way.

## 4. Events

Eight events exist. Handlers take no argument or one `String`.

| Syntax | Builder method | Handler type | Called with |
| --- | --- | --- | --- |
| `on:mount={..}` | `on_mount` | `Fn()` | After the element is attached. Once. |
| `on:click={..}` | `on_click` (also `onclick`) | `Fn()` | Click. |
| `on:input={..}` | `on_input` (also `oninput`) | `Fn(String)` | The current input or textarea value. |
| `on:submit={..}` | `on_submit` (also `onsubmit`) | `Fn()` | Submit. The browser renderer prevents the default action first. |
| `on:change={..}` | `on_change` | `Fn(String)` | Change. For form controls, the current value. |
| `on:keydown={..}` | `on_keydown` | `Fn(String)` | The key. |
| `on:blur={..}` | `on_blur` | `Fn()` | Blur. |
| `on:focus={..}` | `on_focus` | `Fn()` | Focus. |

Handlers are stored on the `Element` in the `View` tree. A native test can take a handler from the tree and call it. That is the pattern in the sample.

```rust
use lumen::{render_to_string, signal, view, View};

let clicks = signal(0);
let text_in = signal(String::new());

let v = view! {
    <form on:submit={move || clicks.update(|n| *n += 1)}>
        <input on:input={move |s| text_in.set(s)} />
        <button type="button" on:click={move || clicks.update(|n| *n += 1)}>"Go"</button>
    </form>
};
assert_eq!(render_to_string(&v), r#"<form><input><button type="button">Go</button></form>"#);

let View::Element(form) = &v else { panic!("expected form") };
form.on_submit.as_ref().unwrap()();
assert_eq!(clicks.get_untracked(), 1);

let View::Element(input) = &form.children[0] else { panic!("expected input") };
input.on_input.as_ref().unwrap()("abc".to_string());
assert_eq!(text_in.get_untracked(), "abc");

let View::Element(btn) = &form.children[1] else { panic!("expected button") };
btn.on_click.as_ref().unwrap()();
assert_eq!(clicks.get_untracked(), 2);
```

## 5. Forms

### Two-way binding with `bind:`

`bind:value={sig}` writes the signal to the `value` attribute and writes each input event back to the signal.

`bind:checked={sig}` writes the signal to the `checked` attribute and the `checked` property, and toggles the signal on each `change` event.

Limits:

- `bind:value` takes `Signal<String>` only. A `Computed` is rejected by the type check.
- `bind:value` works on `<input>` and `<textarea>`. Not on `<select>` or other elements.
- `bind:checked` works on `<input type="checkbox">` only.
- `bind:value` on a `<textarea>` takes its content from the signal. Do not also write children.
- If the element also has `on:input` (or `on:change` for `bind:checked`), the signal is written first, then your handler runs with the same value.

```rust
use lumen::{render_to_string, signal, view, View};

let name = signal("Ada".to_string());
let seen = signal(String::new());

let v = view! {
    <input type="text" bind:value={name} on:input={move |s| seen.set(s.clone())} />
};
assert_eq!(render_to_string(&v), r#"<input type="text" value="Ada">"#);

let View::Element(inp) = &v else { panic!("expected input") };
inp.on_input.as_ref().unwrap()("Bob".to_string());
assert_eq!(name.get_untracked(), "Bob");
assert_eq!(seen.get_untracked(), "Bob");
```

```rust
use lumen::{render_to_string, signal, view, View};

let bio = signal("hi".to_string());
let agree = signal(true);

let v = view! {
    <div>
        <textarea bind:value={bio}></textarea>
        <input type="checkbox" bind:checked={agree} />
    </div>
};
assert_eq!(
    render_to_string(&v),
    "<div><textarea>\nhi</textarea><input type=\"checkbox\" checked></div>"
);

let View::Element(root) = &v else { panic!("expected div") };
let View::Element(box_el) = &root.children[1] else { panic!("expected input") };
box_el.on_change.as_ref().unwrap()(String::new());
assert!(!agree.get_untracked());
```

On `<textarea>`, SSR renders the `value` as text content, preceded by one newline. The HTML parser drops one leading newline in a textarea, so a value that starts with a newline survives.

### The long form

`bind:value` is sugar. This long form is equivalent for a text field, and it works without `bind:`.

```rust
use lumen::{render_to_string, signal, view, View};

let name = signal("Ada".to_string());

let v = view! {
    <input type="text" value={name} on:input={move |s| name.set(s)} />
};
assert_eq!(render_to_string(&v), r#"<input type="text" value="Ada">"#);

let View::Element(inp) = &v else { panic!("expected input") };
inp.on_input.as_ref().unwrap()("Bob".to_string());
assert_eq!(name.get_untracked(), "Bob");
assert_eq!(render_to_string(&v), r#"<input type="text" value="Bob">"#);
```

Use `bind:` when the field only needs the signal. Use the long form when you need to transform the value on the way in, or when you bind something other than a plain `<input>`.

A submit button is a handler, not a binding. In the browser the renderer calls `preventDefault()` before an `on:submit` handler runs, so a form submit does not reload the page.

## 6. Lists

Three list helpers. Pick by where the data lives.

| Helper | Data | When to use |
| --- | --- | --- |
| `for_each(items, key, render)` | `Signal<Vec<T>>`, `T: Clone` | The list changes at runtime and rows are plain values. Only new keys render. Removed rows dispose their subtree. Reorders move DOM nodes. |
| `keyed_list(rows, key, row)` | `Signal<Vec<Signal<T>>>` | Each row owns its own signal. Editing one row updates only that row. The list reconciler does not run. |
| `each(items, key, render)` | Any iterator, built once | A static list. Built once at view construction. No updates. |

Keys give a row its identity across renders. A key is never rendered. Keys must be unique within one list.

```rust
use lumen::{for_each, render_to_string, signal, view};

let items = signal(vec![1u64, 2]);

let v = view! {
    <ul>{for_each(items, |&x| x, |x| view! { <li>{x.to_string()}</li> })}</ul>
};
assert_eq!(render_to_string(&v), "<ul><li>1</li><li>2</li></ul>");

items.update(|v| v.push(3));
assert_eq!(render_to_string(&v), "<ul><li>1</li><li>2</li><li>3</li></ul>");
```

```rust
use lumen::{keyed_list, render_to_string, signal, view};

let rows = signal(vec![signal("First".to_string()), signal("Second".to_string())]);

let v = view! {
    <ul>{keyed_list(rows, |s| s.clone(), |row| view! { <li>{row}</li> })}</ul>
};
assert_eq!(render_to_string(&v), "<ul><li>First</li><li>Second</li></ul>");

rows.with_untracked(|list| list[0].set("Renamed".to_string()));
assert_eq!(render_to_string(&v), "<ul><li>Renamed</li><li>Second</li></ul>");
```

```rust
use lumen::{each, render_to_string, view};

let v = view! {
    <ul>{each(["a", "b"], |x| *x, |x| view! { <li>{x}</li> })}</ul>
};
assert_eq!(render_to_string(&v), "<ul><li>a</li><li>b</li></ul>");
```

## 7. Conditionals

| Helper | Condition | Use |
| --- | --- | --- |
| `show(cond, render)` | `Fn() -> bool` closure | Reactive. Mounts the branch when true, removes and disposes it when false. |
| `show_or(cond, when_true, when_false)` | `Fn() -> bool` closure | Reactive. Two branches, same disposal rules. |
| `when(cond, render)` | Plain `bool`, evaluated at build time | Static. Returns `Option<View>`. Use inside `view!` for a one-time choice. |

```rust
use lumen::{render_to_string, show, show_or, signal, view, when};

let logged_in = signal(false);

let v = view! {
    <div>
        {show(move || logged_in.get(), || view! { <span>"Welcome"</span> })}
        {show_or(
            move || logged_in.get(),
            || view! { <button>"Logout"</button> },
            || view! { <button>"Login"</button> },
        )}
        {when(true, || view! { <span>"always"</span> })}
    </div>
};
assert_eq!(
    render_to_string(&v),
    "<div><button>Login</button><span>always</span></div>"
);

logged_in.set(true);
assert_eq!(
    render_to_string(&v),
    "<div><span>Welcome</span><button>Logout</button><span>always</span></div>"
);
```

For a reactive branch, use `show` or `show_or`. For a build-time choice, use `when`.

## 8. Components

A component is a function that returns a `View`. Name it in PascalCase to use it as a tag.

- Props are positional arguments, in signature order.
- A literal prop is passed as a Rust value: `label="Neu"` passes `&str`.
- An expression prop is passed the same way: `title={name}` passes the value of `name`.
- Children become the last argument, as a `View`, when the tag has children.
- A self-closing tag without children passes no children argument. Its function signature has no `View` parameter.
- A path works: `<ui::Box flag>{child}</ui::Box>` calls `ui::Box(flag, child)` and converts the result with `.into()`.

```rust
use lumen::{render_to_string, view, View};

#[allow(non_snake_case)]
fn Badge(label: &str) -> View {
    view! { <span class="badge">{label}</span> }
}

#[allow(non_snake_case)]
fn Card(title: &str, children: View) -> View {
    view! { <section class="card"><h2>{title}</h2>{children}</section> }
}

let v = view! {
    <Card title="Hi">
        <Badge label="Neu" />
        <p>"Body"</p>
    </Card>
};
assert_eq!(
    render_to_string(&v),
    r#"<section class="card"><h2>Hi</h2><span class="badge">Neu</span><p>Body</p></section>"#
);
```

## 9. `class` and `style`

Four forms:

| You write | Meaning |
| --- | --- |
| `class="a"` | Static class. Several literals merge: `class="a" class="b"` renders `class="a b"`. |
| `class={expr}` | Reactive or computed class value. At most one per element. It merges after the literals: `class="a" class={expr}` renders the literals first, then the value. |
| `class:name={cond}` | Toggle one class. `cond` is `bool`, `Signal<bool>`, `Computed<bool>`, or `Fn() -> bool`. |
| `style:prop={value}` | One CSS property. `value` is a literal, `Signal<String>`, `Computed<String>`, or a closure returning `String`, `&'static str`, or a number. An empty string omits the property. |

A reactive `class={..}` replaces classes set by `class:` in the browser. See Pitfalls.

```rust
use lumen::{render_to_string, signal, view};

let active = signal(true);
let opacity = signal("0.8".to_string());

let v = view! {
    <div
        class="base"
        class:active={active}
        style:color="red"
        style:opacity={opacity}
    >"ok"</div>
};
assert_eq!(
    render_to_string(&v),
    r#"<div class="base active" style="color:red;opacity:0.8">ok</div>"#
);

active.set(false);
assert_eq!(
    render_to_string(&v),
    r#"<div class="base" style="color:red;opacity:0.8">ok</div>"#
);
```

```rust
use lumen::{render_to_string, signal, view};

let extra = signal("dyn".to_string());

let v = view! { <div class="base" class={extra}>"x"</div> };
assert_eq!(render_to_string(&v), r#"<div class="base dyn">x</div>"#);

extra.set("next".to_string());
assert_eq!(render_to_string(&v), r#"<div class="base next">x</div>"#);
```

In the builder, `.class(..)` and `.attr("class", ..)` merge into one `class` attribute — empty pieces add no spaces — so the builder never emits two.

```rust
use lumen::{el, render_to_string, view};

let v = el("p").class("lit").attr("class", "").class("b").build();
assert_eq!(render_to_string(&v), r#"<p class="lit b"></p>"#);

let v = view! { <p style:z-index={3} style:flex-grow={1.5}>"x"</p> };
assert_eq!(render_to_string(&v), r#"<p style="z-index:3;flex-grow:1.5">x</p>"#);
```

## 10. Builder and `lumen::html`

`view!` is the short form. The builder is plain Rust calls. Both build the same `View` tree.

`el("div")` starts a builder for any tag. `lumen::html::{div, span, ...}` has one function per HTML element. Each returns an `ElementBuilder` for that tag.

```rust
use lumen::{html, render_to_string, signal, view, View};

let name = signal("Ada".to_string());

let v: View = html::div()
    .class("wrap")
    .attr("title", name)
    .child(html::p().child("Hello").build())
    .build();
assert_eq!(
    render_to_string(&v),
    r#"<div class="wrap" title="Ada"><p>Hello</p></div>"#
);

let v2 = view! { <div class="wrap" title={name}><p>"Hello"</p></div> };
assert_eq!(render_to_string(&v2), render_to_string(&v));
```

A glob import works, but put `use lumen::html::*;` inside a function body. At the module level of a binary, `fn main` shadows `html::main`, and names like `link`, `option`, and `i` clash with locals.

```rust
use lumen::{html::*, render_to_string};

let v = div().class("wrap").child(p().child("Hello").build()).build();
assert_eq!(render_to_string(&v), r#"<div class="wrap"><p>Hello</p></div>"#);
```

What `.attr(name, value)` accepts:

| Value passed to `attr` | Variant |
| --- | --- |
| `&str`, `String` | `AttrValue::Static` |
| `Signal<String>`, `Computed<String>` | `AttrValue::Bound` |
| `Signal<bool>`, `Computed<bool>` | `AttrValue::BoundBool` |
| `bool` | `AttrValue::StaticBool` |
| `Option<A>` where `A` is accepted above | `A`'s variant, or omitted for `None` |
| Numbers (`i8`..`i128`, `u8`..`u128`, `usize`, `isize`, `f32`, `f64`), `char` | `AttrValue::Static` |
| `Signal<N>`, `Computed<N>` for a number type `N`, `Signal<&'static str>`, `Computed<&'static str>` | `AttrValue::Dynamic` |
| `Fn() -> R` where `R` is a text type with `AttrOutput` | `AttrValue::Dynamic` |
| `Fn() -> bool` | `AttrValue::DynamicBool` |

What `.attr` does not accept:

- `Signal<T>` or `Computed<T>` for an arbitrary user type `T: Display`. The builder has no blanket conversion for it. Use a closure: `.attr("title", move || sig.get().to_string())`, or use `view!`, which accepts it directly.
- A closure returning a user `Display` type, unless you opt in with `impl AttrOutput for MyType {}`. In `view!` no opt-in is needed. `AttrOutput` is re-exported as `lumen::AttrOutput`.

```rust
use lumen::{html, render_to_string, signal, View};

let count = signal(2i32);

let v: View = html::div()
    .attr("tabindex", 3)
    .attr("title", move || format!("n={}", count.get()))
    .attr("data-name", Some("x"))
    .attr("hidden", false)
    .child(html::strong().child("Hi").build())
    .build();
assert_eq!(
    render_to_string(&v),
    r#"<div tabindex="3" title="n=2" data-name="x"><strong>Hi</strong></div>"#
);
```

The builder equivalents of `bind:value` and `bind:checked` are `bind_value(sig)` and `bind_checked(sig)`.

```rust
use lumen::{html, render_to_string, signal, View};

let name = signal("Ada".to_string());

let field: View = html::input()
    .attr("type", "text")
    .bind_value(name)
    .build();
assert_eq!(render_to_string(&field), r#"<input type="text" value="Ada">"#);
```

`lumen::html` covers 110 elements: `a`, `abbr`, `address`, `area`, `article`, `aside`, `audio`, `b`, `base`, `bdi`, `bdo`, `blockquote`, `body`, `br`, `button`, `canvas`, `caption`, `cite`, `code`, `col`, `colgroup`, `data`, `datalist`, `dd`, `del`, `details`, `dfn`, `dialog`, `div`, `dl`, `dt`, `em`, `embed`, `fieldset`, `figcaption`, `figure`, `footer`, `form`, `h1` to `h6`, `head`, `header`, `hgroup`, `hr`, `html`, `i`, `iframe`, `img`, `input`, `ins`, `kbd`, `label`, `legend`, `li`, `link`, `main`, `map`, `mark`, `menu`, `meta`, `meter`, `nav`, `noscript`, `object`, `ol`, `optgroup`, `option`, `output`, `p`, `picture`, `pre`, `progress`, `q`, `rp`, `rt`, `ruby`, `s`, `samp`, `search`, `section`, `select`, `slot`, `small`, `source`, `span`, `strong`, `sub`, `summary`, `sup`, `table`, `tbody`, `td`, `template`, `textarea`, `tfoot`, `th`, `thead`, `time`, `title`, `tr`, `track`, `u`, `ul`, `var`, `video`, `wbr`.

Excluded: `script` and `style`. They are raw-text elements, and SSR escapes text children. `svg` and `math` are not HTML elements. Use `el("script")` or `el("svg")` for those tags. See Pitfalls.

## 11. Pitfalls

### Void elements: no children, self-close required

Void elements are `area`, `base`, `br`, `col`, `embed`, `hr`, `img`, `input`, `link`, `meta`, `source`, `track`, `wbr`. Write them self-closed: `<br />`, `<img src="a.png" />`. `<br></br>` also compiles. Content after it is an error.

```rust,compile_fail
use lumen::{render_to_string, view};

let v = view! { <br>"x"</br> };
assert_eq!(render_to_string(&v), "");
```

```text
void element `<br>` cannot have children: write `<br />` and move the content outside
```

```rust,compile_fail
use lumen::{render_to_string, view};

let v = view! { <div><img src="a.png"></div> };
assert_eq!(render_to_string(&v), "");
```

```text
void element `<img>` must be self-closed: end the tag with `/>`
```

### Duplicate attributes

An attribute name may appear once per element. `bind:value` counts as `value`, and `bind:checked` counts as `checked`. `class:` and `style:` names count with their prefix. The one exception is `class`: any number of literals plus at most one `class={expr}` merge into one attribute.

```rust,compile_fail
use lumen::{render_to_string, view};

let v = view! { <div id="a" id="b">"x"</div> };
assert_eq!(render_to_string(&v), "");
```

```text
duplicate attribute `id` on `<div>`
```

```rust,compile_fail
use lumen::{render_to_string, signal, view};

let a = signal("a".to_string());
let b = signal("b".to_string());
let v = view! { <p class={a} class={b}>"x"</p> };
assert_eq!(render_to_string(&v), "");
```

```text
duplicate `class={..}` on `<p>`: use one expression, or `class:name={cond}` per toggled class
```

### `bind:` on the wrong element or with the wrong type

```rust,compile_fail
use lumen::{render_to_string, signal, view};

let s = signal("x".to_string());
let v = view! { <section bind:value={s}>"x"</section> };
assert_eq!(render_to_string(&v), "");
```

```text
`bind:value` is only supported on `<input>` and `<textarea>`, not `<section>`
```

```rust,compile_fail
use lumen::{render_to_string, signal, view};

let s = signal(false);
let v = view! { <div bind:checked={s}>"x"</div> };
assert_eq!(render_to_string(&v), "");
```

```text
`bind:checked` is only supported on `<input type="checkbox">`, not `<div>`
```

```rust,compile_fail
use lumen::{render_to_string, signal, view};

let s = signal(3i32);
let v = view! { <input bind:value={s} /> };
assert_eq!(render_to_string(&v), "");
```

```text
error[E0308]: mismatched types: expected `Signal<String>`, found `Signal<i32>`
```

### Unsupported attribute type

Only the shapes in the attribute table convert. Anything else is a type error at the expression.

```rust,compile_fail
use lumen::{render_to_string, view};

let bytes: Vec<u8> = vec![1, 2];
let v = view! { <div title={bytes}>"x"</div> };
assert_eq!(render_to_string(&v), "");
```

```text
error[E0599]: the method `__lumen_into_attr` exists for reference `&&&&lumen_view::__AttrWrap<Vec<u8>>`, but its trait bounds were not satisfied: method cannot be called on `&&&&lumen_view::__AttrWrap<Vec<u8>>` due to unsatisfied trait bounds
```

### Reactive `Option` in an attribute

A closure returning `Option<..>` does not convert. There is no absent state for a reactive text attribute.

Workarounds, in order of preference:

1. Return a `String` from the closure, with `unwrap_or_default()` or a sentinel.
2. Use a static `Option`, read once at build time: `title={if show { Some("x") } else { None }}`.
3. Use `show` to add or remove a whole element, when the element itself is optional.

```rust,compile_fail
use lumen::{render_to_string, signal, view};

let opt = signal(None::<&'static str>);
let v = view! { <div title={move || opt.get()}>"x"</div> };
assert_eq!(render_to_string(&v), "");
```

```text
error[E0599]: the method `__lumen_into_attr` exists for reference `&&&&lumen_view::__AttrWrap<{closure@...}>`, but its trait bounds were not satisfied
```

The `{closure@...}` span is the closure's source location, so it differs per file. The error code and the method name do not.

The workaround is a closure that always returns text, plus a static `Option` where presence is a build-time choice.

```rust
use lumen::{render_to_string, signal, view};

let opt = signal(None::<&'static str>);

let v = view! { <div title={move || opt.get().unwrap_or("")}>"x"</div> };
assert_eq!(render_to_string(&v), r#"<div title="">x</div>"#);

opt.set(Some("hi"));
assert_eq!(render_to_string(&v), r#"<div title="hi">x</div>"#);

let v = view! { <div title={opt.get()}>"x"</div> };
assert_eq!(render_to_string(&v), r#"<div title="hi">x</div>"#);
```

### `aria-*` booleans need string values

Boolean attributes use presence semantics, including `aria-*`. `aria-hidden={true}` renders a bare `aria-hidden`, which assistive technology reads as unset. This is the same behaviour `aria-pressed={Signal<bool>}` has always had.

Write the string form instead.

```rust
use lumen::{render_to_string, signal, view};

let open = signal(true);

let v = view! { <div aria-hidden="true">"x"</div> };
assert_eq!(render_to_string(&v), r#"<div aria-hidden="true">x</div>"#);

let v = view! { <div aria-hidden={move || open.get().to_string()}>"x"</div> };
assert_eq!(render_to_string(&v), r#"<div aria-hidden="true">x</div>"#);

open.set(false);
assert_eq!(render_to_string(&v), r#"<div aria-hidden="false">x</div>"#);
```

### A reactive `class={..}` replaces `class:` toggles in the browser

SSR merges a reactive `class={..}` value with `class:` toggles into one attribute. The browser effect for a reactive `class={..}` writes the whole `class` attribute, so it overwrites the toggles that `class:name={cond}` set. Do not mix the two forms on one element. Use one reactive `class={..}` expression that computes the full class string, or use only `class:` toggles.

```rust
use lumen::{render_to_string, signal, view};

let extra = signal("dyn".to_string());
let active = signal(true);

let v = view! { <div class={extra} class:active={active}>"x"</div> };
assert_eq!(render_to_string(&v), r#"<div class="dyn active">x</div>"#);
```

### `<script>` and `<style>` text is escaped

SSR escapes every text child. `<script>` and `<style>` are raw-text elements: a browser does not decode entities inside them. Escaped code in a script will not run as written.

`lumen::html` has no `script` or `style` helper for this reason. `el("script")` still works as a tag, with the same escaping. Do not put raw JavaScript or CSS in text children of these elements.

```rust
use lumen::{el, render_to_string};

let v = el("script").child("if (a < b && c) { x = \"y\"; }").build();
assert_eq!(
    render_to_string(&v),
    r#"<script>if (a &lt; b &amp;&amp; c) { x = &quot;y&quot;; }</script>"#
);
```

### Reading a signal outside a closure is not reactive

`{n.get()}` reads once, when the view is built. `{n}` and `{move || n.get()}` bind. The first form is a snapshot. It looks reactive in SSR and goes stale in the browser.

```rust
use lumen::{render_to_string, signal, view};

let n = signal(1);

let snapshot = view! { <p>{n.get().to_string()}</p> };
assert_eq!(render_to_string(&snapshot), "<p>1</p>");

n.set(2);
assert_eq!(render_to_string(&snapshot), "<p>1</p>");

let bound = view! { <p>{move || n.get()}</p> };
assert_eq!(render_to_string(&bound), "<p>2</p>");
```

## 12. Recipes

### Controlled text field with a validation message

`bind:value` owns the field. A `Computed` owns the validity. `show_or` renders exactly one branch.

```rust
use lumen::{computed, render_to_string, show_or, signal, view};

let name = signal(String::new());
let valid = computed(move || !name.get().trim().is_empty());

let v = view! {
    <form on:submit={move || {}}>
        <label>"Name"
            <input type="text" bind:value={name} />
        </label>
        {show_or(
            move || !valid.get(),
            || view! { <p role="alert">"Name is required"</p> },
            || view! { <p>"OK"</p> },
        )}
        <button type="submit">"Save"</button>
    </form>
};
assert_eq!(
    render_to_string(&v),
    r#"<form><label>Name<input type="text" value=""></label><p role="alert">Name is required</p><button type="submit">Save</button></form>"#
);

name.set("Ada".to_string());
assert_eq!(
    render_to_string(&v),
    r#"<form><label>Name<input type="text" value="Ada"></label><p>OK</p><button type="submit">Save</button></form>"#
);
```

### Todo list with add and remove

The list is one `Signal<Vec<(u64, String)>>`. `for_each` keys rows by id. The add and remove handlers only mutate the signal. Row identity and per-row effects are preserved across changes.

```rust
use lumen::{for_each, render_to_string, signal, view};

let draft = signal(String::new());
let todos = signal(vec![(1u64, "Write docs".to_string())]);

let v = view! {
    <div>
        <input type="text" bind:value={draft} />
        <button
            type="button"
            on:click={move || {
                let text = draft.get_untracked();
                if !text.is_empty() {
                    let id = todos.with_untracked(|t| t.iter().map(|(id, _)| *id).max().unwrap_or(0) + 1);
                    todos.update(|t| t.push((id, text)));
                    draft.set(String::new());
                }
            }}
        >"Add"</button>
        <ul>
            {for_each(todos, |t| t.0, move |t| {
                let id = t.0;
                view! {
                    <li>
                        {t.1}
                        <button
                            type="button"
                            on:click={move || todos.update(|list| list.retain(|(i, _)| *i != id))}
                        >"Remove"</button>
                    </li>
                }
            })}
        </ul>
    </div>
};
assert_eq!(
    render_to_string(&v),
    r#"<div><input type="text" value=""><button type="button">Add</button><ul><li>Write docs<button type="button">Remove</button></li></ul></div>"#
);

todos.update(|t| t.retain(|(id, _)| *id != 1));
assert_eq!(
    render_to_string(&v),
    r#"<div><input type="text" value=""><button type="button">Add</button><ul></ul></div>"#
);
```

### Tab bar with `class:active`

One signal holds the active tab. Each button toggles its own class with a closure.

```rust
use lumen::{render_to_string, signal, view};

let tab = signal("Home");

let v = view! {
    <nav>
        <button type="button" class:active={move || tab.get() == "Home"} on:click={move || tab.set("Home")}>"Home"</button>
        <button type="button" class:active={move || tab.get() == "Settings"} on:click={move || tab.set("Settings")}>"Settings"</button>
    </nav>
};
assert_eq!(
    render_to_string(&v),
    r#"<nav><button type="button" class="active">Home</button><button type="button">Settings</button></nav>"#
);

tab.set("Settings");
assert_eq!(
    render_to_string(&v),
    r#"<nav><button type="button">Home</button><button type="button" class="active">Settings</button></nav>"#
);
```

### Disabled submit button until valid

`disabled` follows the same validity signal as the validation message. The button cannot be submitted by mouse or keyboard while the field is empty.

```rust
use lumen::{computed, render_to_string, signal, view};

let name = signal(String::new());
let empty = computed(move || name.get().trim().is_empty());

let v = view! {
    <button type="submit" disabled={move || empty.get()}>"Save"</button>
};
assert_eq!(
    render_to_string(&v),
    r#"<button type="submit" disabled>Save</button>"#
);

name.set("Ada".to_string());
assert_eq!(render_to_string(&v), r#"<button type="submit">Save</button>"#);
```
