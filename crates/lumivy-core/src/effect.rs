use crate::runtime::{unpack_key, CompKey, ScopeKey, FLAG_SCOPE_OWNED, NONE_KEY, RT};
use crate::scope::Scope;

/// A running side-effect. Keeps the computation alive (unless owned by a
/// [`Scope`], which takes over lifetime); dropping a detached handle
/// stops future runs.
pub struct Effect {
    key: CompKey,
}

impl Effect {
    pub fn new(f: impl FnMut() + 'static) -> Self {
        Self::create_with_owner(None, f)
    }

    /// Create an effect explicitly owned by `scope`.
    pub fn new_in(scope: Scope, f: impl FnMut() + 'static) -> Self {
        Self::create_with_owner(Some(scope.key), f)
    }

    fn create_with_owner(explicit_owner: Option<ScopeKey>, f: impl FnMut() + 'static) -> Self {
        let key = RT.with(|rt| rt.create_effect_with_owner(explicit_owner, f));
        Self { key }
    }

    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    pub(crate) fn from_raw_key(key: CompKey) -> Self {
        Self { key }
    }

    /// Stop this effect from ever running again.
    pub fn dispose(&self) {
        if self.key != NONE_KEY {
            let _ = RT.try_with(|rt| rt.dispose_comp(self.key));
        }
    }
}

impl Drop for Effect {
    fn drop(&mut self) {
        if self.key == NONE_KEY {
            return;
        }
        let _ = RT.try_with(|rt| {
            let (idx, gen) = unpack_key(self.key);
            let should_dispose = unsafe {
                let comps = &*rt.comps.get();
                comps
                    .get(idx)
                    .is_some_and(|s| s.gen == gen && (s.flags & FLAG_SCOPE_OWNED) == 0)
            };
            if should_dispose {
                rt.dispose_comp(self.key);
            }
        });
    }
}

/// Create and run an effect: `let _e = effect(move || ...);`
#[inline]
pub fn effect(f: impl FnMut() + 'static) -> Effect {
    Effect::new(f)
}

pub(crate) fn spawn_computation_key(f: impl FnMut() + 'static) -> CompKey {
    let eff = Effect::create_with_owner(None, f);
    let key = eff.key;
    std::mem::forget(eff);
    key
}

pub(crate) fn dispose_comp_key(key: CompKey) {
    if key != NONE_KEY {
        let _ = RT.try_with(|rt| rt.dispose_comp(key));
    }
}
