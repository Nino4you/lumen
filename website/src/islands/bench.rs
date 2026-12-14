//! The keyed-list benchmark from `examples/dom-bench`, run in the visitor's
//! browser. Times are the synchronous script time of each operation.

use crate::platform;
use lumivy::{batch, current_scope, for_each, fragment, signal, view, Scope, Signal, View};
use std::cell::Cell;
use std::rc::Rc;

const ADJECTIVES: [&str; 12] = [
    "pretty", "large", "big", "small", "tall", "short", "long", "handsome", "plain", "quaint",
    "clean", "elegant",
];
const COLOURS: [&str; 11] = [
    "red", "yellow", "blue", "green", "pink", "brown", "purple", "white", "black", "orange", "grey",
];
const NOUNS: [&str; 12] = [
    "table", "chair", "house", "bbq", "desk", "car", "pony", "cookie", "sandwich", "burger",
    "pizza", "mouse",
];

#[derive(Clone)]
struct Row {
    id: u32,
    label: Signal<String>,
    selected: Signal<bool>,
}

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Create1k,
    Create10k,
    Append1k,
    Update10th,
    Swap,
    Select,
    Clear,
}

const OPS: [(Op, &str); 7] = [
    (Op::Create1k, "Create 1,000 rows"),
    (Op::Create10k, "Create 10,000 rows"),
    (Op::Append1k, "Append 1,000 rows"),
    (Op::Update10th, "Update every 10th row"),
    (Op::Swap, "Swap two rows"),
    (Op::Select, "Select a row"),
    (Op::Clear, "Clear"),
];

#[derive(Clone, Copy, PartialEq, Default)]
struct Stat {
    last: f64,
    best: f64,
    runs: u32,
}

struct Bench {
    rows: Signal<Vec<Row>>,
    selected: Cell<Option<Signal<bool>>>,
    next_id: Cell<u32>,
    seed: Cell<u64>,
    owner: Option<Scope>,
    /// Scope owning the current rows' signals; disposed when they go.
    data: Cell<Option<Scope>>,
}

impl Bench {
    fn rand(&self, n: usize) -> usize {
        let s = self
            .seed
            .get()
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.seed.set(s);
        ((s >> 33) as usize) % n
    }

    fn make(&self, count: usize, scope: Scope) -> Vec<Row> {
        scope.run(|| {
            (0..count)
                .map(|_| {
                    let id = self.next_id.get();
                    self.next_id.set(id + 1);
                    let label = format!(
                        "{} {} {}",
                        ADJECTIVES[self.rand(ADJECTIVES.len())],
                        COLOURS[self.rand(COLOURS.len())],
                        NOUNS[self.rand(NOUNS.len())]
                    );
                    Row {
                        id,
                        label: signal(label),
                        selected: signal(false),
                    }
                })
                .collect()
        })
    }

    fn fresh_scope(&self) -> Scope {
        match self.owner {
            Some(o) => o.child(),
            None => Scope::new(),
        }
    }

    fn replace(&self, rows: Vec<Row>, scope: Option<Scope>) {
        self.selected.set(None);
        self.rows.set_always(rows);
        if let Some(old) = self.data.replace(scope) {
            old.dispose();
        }
    }

    fn run(&self, op: Op) {
        match op {
            Op::Create1k | Op::Create10k => {
                let n = if op == Op::Create1k { 1_000 } else { 10_000 };
                let scope = self.fresh_scope();
                let rows = self.make(n, scope);
                self.replace(rows, Some(scope));
            }
            Op::Append1k => {
                let scope = match self.data.get() {
                    Some(s) => s,
                    None => {
                        let s = self.fresh_scope();
                        self.data.set(Some(s));
                        s
                    }
                };
                let extra = self.make(1_000, scope);
                self.rows.update(|l| l.extend(extra));
            }
            Op::Update10th => self.rows.with_untracked(|l| {
                batch(|| {
                    for r in l.iter().step_by(10) {
                        r.label.update(|s| s.push_str(" !!!"));
                    }
                })
            }),
            Op::Swap => self.rows.update(|l| {
                if l.len() > 998 {
                    l.swap(1, 998);
                }
            }),
            Op::Select => {
                let pick = self
                    .rows
                    .with_untracked(|l| (!l.is_empty()).then(|| l[self.rand(l.len())].selected));
                if let Some(sig) = pick {
                    if let Some(prev) = self.selected.replace(Some(sig)) {
                        prev.set(false);
                    }
                    sig.set(true);
                }
            }
            Op::Clear => self.replace(Vec::new(), None),
        }
    }
}

/// Milliseconds with one decimal, using integer formatting only.
fn ms(v: f64) -> String {
    let t = (v * 10.0 + 0.5).floor().max(0.0) as u64;
    format!("{}.{} ms", t / 10, t % 10)
}

pub fn bench() -> View {
    let rows = signal(Vec::<Row>::new());
    let bench = Rc::new(Bench {
        rows,
        selected: Cell::new(None),
        next_id: Cell::new(1),
        seed: Cell::new(0x1234_5678_9ABC_DEF0),
        owner: current_scope(),
        data: Cell::new(None),
    });
    let stats: Vec<Signal<Stat>> = OPS.iter().map(|_| signal(Stat::default())).collect();
    let busy = signal(false);

    let buttons = fragment(OPS.iter().enumerate().map(|(i, (op, label))| {
        let bench = bench.clone();
        let stat = stats[i];
        let op = *op;
        let go = move || {
            busy.set(true);
            let start = platform::now_ms();
            bench.run(op);
            let took = platform::now_ms() - start;
            stat.update(|s| {
                s.last = took;
                s.best = if s.runs == 0 { took } else { s.best.min(took) };
                s.runs += 1;
            });
            busy.set(false);
        };
        view! { <button type="button" class="btn quiet" on:click={go}>{*label}</button> }
    }));

    let results = fragment(OPS.iter().enumerate().map(|(i, (_, label))| {
        let stat = stats[i];
        view! {
            <tr>
                <th scope="row">{*label}</th>
                <td class="num live">{move || { let s = stat.get(); if s.runs == 0 { "\u{2013}".to_string() } else { ms(s.last) } }}</td>
                <td class="num">{move || { let s = stat.get(); if s.runs == 0 { "\u{2013}".to_string() } else { ms(s.best) } }}</td>
                <td class="num">{move || stat.get().runs.to_string()}</td>
            </tr>
        }
    }));

    view! {
        <div class="bench" aria-busy={move || if busy.get() { "true" } else { "false" }}>
            <div class="bench-controls">{buttons}</div>
            <table class="bench-results">
                <caption>"Script time in this browser, per operation"</caption>
                <thead>
                    <tr><th scope="col">"Operation"</th><th scope="col" class="num">"Last"</th><th scope="col" class="num">"Best"</th><th scope="col" class="num">"Runs"</th></tr>
                </thead>
                <tbody>{results}</tbody>
            </table>
            <p class="bench-count">{move || format!("{} rows in the table below", rows.with(Vec::len))}</p>
            <div class="bench-rows" tabindex="0" aria-label="Benchmark rows">
                <table>
                    <tbody>
                        {for_each(rows, |r| r.id, |r| view! {
                            <tr class:selected={r.selected}>
                                <td class="num">{r.id.to_string()}</td>
                                <td>{r.label}</td>
                            </tr>
                        })}
                    </tbody>
                </table>
            </div>
        </div>
    }
}
