//! A form with two-way bindings, a select, a checkbox, a range input and
//! validation that updates as you type.

use crate::islands::app;
use lumivy::{computed, signal, view, View};

fn name_problem(name: &str) -> Option<&'static str> {
    if name.trim().is_empty() {
        Some("Enter a project name.")
    } else if name.len() > 24 {
        Some("Use 24 characters or fewer.")
    } else if !name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        Some("Use lowercase letters, digits and hyphens.")
    } else {
        None
    }
}

pub fn demo() -> View {
    let name = signal(String::from("launch-site"));
    let mode = signal(String::from("ssr"));
    let hydrate = signal(true);
    let budget = signal(String::from("120"));

    let problem = computed(move || name.with(|n| name_problem(n)));
    let can_hydrate = computed(move || mode.get() != "spa");
    let json = computed(move || {
        format!(
            "{{\n  \"name\": \"{}\",\n  \"rendering\": \"{}\",\n  \"hydrate\": {},\n  \"budget_kb\": {}\n}}",
            name.get().replace('"', "\\\""),
            mode.get(),
            hydrate.get() && can_hydrate.get(),
            budget.get()
        )
    });

    let save = move || match problem.get_untracked() {
        None => app().toast("Settings saved"),
        Some(msg) => app().toast(msg),
    };

    view! {
        <div class="settings">
            <form class="form" on:submit={save} novalidate>
                <div class="field">
                    <label for="set-name">"Project name"</label>
                    <input id="set-name" type="text" autocomplete="off" spellcheck="false" bind:value={name}
                        aria-invalid={move || if problem.get().is_some() { "true" } else { "false" }}
                        aria-describedby="set-name-msg" />
                    <p id="set-name-msg" class="field-msg" class:error={move || problem.get().is_some()}>
                        {move || problem.get().unwrap_or("Lowercase letters, digits and hyphens.")}
                    </p>
                </div>
                <div class="field">
                    <label for="set-mode">"Rendering"</label>
                    <select id="set-mode" bind:value={mode}>
                        <option value="static">"Static pages"</option>
                        <option value="ssr">"Server rendering with hydration"</option>
                        <option value="spa">"Single-page app"</option>
                    </select>
                </div>
                <div class="field check">
                    <input id="set-hydrate" type="checkbox" bind:checked={hydrate}
                        disabled={move || !can_hydrate.get()} />
                    <label for="set-hydrate">"Hydrate interactive parts"</label>
                </div>
                <div class="field">
                    <label for="set-budget">"Bundle budget: " <output for="set-budget">{budget} " KB"</output></label>
                    <input id="set-budget" type="range" min="40" max="400" step="10" bind:value={budget} />
                </div>
                <button type="submit" class="btn" disabled={move || problem.get().is_some()}>"Save settings"</button>
            </form>
            <figure class="settings-state">
                <figcaption>"Signals, live"</figcaption>
                <pre><code>{json}</code></pre>
            </figure>
        </div>
    }
}
