//! Browser DOM performance benchmark (`js-framework-benchmark` operations)
//! built on top of `lumen::for_each`, `lumen::batch`, and LIS keyed list reconciliation.

#[cfg(any(target_arch = "wasm32", test))]
use lumen::Scope;
use lumen::{for_each, signal, view, Signal, View};
use std::cell::Cell;
use std::rc::Rc;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

const ADJECTIVES: &[&str] = &[
    "pretty",
    "large",
    "big",
    "small",
    "tall",
    "short",
    "long",
    "handsome",
    "plain",
    "quaint",
    "clean",
    "elegant",
    "easy",
    "angry",
    "crazy",
    "helpful",
    "mushy",
    "odd",
    "unsightly",
    "adorable",
    "important",
    "inexpensive",
    "cheap",
    "expensive",
    "fancy",
];

const COLOURS: &[&str] = &[
    "red", "yellow", "blue", "green", "pink", "brown", "purple", "brown", "white", "black",
    "orange",
];

const NOUNS: &[&str] = &[
    "table", "chair", "house", "bbq", "desk", "car", "pony", "cookie", "sandwich", "burger",
    "pizza", "mouse", "keyboard",
];

#[derive(Clone)]
pub struct BenchRow {
    pub id: u64,
    pub label: Signal<String>,
    pub selected: Signal<bool>,
}

fn next_rand(seed: &mut u64, max: usize) -> usize {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    ((*seed >> 33) as usize) % max
}

fn make_rows(next_id: &mut u64, seed: &mut u64, count: usize) -> Vec<BenchRow> {
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let id = *next_id;
        *next_id += 1;
        let adj = ADJECTIVES[next_rand(seed, ADJECTIVES.len())];
        let col = COLOURS[next_rand(seed, COLOURS.len())];
        let noun = NOUNS[next_rand(seed, NOUNS.len())];
        let mut text = String::with_capacity(adj.len() + col.len() + noun.len() + 2);
        text.push_str(adj);
        text.push(' ');
        text.push_str(col);
        text.push(' ');
        text.push_str(noun);
        out.push(BenchRow {
            id,
            label: signal(text),
            selected: signal(false),
        });
    }
    out
}

type SelectedCell = Rc<Cell<Option<(u64, Signal<bool>)>>>;

#[derive(Clone)]
pub struct BenchController {
    pub rows: Signal<Vec<BenchRow>>,
    selected: SelectedCell,
    next_id: Rc<Cell<u64>>,
    seed: Rc<Cell<u64>>,
}

impl BenchController {
    pub fn run(&self, count: usize) {
        self.clear_selection();
        let mut id = self.next_id.get();
        let mut seed = self.seed.get();
        let new_rows = make_rows(&mut id, &mut seed, count);
        self.next_id.set(id);
        self.seed.set(seed);
        self.rows.set_always(new_rows);
    }

    pub fn append(&self, count: usize) {
        let mut id = self.next_id.get();
        let mut seed = self.seed.get();
        let extra = make_rows(&mut id, &mut seed, count);
        self.next_id.set(id);
        self.seed.set(seed);
        self.rows.update(|list| list.extend(extra));
    }

    pub fn update_every_10th(&self) {
        self.rows.with_untracked(|list| {
            lumen::batch(|| {
                for row in list.iter().step_by(10) {
                    row.label.update(|s| s.push_str(" !!!"));
                }
            });
        });
    }

    pub fn swap_rows(&self) {
        self.rows.update(|list| {
            if list.len() > 998 {
                list.swap(1, 998);
            }
        });
    }

    pub fn clear(&self) {
        self.clear_selection();
        self.rows.set_always(Vec::new());
    }

    pub fn select(&self, id: u64, sig: Signal<bool>) {
        if let Some((prev_id, prev_sig)) = self.selected.get() {
            if prev_id == id {
                return;
            }
            prev_sig.set(false);
        }
        sig.set(true);
        self.selected.set(Some((id, sig)));
    }

    pub fn remove(&self, id: u64) {
        if let Some((sel_id, _)) = self.selected.get() {
            if sel_id == id {
                self.selected.set(None);
            }
        }
        self.rows.update(|list| list.retain(|r| r.id != id));
    }

    fn clear_selection(&self) {
        if let Some((_, prev)) = self.selected.take() {
            prev.set(false);
        }
    }
}

/// Build the benchmark application `View` and return `(View, BenchController)`.
/// Must run inside an active [`Scope`].
pub fn build_bench_app() -> (View, BenchController) {
    let rows = signal(Vec::<BenchRow>::new());
    let ctrl = BenchController {
        rows,
        selected: Rc::new(Cell::new(None)),
        next_id: Rc::new(Cell::new(1)),
        seed: Rc::new(Cell::new(0x1234_5678_9ABC_DEF0)),
    };

    let c_run = ctrl.clone();
    let c_lots = ctrl.clone();
    let c_add = ctrl.clone();
    let c_upd = ctrl.clone();
    let c_clear = ctrl.clone();
    let c_swap = ctrl.clone();
    let c_row = ctrl.clone();

    let view = view! {
        <main class="container">
            <header class="jumbotron">
                <h1>"Lumen DOM Benchmark"</h1>
                <div class="controls">
                    <button id="run" type="button" on:click={move || c_run.run(1000)}>"Create 1,000 rows"</button>
                    <button id="runlots" type="button" on:click={move || c_lots.run(10000)}>"Create 10,000 rows"</button>
                    <button id="add" type="button" on:click={move || c_add.append(1000)}>"Append 1,000 rows"</button>
                    <button id="update" type="button" on:click={move || c_upd.update_every_10th()}>"Update every 10th row"</button>
                    <button id="clear" type="button" on:click={move || c_clear.clear()}>"Clear"</button>
                    <button id="swaprows" type="button" on:click={move || c_swap.swap_rows()}>"Swap Rows"</button>
                </div>
                <p id="row-count">{move || format!("Rows: {}", rows.with(Vec::len))}</p>
            </header>

            <table class="table">
                <tbody id="tbody">
                    {for_each(rows, |r| r.id, move |row| {
                        let c_sel = c_row.clone();
                        let c_del = c_row.clone();
                        let id = row.id;
                        let sel_sig = row.selected;
                        view! {
                            <tr class:selected={row.selected}>
                                <td class="col-id">{id.to_string()}</td>
                                <td class="col-lbl">
                                    <button type="button" class="lbl" on:click={move || c_sel.select(id, sel_sig)}>
                                        {row.label}
                                    </button>
                                </td>
                                <td class="col-del">
                                    <button type="button" class="del" on:click={move || c_del.remove(id)}>"x"</button>
                                </td>
                            </tr>
                        }
                    })}
                </tbody>
            </table>
        </main>
    };

    (view, ctrl)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn start() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(doc) = window.document() else {
        return;
    };
    let Some(app) = doc.get_element_by_id("app") else {
        return;
    };
    let scope = Scope::new();
    let (view, _) = scope.run(build_bench_app);
    let mount = scope.run(|| lumen::mount(&view, &app));
    std::mem::forget(mount);
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen::render_to_string;

    #[test]
    fn bench_controller_operations_preserve_invariants() {
        let scope = Scope::new();
        let (view, ctrl) = scope.run(build_bench_app);

        ctrl.run(1000);
        assert_eq!(ctrl.rows.with_untracked(Vec::len), 1000);

        let first_before = ctrl.rows.with_untracked(|r| r[1].id);
        let swap_before = ctrl.rows.with_untracked(|r| r[998].id);
        ctrl.swap_rows();
        assert_eq!(ctrl.rows.with_untracked(|r| r[1].id), swap_before);
        assert_eq!(ctrl.rows.with_untracked(|r| r[998].id), first_before);

        ctrl.update_every_10th();
        assert!(ctrl
            .rows
            .with_untracked(|r| r[0].label.get_untracked().ends_with(" !!!")));
        assert!(!ctrl
            .rows
            .with_untracked(|r| r[1].label.get_untracked().ends_with(" !!!")));

        let row0_id = ctrl.rows.with_untracked(|r| r[0].id);
        let row0_sel = ctrl.rows.with_untracked(|r| r[0].selected);
        let row5_id = ctrl.rows.with_untracked(|r| r[5].id);
        let row5_sel = ctrl.rows.with_untracked(|r| r[5].selected);
        ctrl.select(row0_id, row0_sel);
        assert!(row0_sel.get_untracked());
        ctrl.select(row5_id, row5_sel);
        assert!(!row0_sel.get_untracked());
        assert!(row5_sel.get_untracked());

        ctrl.remove(row5_id);
        assert_eq!(ctrl.rows.with_untracked(Vec::len), 999);

        let html = render_to_string(&view);
        assert!(html.contains("Rows: 999"));

        ctrl.clear();
        assert_eq!(ctrl.rows.with_untracked(Vec::len), 0);
        scope.dispose();
    }
}
