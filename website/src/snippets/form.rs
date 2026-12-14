use lumivy::{computed, signal, view, View};

pub fn signup() -> View {
    let email = signal(String::new());
    let plan = signal("team".to_string());
    let terms = signal(false);
    let ready = computed(move || email.with(|e| e.contains('@')) && terms.get());

    view! {
        <form on:submit={move || println!("{} on {}", email.get(), plan.get())}>
            <input type="email" bind:value={email} placeholder="you@example.com" />
            <select bind:value={plan}>
                <option value="solo">"Solo"</option>
                <option value="team">"Team"</option>
            </select>
            <label>
                <input type="checkbox" bind:checked={terms} />
                " I accept the terms"
            </label>
            <button disabled={move || !ready.get()}>"Sign up"</button>
        </form>
    }
}
