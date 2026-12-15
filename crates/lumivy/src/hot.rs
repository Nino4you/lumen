//! State that survives `lumivy dev` reloads.

use crate::{signal, Signal, Transfer};

/// A signal whose value survives the automatic reloads of `lumivy dev`.
///
/// Under `lumivy dev` the value is written to `sessionStorage` under `key`
/// on every change and read back after a rebuild. A manual reload, a value
/// that no longer decodes, a production build and native targets all start
/// from `init`. Keys must be unique in the app.
///
/// ```rust
/// let count = lumivy::hot_signal("counter", 0i32);
/// count.set(3);
/// assert_eq!(count.get(), 3);
/// ```
pub fn hot_signal<T>(key: &str, init: T) -> Signal<T>
where
    T: Transfer + Clone + PartialEq + 'static,
{
    #[cfg(target_arch = "wasm32")]
    if lumivy_web::__hot::enabled() {
        let start = lumivy_web::__hot::get(key)
            .and_then(|raw| T::from_transfer(&raw))
            .unwrap_or(init);
        let s = signal(start);
        let key = key.to_string();
        let _ = crate::Effect::new(move || {
            let raw = s.with(Transfer::to_transfer);
            lumivy_web::__hot::set(&key, &raw);
        });
        return s;
    }
    let _ = key;
    signal(init)
}
