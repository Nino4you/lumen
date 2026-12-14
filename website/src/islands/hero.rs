//! The start page demo: a small cart next to its DOM tree. Each bound
//! node counts how often its effect wrote to the DOM, and the tree lights
//! up exactly those nodes.

use super::Props;
use crate::content::Text;
use lumivy::{computed, signal, untrack, view, Signal, View};
use std::cell::Cell;

const PRICE_CENTS: u32 = 1250;
const MAX_ITEMS: u32 = 99;

fn money(t: &Text, cents: u32) -> String {
    format!(
        "{}{}{}{:02}{}",
        t.money_prefix,
        cents / 100,
        t.decimal,
        cents % 100,
        t.money_suffix
    )
}

/// Counts a write, except the first run (server render or hydration),
/// which writes nothing new.
fn bump(counter: Signal<u32>, first: &Cell<bool>) {
    if first.replace(false) {
        return;
    }
    untrack(|| counter.update(|n| *n += 1));
}

// Parity classes restart the CSS animation on every write.
fn flash_a(n: Signal<u32>) -> impl Fn() -> bool {
    move || n.get() % 2 == 1
}

fn flash_b(n: Signal<u32>) -> impl Fn() -> bool {
    move || n.get() > 0 && n.get().is_multiple_of(2)
}

const ROW_Y: [u32; 8] = [30, 62, 94, 126, 158, 190, 222, 254];
const TREE_X: u32 = 196;

fn row_x(depth: u32) -> u32 {
    TREE_X + depth * 20
}

/// One tree row: optional flash background, tag, text, live value.
fn row(i: usize, depth: u32, tag: &'static str, text: View, writes: Option<Signal<u32>>) -> View {
    let y = ROW_Y[i];
    let x = row_x(depth);
    let bg = match writes {
        Some(n) => view! {
            <rect class="row-bg" x={x - 8} y={y - 14} width={500 - x} height="26" rx="6"
                class:flash-a={flash_a(n)} class:flash-b={flash_b(n)}></rect>
        },
        None => View::Empty,
    };
    let count = match writes {
        Some(n) => view! {
            <text class="row-count" x="506" y={y + 4} text-anchor="end">
                {move || match n.get() { 0 => String::new(), k => format!("\u{d7}{k}") }}
            </text>
        },
        None => View::Empty,
    };
    view! {
        <g class="row">
            {bg}
            <text class="row-code" x={x} y={y + 4}>
                <tspan class="row-tag">{tag}</tspan>
                {text}
            </text>
            {count}
        </g>
    }
}

fn wire(d: &'static str, writes: Signal<u32>) -> View {
    view! {
        <path class="wire" d={d} class:pulse-a={flash_a(writes)} class:pulse-b={flash_b(writes)}></path>
    }
}

fn chip(
    y: u32,
    kind: &'static str,
    name: &'static str,
    value: impl Fn() -> String + 'static,
    writes: Signal<u32>,
) -> View {
    let class = if kind == "signal" {
        "chip signal"
    } else {
        "chip computed"
    };
    view! {
        <g class={class}>
            <rect class="chip-bg" x="30" y={y - 13} width="124" height="26" rx="13"
                class:flash-a={flash_a(writes)} class:flash-b={flash_b(writes)}></rect>
            <text class="chip-name" x="44" y={y + 4}>{name}</text>
            <text class="chip-value" x="142" y={y + 4} text-anchor="end">{value}</text>
        </g>
    }
}

pub fn hero(props: &Props) -> View {
    let t: &'static Text = props.lang.text();
    let items = signal(2u32);
    let total = computed(move || items.get() * PRICE_CENTS);
    let empty = computed(move || items.get() == 0);

    // How often each effect wrote to the cart's DOM.
    let w_items = signal(0u32);
    let w_total = signal(0u32);
    let w_button = signal(0u32);
    // Recomputations of the derived values, for the wires.
    let r_items = signal(0u32);
    let r_total = signal(0u32);
    let r_empty = signal(0u32);
    let writes = computed(move || w_items.get() + w_total.get() + w_button.get());

    let f_items = Cell::new(true);
    let f_total = Cell::new(true);
    let f_button = Cell::new(true);
    let items_text = move || {
        bump(w_items, &f_items);
        items.get().to_string()
    };
    let total_text = move || {
        bump(w_total, &f_total);
        money(t, total.get())
    };
    let disabled = move || {
        bump(w_button, &f_button);
        empty.get()
    };

    let add = move || {
        if items.get_untracked() < MAX_ITEMS {
            r_items.update(|n| *n += 1);
            if items.get_untracked() == 0 {
                r_empty.update(|n| *n += 1);
            }
            r_total.update(|n| *n += 1);
            items.update(|n| *n += 1);
        }
    };
    let remove = move || {
        if items.get_untracked() > 0 {
            r_items.update(|n| *n += 1);
            if items.get_untracked() == 1 {
                r_empty.update(|n| *n += 1);
            }
            r_total.update(|n| *n += 1);
            items.update(|n| *n -= 1);
        }
    };

    let label_items = format!("\"{}: \"", t.cart_items);
    let label_total = format!("\"{}: \"", t.cart_total);
    let label_cart = format!("\"{}\"", t.cart_title);
    let label_add = format!("\"{}\"", t.add);

    let tree = view! {
        <svg class="tree" viewBox="0 0 520 280" role="img" aria-label={t.tree_label}>
            {wire("M154 126H216", r_items)}
            {wire("M154 190H216", r_total)}
            {wire("M154 222H196", r_empty)}
            {wire("M30 126H16V190H30", r_total)}
            {wire("M16 190V222H30", r_items)}
            {chip(126, "signal", "items", move || items.get().to_string(), r_items)}
            {chip(190, "computed", "total", move || money(t, total.get()), r_total)}
            {chip(222, "computed", "empty", move || empty.get().to_string(), r_empty)}
            {row(0, 0, "<section>", View::Empty, None)}
            {row(1, 1, "<h3> ", view! { <tspan class="row-text">{label_cart}</tspan> }, None)}
            {row(2, 1, "<p> ", view! { <tspan class="row-text">{label_items}</tspan> }, None)}
            {row(3, 2, "<b> ", view! { <tspan class="row-live">{move || format!("\"{}\"", items.get())}</tspan> }, Some(w_items))}
            {row(4, 1, "<p> ", view! { <tspan class="row-text">{label_total}</tspan> }, None)}
            {row(5, 2, "<b> ", view! { <tspan class="row-live">{move || format!("\"{}\"", money(t, total.get()))}</tspan> }, Some(w_total))}
            {row(6, 1, "<button ", view! { <tspan class="row-live">{move || format!("disabled={}", empty.get())}</tspan><tspan class="row-tag">">"</tspan> }, Some(w_button))}
            {row(7, 1, "<button> ", view! { <tspan class="row-text">{label_add}</tspan> }, None)}
        </svg>
    };

    view! {
        <div class="hero-demo">
            <section class="cart" aria-label={t.cart_title}>
                <h3>{t.cart_title}</h3>
                <p>{t.cart_items}": "<b>{items_text}</b></p>
                <p>{t.cart_total}": "<b>{total_text}</b></p>
                <div class="cart-actions">
                    <button type="button" class="btn quiet" disabled={disabled} on:click={remove}>{t.remove}</button>
                    <button type="button" class="btn" on:click={add}>{t.add}</button>
                </div>
            </section>
            <div class="tree-wrap">{tree}</div>
            <dl class="cart-stats">
                <div><dt>{t.writes}</dt><dd class="live">{move || writes.get().to_string()}</dd></div>
                <div><dt>{t.runs}</dt><dd>"1"</dd></div>
            </dl>
            <p class="hero-demo-caption">{t.demo_caption}</p>
        </div>
    }
}
