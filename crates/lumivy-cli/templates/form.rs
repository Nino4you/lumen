use lumivy::{batch, computed, show, signal, view, View};

pub fn app() -> View {
    let name = signal(String::new());
    let email = signal(String::new());
    let submitted = signal(false);
    let status = signal(String::new());
    let bad_name = computed(move || name.with(|s| s.trim().chars().count() < 2));
    let bad_email = computed(move || {
        email.with(|s| {
            !matches!(s.trim().split_once('@'), Some((user, domain))
                if !user.is_empty() && domain.contains('.') && !domain.contains('@'))
        })
    });
    let name_error = move || submitted.get() && bad_name.get();
    let email_error = move || submitted.get() && bad_email.get();
    let save = move || {
        if bad_name.get_untracked() || bad_email.get_untracked() {
            status.set(String::new());
            submitted.set(true);
            return;
        }
        let message = format!("Saved {} <{}>", name.get().trim(), email.get().trim());
        batch(|| {
            submitted.set(false);
            status.set(message);
            name.set(String::new());
            email.set(String::new());
        });
    };
    view! {
        <main>
            <h1>"Contact"</h1>
            <form id="contact" novalidate on:submit={save}>
                <label>"Name" <input id="name" autocomplete="name" bind:value={name}
                    aria-invalid={move || name_error().to_string()} aria-errormessage="name-error" /></label>
                {show(name_error,
                    || view! { <p id="name-error" role="alert">"Enter at least two characters."</p> })}
                <label>"Email" <input id="email" type="email" autocomplete="email" bind:value={email}
                    aria-invalid={move || email_error().to_string()} aria-errormessage="email-error" /></label>
                {show(email_error,
                    || view! { <p id="email-error" role="alert">"Check your email address."</p> })}
                <button type="submit">"Save"</button>
            </form>
            <p role="status">{status}</p>
        </main>
    }
}
