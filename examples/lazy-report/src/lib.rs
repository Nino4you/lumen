//! Code splitting demo. `report` is a `#[lazy]` function: with
//! `lumivy build --release --split` its code lives in `chunks/report.wasm`
//! and loads on the first click. Every other build calls it directly.

use lumivy::{lazy, signal, spawn_local, view, View};

/// Summary statistics, formatted. Only the report needs this code.
#[lazy]
pub fn report(rows: Vec<f64>) -> String {
    if rows.is_empty() {
        return String::from("keine Daten");
    }
    let mut sorted = rows;
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len() as f64;
    let mean = sorted.iter().sum::<f64>() / n;
    let var = sorted.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / n;
    let median = if sorted.len() % 2 == 0 {
        (sorted[sorted.len() / 2 - 1] + sorted[sorted.len() / 2]) / 2.0
    } else {
        sorted[sorted.len() / 2]
    };
    format!(
        "n={} mean={mean:.3} median={median:.3} sd={:.3} min={} max={}",
        sorted.len(),
        var.sqrt(),
        sorted[0],
        sorted[sorted.len() - 1]
    )
}

pub fn app() -> View {
    let out = signal(String::from("noch nicht geladen"));
    let load = move || {
        let _ = spawn_local(async move {
            out.set(report(vec![3.0, 1.5, 9.25, 4.0]).await);
        });
    };
    view! {
        <main>
            <h1>"Lazy-Bericht"</h1>
            <button id="load" type="button" on:click={load}>"Bericht laden"</button>
            <p id="report">{out}</p>
        </main>
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    lumivy::mount_app("app", app)
        .unwrap_or_else(|message| wasm_bindgen::throw_str(&message))
        .forget();
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumivy::task::block_on;

    #[test]
    fn report_summarizes_rows() {
        assert_eq!(
            block_on(report(vec![3.0, 1.5, 9.25, 4.0])),
            "n=4 mean=4.438 median=3.500 sd=2.917 min=1.5 max=9.25"
        );
        assert_eq!(block_on(report(Vec::new())), "keine Daten");
    }

    #[test]
    fn button_loads_the_report() {
        let ui = lumivy::testing::mount(&app());
        ui.click("load").unwrap();
        lumivy::task::run_until_stalled();
        assert!(ui.html().contains("n=4 mean=4.438"), "{}", ui.html());
    }
}
