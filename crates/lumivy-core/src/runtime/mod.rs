mod propagate;
mod slots;
mod subscribe;

pub(crate) use slots::*;
pub(crate) use subscribe::subscribe_slow;

use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell, UnsafeCell};
use std::ptr::null_mut;
use std::rc::Rc;

unsafe fn call_closure<F: FnMut()>(ptr: *mut ()) {
    (&mut *(ptr as *mut F))()
}

unsafe fn drop_closure<F>(ptr: *mut ()) {
    drop(Box::from_raw(ptr as *mut F));
}

/// Hot fields are laid out contiguously at the top (`#[repr(C)]`) so `signal_single`,
/// `signal_diamond`, and `signal_batch` stay within 2 L1 cache lines.
#[repr(C)]
pub(crate) struct Runtime {
    // --- Hot cache line 1 ---
    pub(crate) state: Cell<u32>,
    pub(crate) current_comp: Cell<CompKey>,
    pub(crate) current_scope: Cell<ScopeKey>,
    pub(crate) comps: UnsafeCell<Vec<CompSlot>>,
    // --- Hot cache line 2 ---
    pub(crate) effect_queue: UnsafeCell<CursorQueue>,
    pub(crate) notifying_comp: Cell<CompKey>,
    pub(crate) notifying_sig: Cell<u64>,
    pub(crate) pending_computeds: UnsafeCell<CursorQueue>,
    pub(crate) pending_effects: UnsafeCell<CursorQueue>,
    // --- Cold metadata ---
    pub(crate) ssr_scope: Cell<ScopeKey>,
    pub(crate) next_sig_id: Cell<u64>,
    pub(crate) comp_meta: UnsafeCell<Vec<CompMeta>>,
    pub(crate) free_comps: UnsafeCell<Vec<u32>>,
    pub(crate) scopes: RefCell<Vec<ScopeSlot>>,
    pub(crate) free_scopes: RefCell<Vec<u32>>,
    pub(crate) scratch_subs: UnsafeCell<Vec<CompKey>>,
    pub(crate) scratch_in_use: Cell<bool>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) signal_drops: RefCell<Vec<Option<SignalDrop>>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) free_signal_drops: RefCell<Vec<usize>>,
    pub(crate) contexts: RefCell<Vec<ContextEntry>>,
    pub(crate) free_context: Cell<u32>,
}

impl Runtime {
    pub(crate) const fn new() -> Self {
        Self {
            state: Cell::new(0),
            current_comp: Cell::new(NONE_KEY),
            current_scope: Cell::new(NONE_KEY),
            comps: UnsafeCell::new(Vec::new()),
            effect_queue: UnsafeCell::new(CursorQueue::new()),
            notifying_comp: Cell::new(NONE_KEY),
            notifying_sig: Cell::new(0),
            pending_computeds: UnsafeCell::new(CursorQueue::new()),
            pending_effects: UnsafeCell::new(CursorQueue::new()),
            ssr_scope: Cell::new(NONE_KEY),
            next_sig_id: Cell::new(1),
            comp_meta: UnsafeCell::new(Vec::new()),
            free_comps: UnsafeCell::new(Vec::new()),
            scopes: RefCell::new(Vec::new()),
            free_scopes: RefCell::new(Vec::new()),
            scratch_subs: UnsafeCell::new(Vec::new()),
            scratch_in_use: Cell::new(false),
            #[cfg(not(target_arch = "wasm32"))]
            signal_drops: RefCell::new(Vec::new()),
            #[cfg(not(target_arch = "wasm32"))]
            free_signal_drops: RefCell::new(Vec::new()),
            contexts: RefCell::new(Vec::new()),
            free_context: Cell::new(0),
        }
    }

    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    pub(super) fn enter_prop(&self) -> PropGuard<'_> {
        self.state.set(self.state.get() + STATE_PROP_UNIT);
        PropGuard(self)
    }

    pub(crate) fn alloc_scope(&self) -> ScopeKey {
        let mut scopes = self.scopes.borrow_mut();
        self.alloc_scope_locked(&mut scopes)
    }

    pub(crate) fn alloc_scope_locked(&self, scopes: &mut Vec<ScopeSlot>) -> ScopeKey {
        if let Some(idx) = self.free_scopes.borrow_mut().pop() {
            let slot = &mut scopes[idx as usize];
            let mut next_gen = slot.gen.wrapping_add(1);
            if next_gen == 0 {
                next_gen = 1;
            }
            slot.gen = next_gen;
            slot.ctx_head = 0;
            #[cfg(not(target_arch = "wasm32"))]
            {
                slot.inline_comp_len = 0;
            }
            slot.parent = NONE_KEY;
            slot.comps.clear();
            slot.children.clear();
            slot.cleanups.clear();
            slot.signals.clear();
            pack_key(idx, next_gen)
        } else {
            let idx_usize = scopes.len();
            #[cfg(all(target_arch = "wasm32", not(debug_assertions)))]
            if idx_usize >= u32::MAX as usize {
                trap_wasm();
            }
            #[cfg(not(all(target_arch = "wasm32", not(debug_assertions))))]
            assert!(idx_usize < u32::MAX as usize, "scope arena overflow");
            let idx = idx_usize as u32;
            let gen = 1;
            scopes.push(ScopeSlot {
                gen,
                ctx_head: 0,
                #[cfg(not(target_arch = "wasm32"))]
                inline_comp_len: 0,
                #[cfg(not(target_arch = "wasm32"))]
                inline_comps: [NONE_KEY; 4],
                parent: NONE_KEY,
                comps: Vec::new(),
                children: Vec::new(),
                cleanups: Vec::new(),
                signals: Vec::new(),
            });
            pack_key(idx, gen)
        }
    }

    #[inline]
    pub(crate) fn is_scope_alive(&self, key: ScopeKey) -> bool {
        if key == NONE_KEY {
            return false;
        }
        let (idx, gen) = unpack_key(key);
        self.scopes.borrow().get(idx).is_some_and(|s| s.gen == gen)
    }

    pub(crate) fn dispose_scope(&self, key: ScopeKey, free_signals: bool) {
        if key == NONE_KEY {
            return;
        }
        let (idx, gen) = unpack_key(key);

        // Fast path for leaf scopes (the common case for keyed list rows on native):
        // no children, no overflow comps, no cleanups, no contexts, no signal drops.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let fast_inline = {
                let mut scopes = self.scopes.borrow_mut();
                let Some(slot) = scopes.get_mut(idx) else {
                    return;
                };
                if slot.gen != gen {
                    return;
                }
                if slot.children.is_empty()
                    && slot.comps.is_empty()
                    && slot.cleanups.is_empty()
                    && slot.ctx_head == 0
                    && (!free_signals || slot.signals.is_empty())
                {
                    slot.gen = slot.gen.wrapping_add(1);
                    slot.parent = NONE_KEY;
                    let n = slot.inline_comp_len as usize;
                    let arr = slot.inline_comps;
                    slot.inline_comp_len = 0;
                    slot.signals.clear();
                    Some((arr, n))
                } else {
                    None
                }
            };
            if let Some((arr, n)) = fast_inline {
                for &k in arr[..n].iter().rev() {
                    self.dispose_comp(k);
                }
                self.free_scopes.borrow_mut().push(idx as u32);
                return;
            }
        }

        let (inline_arr, inline_len, children, comps, cleanups, signals, ctx_head) = {
            let mut scopes = self.scopes.borrow_mut();
            let Some(slot) = scopes.get_mut(idx) else {
                return;
            };
            if slot.gen != gen {
                return;
            }
            slot.gen = slot.gen.wrapping_add(1);
            slot.parent = NONE_KEY;
            #[cfg(not(target_arch = "wasm32"))]
            let (inline_arr, inline_len) = {
                let n = slot.inline_comp_len as usize;
                slot.inline_comp_len = 0;
                (slot.inline_comps, n)
            };
            #[cfg(target_arch = "wasm32")]
            let (inline_arr, inline_len) = ([NONE_KEY; 0], 0usize);
            let children = std::mem::take(&mut slot.children);
            let comps = std::mem::take(&mut slot.comps);
            let cleanups = std::mem::take(&mut slot.cleanups);
            let signals = if free_signals {
                std::mem::take(&mut slot.signals)
            } else {
                slot.signals.clear();
                Vec::new()
            };
            let ctx_head = std::mem::take(&mut slot.ctx_head);
            (
                inline_arr, inline_len, children, comps, cleanups, signals, ctx_head,
            )
        };
        let contexts = self.take_contexts(ctx_head);

        for c in children.into_iter().rev() {
            self.dispose_scope(c, free_signals);
        }
        for k in comps.into_iter().rev() {
            self.dispose_comp(k);
        }
        for &k in inline_arr[..inline_len].iter().rev() {
            self.dispose_comp(k);
        }
        for cb in cleanups.into_iter().rev() {
            cb();
        }
        drop(contexts);
        if free_signals {
            #[cfg(target_arch = "wasm32")]
            for (ptr, drop_fn) in signals {
                unsafe { drop_fn(ptr) };
            }
            #[cfg(not(target_arch = "wasm32"))]
            for sig_idx in signals {
                let entry = self
                    .signal_drops
                    .borrow_mut()
                    .get_mut(sig_idx)
                    .and_then(Option::take);
                if let Some((ptr, drop_fn)) = entry {
                    unsafe { drop_fn(ptr) };
                    self.free_signal_drops.borrow_mut().push(sig_idx);
                }
            }
        }
        self.free_scopes.borrow_mut().push(idx as u32);
    }

    /// Free a scope's context chain. Values are returned so they drop outside the borrow.
    fn take_contexts(&self, mut head: u32) -> Vec<Rc<dyn Any>> {
        let mut out = Vec::new();
        if head == 0 {
            return out;
        }
        let mut all = self.contexts.borrow_mut();
        while head != 0 {
            let e = &mut all[head as usize - 1];
            if let Some(v) = e.val.take() {
                out.push(v);
            }
            let next = e.next;
            e.next = self.free_context.replace(head);
            head = next;
        }
        out
    }

    /// Store `val` in a free context entry linked before `next`. Returns its handle.
    pub(crate) fn alloc_context(
        all: &mut Vec<ContextEntry>,
        free: &Cell<u32>,
        tid: TypeId,
        val: Rc<dyn Any>,
        next: u32,
    ) -> u32 {
        let entry = ContextEntry {
            tid,
            val: Some(val),
            next,
        };
        let h = free.get();
        if h != 0 {
            let slot = &mut all[h as usize - 1];
            free.set(slot.next);
            *slot = entry;
            h
        } else {
            all.push(entry);
            all.len() as u32
        }
    }

    /// Resolve owner scope for a newly created computation when no explicit
    /// scope was passed: explicit `current_scope` (e.g. `scope.run(...)`)
    /// takes precedence, else the running computation's per-run scope, else None.
    pub(crate) fn resolve_owner_scope(&self) -> Option<ScopeKey> {
        let sc = self.current_scope.get();
        if sc != NONE_KEY {
            return Some(sc);
        }
        let comp = self.current_comp.get();
        if comp != NONE_KEY {
            let (idx, gen) = unpack_key(comp);
            let existing = unsafe {
                let comps = &*self.comps.get();
                let meta = &*self.comp_meta.get();
                comps
                    .get(idx)
                    .filter(|s| s.gen == gen)
                    .map(|s| (s.run_scope, meta[idx].owner_scope))
            };
            if let Some((run_sc, owner_sc)) = existing {
                if run_sc != NONE_KEY {
                    return Some(run_sc);
                }
                let new_sc = self.alloc_scope();
                let (new_idx, _) = unpack_key(new_sc);
                {
                    let mut scopes = self.scopes.borrow_mut();
                    if let Some(sc_slot) = scopes.get_mut(new_idx) {
                        sc_slot.parent = owner_sc;
                    }
                }
                let attached = unsafe {
                    let comps = &mut *self.comps.get();
                    if let Some(slot) = comps.get_mut(idx) {
                        if slot.gen == gen {
                            slot.run_scope = new_sc;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                };
                if attached {
                    return Some(new_sc);
                }
                self.dispose_scope(new_sc, false);
            }
        }
        None
    }

    pub(crate) fn create_effect_with_owner<F: FnMut() + 'static>(
        &self,
        explicit_owner: Option<ScopeKey>,
        f: F,
    ) -> CompKey {
        let data = Box::into_raw(Box::new(f)) as *mut ();
        self.create_effect_erased(explicit_owner, call_closure::<F>, data, drop_closure::<F>)
    }

    fn create_effect_erased(
        &self,
        explicit_owner: Option<ScopeKey>,
        call: unsafe fn(*mut ()),
        data: *mut (),
        drop_fn: unsafe fn(*mut ()),
    ) -> CompKey {
        let owner = explicit_owner.or_else(|| self.resolve_owner_scope());
        if let Some(sc_key) = owner {
            let (idx, gen) = unpack_key(sc_key);
            let mut scopes = self.scopes.borrow_mut();
            if sc_key == NONE_KEY || !scopes.get(idx).is_some_and(|s| s.gen == gen) {
                drop(scopes);
                unsafe { drop_fn(data) };
                return NONE_KEY;
            }
            let key = self.alloc_comp_erased(call, data, drop_fn, false, true, sc_key);
            scopes[idx].push_comp(key);
            drop(scopes);
            self.run_comp(key);
            return key;
        }
        let key = self.alloc_comp_erased(call, data, drop_fn, false, false, NONE_KEY);
        self.run_comp(key);
        key
    }

    pub(crate) fn on_change_in_comp<F: FnMut() + 'static>(
        &self,
        header: &SignalHeader,
        scope_key: ScopeKey,
        f: F,
    ) -> CompKey {
        let data = Box::into_raw(Box::new(f)) as *mut ();
        self.on_change_erased(
            header,
            scope_key,
            call_closure::<F>,
            data,
            drop_closure::<F>,
        )
    }

    fn on_change_erased(
        &self,
        header: &SignalHeader,
        scope_key: ScopeKey,
        call: unsafe fn(*mut ()),
        data: *mut (),
        drop_fn: unsafe fn(*mut ()),
    ) -> CompKey {
        let key = {
            let (idx, gen) = unpack_key(scope_key);
            let mut scopes = self.scopes.borrow_mut();
            if scope_key == NONE_KEY || !scopes.get(idx).is_some_and(|s| s.gen == gen) {
                drop(scopes);
                unsafe { drop_fn(data) };
                return NONE_KEY;
            }
            let key = self.alloc_comp_erased(call, data, drop_fn, false, true, scope_key);
            scopes[idx].push_comp(key);
            key
        };
        if header.sub0.get() == NONE_KEY {
            header.sub0.set(key);
        } else {
            subscribe_slow(header, self, key);
        }
        key
    }

    pub(crate) fn register_signal_header(
        &self,
        ptr: *mut SignalHeader,
        drop_fn: unsafe fn(*mut SignalHeader),
    ) {
        let sig_id = self.next_sig_id.get();
        let next_id = sig_id.wrapping_add(1);
        self.next_sig_id.set(if next_id == 0 { 1 } else { next_id });
        unsafe {
            (*ptr).rt = self as *const Runtime;
            (*ptr).sig_id = sig_id;
        }
        let owner_sc = {
            let sc = self.current_scope.get();
            if sc != NONE_KEY {
                sc
            } else {
                self.ssr_scope.get()
            }
        };
        // wasm: the runtime never drops, so only scope-owned signals are tracked,
        // directly in their scope slot.
        #[cfg(target_arch = "wasm32")]
        {
            if owner_sc == NONE_KEY {
                return;
            }
            let (idx, gen) = unpack_key(owner_sc);
            let mut scopes = self.scopes.borrow_mut();
            if let Some(slot) = scopes.get_mut(idx).filter(|s| s.gen == gen) {
                slot.signals.push((ptr, drop_fn));
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let entry = Some((ptr, drop_fn));
            let drop_idx = if let Some(idx) = self.free_signal_drops.borrow_mut().pop() {
                self.signal_drops.borrow_mut()[idx] = entry;
                idx
            } else {
                let mut drops = self.signal_drops.borrow_mut();
                let idx = drops.len();
                drops.push(entry);
                idx
            };
            if owner_sc != NONE_KEY {
                let (idx, gen) = unpack_key(owner_sc);
                let mut scopes = self.scopes.borrow_mut();
                if let Some(slot) = scopes.get_mut(idx).filter(|s| s.gen == gen) {
                    slot.signals.push(drop_idx);
                }
            }
        }
    }

    pub(crate) fn push_scope_cleanup(&self, scope_key: ScopeKey, cb: Box<dyn FnOnce()>) {
        let (idx, gen) = unpack_key(scope_key);
        let mut scopes = self.scopes.borrow_mut();
        if let Some(slot) = scopes.get_mut(idx) {
            if slot.gen == gen {
                slot.cleanups.push(cb);
                return;
            }
        }
        drop(scopes);
        drop(cb);
    }

    #[cfg(target_arch = "wasm32")]
    #[inline(never)]
    pub(crate) fn subscribe_header(&self, header: &SignalHeader) {
        let cur = self.current_comp.get();
        if cur != NONE_KEY
            && header.sub0.get() != cur
            && header.sub1.get() != cur
            && !(self.notifying_comp.get() == cur && self.notifying_sig.get() == header.sig_id)
        {
            subscribe_slow(header, self, cur);
        }
    }

    #[cfg(target_arch = "wasm32")]
    #[inline(never)]
    pub(crate) fn notify_header(&self, header: &SignalHeader) {
        let sub0 = header.sub0.get();
        if sub0 != NONE_KEY {
            self.notify_signal(header, sub0);
        }
    }

    #[inline]
    pub(crate) fn alloc_comp<F: FnMut() + 'static>(
        &self,
        body: F,
        is_computed: bool,
        scope_owned: bool,
        owner_scope: ScopeKey,
    ) -> CompKey {
        let data = Box::into_raw(Box::new(body)) as *mut ();
        self.alloc_comp_erased(
            call_closure::<F>,
            data,
            drop_closure::<F>,
            is_computed,
            scope_owned,
            owner_scope,
        )
    }

    fn alloc_comp_erased(
        &self,
        call: unsafe fn(*mut ()),
        data: *mut (),
        drop_fn: unsafe fn(*mut ()),
        is_computed: bool,
        scope_owned: bool,
        owner_scope: ScopeKey,
    ) -> CompKey {
        let flags = (if is_computed { FLAG_IS_COMPUTED } else { 0 })
            | (if scope_owned { FLAG_SCOPE_OWNED } else { 0 });
        unsafe {
            let comps = &mut *self.comps.get();
            let meta = &mut *self.comp_meta.get();
            if let Some(idx) = (&mut *self.free_comps.get()).pop() {
                let slot = comps.get_unchecked_mut(idx as usize);
                let mut next_gen = slot.gen.wrapping_add(1);
                if next_gen == 0 {
                    next_gen = 1;
                }
                slot.gen = next_gen;
                slot.flags = flags;
                slot.run_scope = NONE_KEY;
                slot.call = Some(call);
                slot.data = data;
                let m = meta.get_unchecked_mut(idx as usize);
                m.owner_scope = owner_scope;
                m.drop_fn = Some(drop_fn);
                m.known_sigs = [0; 4];
                pack_key(idx, next_gen)
            } else {
                let idx_usize = comps.len();
                #[cfg(all(target_arch = "wasm32", not(debug_assertions)))]
                if idx_usize >= u32::MAX as usize {
                    trap_wasm();
                }
                #[cfg(not(all(target_arch = "wasm32", not(debug_assertions))))]
                assert!(idx_usize < u32::MAX as usize, "computation arena overflow");
                let idx = idx_usize as u32;
                let gen = 1;
                comps.push(CompSlot {
                    call: Some(call),
                    data,
                    run_scope: NONE_KEY,
                    gen,
                    flags,
                });
                meta.push(CompMeta {
                    owner_scope,
                    drop_fn: Some(drop_fn),
                    known_sigs: [0; 4],
                });
                pack_key(idx, gen)
            }
        }
    }

    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    pub(crate) fn is_alive(&self, key: CompKey) -> bool {
        let (idx, gen) = unpack_key(key);
        unsafe {
            let comps = &*self.comps.get();
            comps.get(idx).is_some_and(|s| s.gen == gen)
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn finish_disposed_running(&self, idx: usize) {
        let dead = unsafe {
            let comps = &mut *self.comps.get();
            let slot = comps.get_unchecked_mut(idx);
            slot.call = None;
            let data = slot.data;
            slot.data = null_mut();
            let drop_fn = (&mut *self.comp_meta.get())
                .get_unchecked_mut(idx)
                .drop_fn
                .take();
            drop_fn.map(|f| (f, data))
        };
        unsafe { (&mut *self.free_comps.get()).push(idx as u32) };
        if let Some((drop_fn, data)) = dead {
            unsafe { drop_fn(data) };
        }
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_taken(
        &self,
        key: CompKey,
        idx: usize,
        gen: u32,
        old_run_scope: ScopeKey,
        call: unsafe fn(*mut ()),
        data: *mut (),
        sig_id: u64,
    ) {
        if old_run_scope != NONE_KEY {
            self.dispose_scope(old_run_scope, false);
        }
        let prev_current = self.current_comp.replace(key);
        let prev_scope = self.current_scope.replace(NONE_KEY);
        let prev_sig = self.notifying_sig.replace(sig_id);
        let prev_comp = self.notifying_comp.replace(key);
        struct RunGuard<'a> {
            rt: &'a Runtime,
            idx: usize,
            gen: u32,
            prev_current: CompKey,
            prev_scope: ScopeKey,
            prev_sig: u64,
            prev_comp: CompKey,
        }
        impl Drop for RunGuard<'_> {
            #[inline(always)]
            fn drop(&mut self) {
                self.rt.notifying_comp.set(self.prev_comp);
                self.rt.notifying_sig.set(self.prev_sig);
                self.rt.current_scope.set(self.prev_scope);
                self.rt.current_comp.set(self.prev_current);
                let disposed = unsafe {
                    let comps = &mut *self.rt.comps.get();
                    let slot = comps.get_unchecked_mut(self.idx);
                    slot.flags &= !FLAG_RUNNING;
                    slot.gen != self.gen
                };
                if disposed {
                    self.rt.finish_disposed_running(self.idx);
                }
            }
        }
        let _guard = RunGuard {
            rt: self,
            idx,
            gen,
            prev_current,
            prev_scope,
            prev_sig,
            prev_comp,
        };
        unsafe { call(data) };
    }

    pub(crate) fn run_comp(&self, key: CompKey) {
        if key == NONE_KEY {
            return;
        }
        let (idx, gen) = unpack_key(key);
        let Some((old_run_scope, call, data)) = (unsafe {
            let comps = &mut *self.comps.get();
            let slot = comps.get_unchecked_mut(idx);
            if slot.gen != gen || (slot.flags & FLAG_RUNNING) != 0 {
                None
            } else {
                slot.call.map(|call| {
                    slot.flags |= FLAG_RUNNING;
                    let old_run_scope = slot.run_scope;
                    if old_run_scope != NONE_KEY {
                        slot.run_scope = NONE_KEY;
                    }
                    (old_run_scope, call, slot.data)
                })
            }
        }) else {
            return;
        };
        self.run_taken(key, idx, gen, old_run_scope, call, data, 0);
    }

    pub(crate) fn dispose_comp(&self, key: CompKey) {
        if key == NONE_KEY {
            return;
        }
        let (idx, gen) = unpack_key(key);
        let Some((old_run_scope, dead)) = (unsafe {
            let comps = &mut *self.comps.get();
            comps.get_mut(idx).and_then(|slot| {
                if slot.gen != gen {
                    None
                } else {
                    slot.gen = slot.gen.wrapping_add(1);
                    slot.flags &=
                        !(FLAG_IN_EFFECT_QUEUE | FLAG_IN_PENDING_COMP | FLAG_IN_PENDING_EFFECT);
                    let old_run_scope = slot.run_scope;
                    if old_run_scope != NONE_KEY {
                        slot.run_scope = NONE_KEY;
                    }
                    let was_running = (slot.flags & FLAG_RUNNING) != 0;
                    if was_running {
                        Some((old_run_scope, None))
                    } else {
                        slot.call = None;
                        let data = slot.data;
                        slot.data = null_mut();
                        let drop_fn = (&mut *self.comp_meta.get())
                            .get_unchecked_mut(idx)
                            .drop_fn
                            .take();
                        (&mut *self.free_comps.get()).push(idx as u32);
                        Some((old_run_scope, drop_fn.map(|f| (f, data))))
                    }
                }
            })
        }) else {
            return;
        };
        if old_run_scope != NONE_KEY {
            self.dispose_scope(old_run_scope, false);
        }
        if let Some((drop_fn, data)) = dead {
            unsafe { drop_fn(data) };
        }
    }
}

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "atomics"))))]
impl Drop for Runtime {
    fn drop(&mut self) {
        let scopes = std::mem::take(&mut *self.scopes.borrow_mut());
        for mut sc in scopes {
            for cb in sc.cleanups.drain(..).rev() {
                cb();
            }
            #[cfg(target_arch = "wasm32")]
            for (ptr, drop_fn) in sc.signals.drain(..) {
                unsafe { drop_fn(ptr) };
            }
        }
        let comps = std::mem::take(self.comps.get_mut());
        let meta = std::mem::take(self.comp_meta.get_mut());
        for (slot, mut m) in comps.into_iter().zip(meta) {
            if let Some(drop_fn) = m.drop_fn.take() {
                unsafe { drop_fn(slot.data) };
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        for entry in std::mem::take(&mut *self.signal_drops.borrow_mut())
            .into_iter()
            .flatten()
        {
            unsafe { entry.1(entry.0) };
        }
    }
}

crate::__local_storage! {
    pub(crate) static RT: Runtime = const { Runtime::new() };
}
