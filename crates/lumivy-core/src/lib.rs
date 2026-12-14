#![cfg_attr(doctest, doc = include_str!("../README.md"))]

//! Fine-grained reactivity — the performance core of Lumivy.
//!
//! Why not a virtual DOM? A VDOM re-renders and diffs the whole tree on
//! every change. Here, an effect reads a [`Signal`] while it runs; the
//! signal remembers that effect. When the value changes, *only* those
//! effects re-run — e.g. one text node or one attribute. Cost per update
//! is O(affected), not O(page).
//!
//! [`Signal`] and [`Computed`] are cheap `Copy` handles backed by a
//! thread-local arena, so closures never need `.clone()` boilerplate.
//! [`Scope`] provides automatic hierarchical disposal of effects,
//! computeds, and cleanup hooks.
//!
//! ```rust
//! use lumivy_core::{signal, Effect};
//! let count = signal(0);
//! let seen = signal(String::new());
//! let _e = Effect::new(move || seen.set(count.get().to_string()));
//! count.set(41);
//! assert_eq!(seen.get(), "41");
//! ```

use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell, UnsafeCell};
use std::marker::PhantomData;
use std::mem::MaybeUninit;
use std::rc::Rc;

pub mod resource;
pub mod ssr_data;
pub use resource::{
    create_hydrated_resource, create_resource, create_resource_with_initial, Resource,
    ResourceSetter, ResourceState,
};
pub use ssr_data::{provide_ssr_data, use_ssr_data, SsrData, SSR_DATA_SCRIPT_ID};

type CompKey = u64;
type ScopeKey = u64;

const NONE_KEY: u64 = 0;
const SPILLED_KEY: u64 = u64::MAX;

const FLAG_RUNNING: u8 = 1 << 0;
const FLAG_IS_COMPUTED: u8 = 1 << 1;
const FLAG_IN_EFFECT_QUEUE: u8 = 1 << 2;
const FLAG_IN_PENDING_COMP: u8 = 1 << 3;
const FLAG_IN_PENDING_EFFECT: u8 = 1 << 4;
const FLAG_SCOPE_OWNED: u8 = 1 << 5;

#[inline(always)]
fn pack_key(idx: u32, gen: u32) -> u64 {
    ((gen as u64) << 32) | (idx as u64)
}

#[inline(always)]
fn unpack_key(key: u64) -> (usize, u32) {
    ((key & 0xFFFF_FFFF) as usize, (key >> 32) as u32)
}

struct CompSlot {
    gen: u32,
    flags: u8,
    owner_scope: ScopeKey,
    run_scope: ScopeKey,
    known_sigs: [u64; 4],
    body: Option<Box<dyn FnMut()>>,
}

impl CompSlot {
    #[inline(always)]
    fn has_known_sig(&self, sig_id: u64) -> bool {
        let k = &self.known_sigs;
        k[0] == sig_id || k[1] == sig_id || k[2] == sig_id || k[3] == sig_id
    }

    #[inline(always)]
    fn record_known_sig(&mut self, sig_id: u64) {
        if self.has_known_sig(sig_id) {
            return;
        }
        for slot in &mut self.known_sigs {
            if *slot == 0 {
                *slot = sig_id;
                return;
            }
        }
    }
}

struct ScopeSlot {
    gen: u32,
    parent: ScopeKey,
    comps: Vec<CompKey>,
    children: Vec<ScopeKey>,
    cleanups: Vec<Box<dyn FnOnce()>>,
    signals: Vec<usize>,
    contexts: Vec<(TypeId, Rc<dyn Any>)>,
}

struct CursorQueue {
    items: Vec<CompKey>,
    head: usize,
}

impl CursorQueue {
    const fn new() -> Self {
        Self {
            items: Vec::new(),
            head: 0,
        }
    }

    #[inline]
    fn is_empty(&self) -> bool {
        self.head >= self.items.len()
    }

    #[inline]
    fn push(&mut self, key: CompKey) {
        self.items.push(key);
    }

    #[inline]
    fn pop(&mut self) -> Option<CompKey> {
        if self.head >= self.items.len() {
            return None;
        }
        let key = self.items[self.head];
        self.head += 1;
        if self.head == self.items.len() {
            self.items.clear();
            self.head = 0;
        }
        Some(key)
    }
}

#[repr(C)]
struct SignalHeader {
    rt: *const Runtime,
    sig_id: u64,
    sub0: Cell<CompKey>,
    sub1: Cell<CompKey>,
    many_subs: UnsafeCell<Option<Vec<CompKey>>>,
}

#[repr(C)]
struct SignalBox<T> {
    header: SignalHeader,
    value: RefCell<T>,
}

type SignalDrop = (*mut SignalHeader, unsafe fn(*mut SignalHeader));

unsafe fn drop_signal_box<T>(ptr: *mut SignalHeader) {
    drop(Box::from_raw(ptr as *mut SignalBox<T>));
}

struct PropGuard<'a>(&'a Runtime);

impl Drop for PropGuard<'_> {
    #[inline]
    fn drop(&mut self) {
        self.0.prop_depth.set(self.0.prop_depth.get() - 1);
        self.0.fast_blocked.set(self.0.fast_blocked.get() - 1);
    }
}

struct Runtime {
    current_comp: Cell<CompKey>,
    current_scope: Cell<ScopeKey>,
    ssr_scope: Cell<ScopeKey>,
    notifying_sig: Cell<u64>,
    notifying_comp: Cell<CompKey>,
    next_sig_id: Cell<u64>,
    batch_depth: Cell<u32>,
    prop_depth: Cell<u32>,
    flushing: Cell<bool>,
    fast_blocked: Cell<u32>,
    comps: UnsafeCell<Vec<CompSlot>>,
    free_comps: UnsafeCell<Vec<u32>>,
    scopes: RefCell<Vec<ScopeSlot>>,
    free_scopes: RefCell<Vec<u32>>,
    effect_queue: UnsafeCell<CursorQueue>,
    pending_computeds: UnsafeCell<CursorQueue>,
    pending_effects: UnsafeCell<CursorQueue>,
    signal_drops: RefCell<Vec<Option<SignalDrop>>>,
    free_signal_drops: RefCell<Vec<usize>>,
}

impl Runtime {
    const fn new() -> Self {
        Self {
            current_comp: Cell::new(NONE_KEY),
            current_scope: Cell::new(NONE_KEY),
            ssr_scope: Cell::new(NONE_KEY),
            notifying_sig: Cell::new(0),
            notifying_comp: Cell::new(NONE_KEY),
            next_sig_id: Cell::new(1),
            batch_depth: Cell::new(0),
            prop_depth: Cell::new(0),
            flushing: Cell::new(false),
            fast_blocked: Cell::new(0),
            comps: UnsafeCell::new(Vec::new()),
            free_comps: UnsafeCell::new(Vec::new()),
            scopes: RefCell::new(Vec::new()),
            free_scopes: RefCell::new(Vec::new()),
            effect_queue: UnsafeCell::new(CursorQueue::new()),
            pending_computeds: UnsafeCell::new(CursorQueue::new()),
            pending_effects: UnsafeCell::new(CursorQueue::new()),
            signal_drops: RefCell::new(Vec::new()),
            free_signal_drops: RefCell::new(Vec::new()),
        }
    }

    #[inline(always)]
    fn enter_prop(&self) -> PropGuard<'_> {
        self.prop_depth.set(self.prop_depth.get() + 1);
        self.fast_blocked.set(self.fast_blocked.get() + 1);
        PropGuard(self)
    }

    fn alloc_scope(&self) -> ScopeKey {
        let mut scopes = self.scopes.borrow_mut();
        if let Some(idx) = self.free_scopes.borrow_mut().pop() {
            let slot = &mut scopes[idx as usize];
            let mut next_gen = slot.gen.wrapping_add(1);
            if next_gen == 0 {
                next_gen = 1;
            }
            slot.gen = next_gen;
            slot.parent = NONE_KEY;
            slot.comps.clear();
            slot.children.clear();
            slot.cleanups.clear();
            slot.signals.clear();
            slot.contexts.clear();
            pack_key(idx, next_gen)
        } else {
            let idx_usize = scopes.len();
            assert!(idx_usize < u32::MAX as usize, "scope arena overflow");
            let idx = idx_usize as u32;
            let gen = 1;
            scopes.push(ScopeSlot {
                gen,
                parent: NONE_KEY,
                comps: Vec::new(),
                children: Vec::new(),
                cleanups: Vec::new(),
                signals: Vec::new(),
                contexts: Vec::new(),
            });
            pack_key(idx, gen)
        }
    }

    #[inline]
    fn is_scope_alive(&self, key: ScopeKey) -> bool {
        if key == NONE_KEY {
            return false;
        }
        let (idx, gen) = unpack_key(key);
        self.scopes.borrow().get(idx).is_some_and(|s| s.gen == gen)
    }

    fn dispose_scope(&self, key: ScopeKey, free_signals: bool) {
        if key == NONE_KEY {
            return;
        }
        let (idx, gen) = unpack_key(key);
        let (children, comps, cleanups, signals, contexts) = {
            let mut scopes = self.scopes.borrow_mut();
            let Some(slot) = scopes.get_mut(idx) else {
                return;
            };
            if slot.gen != gen {
                return;
            }
            slot.gen = slot.gen.wrapping_add(1);
            slot.parent = NONE_KEY;
            let children = std::mem::take(&mut slot.children);
            let comps = std::mem::take(&mut slot.comps);
            let cleanups = std::mem::take(&mut slot.cleanups);
            let contexts = std::mem::take(&mut slot.contexts);
            let signals = if free_signals {
                std::mem::take(&mut slot.signals)
            } else {
                slot.signals.clear();
                Vec::new()
            };
            (children, comps, cleanups, signals, contexts)
        };

        for c in children.into_iter().rev() {
            self.dispose_scope(c, free_signals);
        }
        for k in comps.into_iter().rev() {
            self.dispose_comp(k);
        }
        for cb in cleanups.into_iter().rev() {
            cb();
        }
        drop(contexts);
        if free_signals {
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

    /// Resolve owner scope for a newly created computation when no explicit
    /// scope was passed: explicit `current_scope` (e.g. `scope.run(...)`)
    /// takes precedence, else the running computation's per-run scope, else None.
    fn resolve_owner_scope(&self) -> Option<ScopeKey> {
        let sc = self.current_scope.get();
        if sc != NONE_KEY {
            return Some(sc);
        }
        let comp = self.current_comp.get();
        if comp != NONE_KEY {
            let (idx, gen) = unpack_key(comp);
            let existing = unsafe {
                let comps = &*self.comps.get();
                comps
                    .get(idx)
                    .filter(|s| s.gen == gen)
                    .map(|s| (s.run_scope, s.owner_scope))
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

    fn alloc_comp(
        &self,
        body: Box<dyn FnMut()>,
        is_computed: bool,
        scope_owned: bool,
        owner_scope: ScopeKey,
    ) -> CompKey {
        let flags = (if is_computed { FLAG_IS_COMPUTED } else { 0 })
            | (if scope_owned { FLAG_SCOPE_OWNED } else { 0 });
        unsafe {
            let comps = &mut *self.comps.get();
            if let Some(idx) = (*self.free_comps.get()).pop() {
                let slot = &mut comps[idx as usize];
                // Even -> odd active generation; skip 0 if wrapped.
                let mut next_gen = slot.gen.wrapping_add(1);
                if next_gen == 0 {
                    next_gen = 1;
                }
                slot.gen = next_gen;
                slot.flags = flags;
                slot.owner_scope = owner_scope;
                slot.run_scope = NONE_KEY;
                slot.known_sigs = [0; 4];
                slot.body = Some(body);
                pack_key(idx, next_gen)
            } else {
                let idx_usize = comps.len();
                assert!(idx_usize < u32::MAX as usize, "computation arena overflow");
                let idx = idx_usize as u32;
                let gen = 1;
                comps.push(CompSlot {
                    gen,
                    flags,
                    owner_scope,
                    run_scope: NONE_KEY,
                    known_sigs: [0; 4],
                    body: Some(body),
                });
                pack_key(idx, gen)
            }
        }
    }

    #[inline(always)]
    fn is_alive(&self, key: CompKey) -> bool {
        let (idx, gen) = unpack_key(key);
        unsafe {
            let comps = &*self.comps.get();
            comps.get(idx).is_some_and(|s| s.gen == gen)
        }
    }

    fn run_taken(
        &self,
        key: CompKey,
        old_run_scope: ScopeKey,
        body: Box<dyn FnMut()>,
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
            key: CompKey,
            prev_current: CompKey,
            prev_scope: ScopeKey,
            prev_sig: u64,
            prev_comp: CompKey,
            body: Option<Box<dyn FnMut()>>,
        }
        impl Drop for RunGuard<'_> {
            fn drop(&mut self) {
                self.rt.notifying_comp.set(self.prev_comp);
                self.rt.notifying_sig.set(self.prev_sig);
                self.rt.current_scope.set(self.prev_scope);
                self.rt.current_comp.set(self.prev_current);
                let (idx, gen) = unpack_key(self.key);
                let mut dead_body = None;
                let mut push_free = false;
                unsafe {
                    let comps = &mut *self.rt.comps.get();
                    let slot = &mut comps[idx];
                    slot.flags &= !FLAG_RUNNING;
                    if slot.gen == gen {
                        slot.body = self.body.take();
                    } else {
                        dead_body = self.body.take();
                        push_free = true;
                    }
                }
                if push_free {
                    unsafe { (*self.rt.free_comps.get()).push(idx as u32) };
                }
                drop(dead_body);
            }
        }
        let mut guard = RunGuard {
            rt: self,
            key,
            prev_current,
            prev_scope,
            prev_sig,
            prev_comp,
            body: Some(body),
        };
        if let Some(ref mut f) = guard.body {
            f();
        }
        drop(guard);
    }

    fn run_comp(&self, key: CompKey) {
        if key == NONE_KEY {
            return;
        }
        let (idx, gen) = unpack_key(key);
        let Some((old_run_scope, body)) = (unsafe {
            let comps = &mut *self.comps.get();
            let slot = &mut comps[idx];
            if slot.gen != gen || (slot.flags & FLAG_RUNNING) != 0 {
                None
            } else {
                slot.body.take().map(|body| {
                    slot.flags |= FLAG_RUNNING;
                    let old_run_scope = std::mem::replace(&mut slot.run_scope, NONE_KEY);
                    (old_run_scope, body)
                })
            }
        }) else {
            return;
        };
        self.run_taken(key, old_run_scope, body, 0);
    }

    fn dispose_comp(&self, key: CompKey) {
        if key == NONE_KEY {
            return;
        }
        let (idx, gen) = unpack_key(key);
        let Some((old_run_scope, body, was_running)) = (unsafe {
            let comps = &mut *self.comps.get();
            comps.get_mut(idx).and_then(|slot| {
                if slot.gen != gen {
                    None
                } else {
                    slot.gen = slot.gen.wrapping_add(1);
                    slot.flags &=
                        !(FLAG_IN_EFFECT_QUEUE | FLAG_IN_PENDING_COMP | FLAG_IN_PENDING_EFFECT);
                    let old_run_scope = std::mem::replace(&mut slot.run_scope, NONE_KEY);
                    let body = slot.body.take();
                    let was_running = (slot.flags & FLAG_RUNNING) != 0;
                    Some((old_run_scope, body, was_running))
                }
            })
        }) else {
            return;
        };
        if old_run_scope != NONE_KEY {
            self.dispose_scope(old_run_scope, false);
        }
        drop(body);
        if !was_running {
            unsafe { (*self.free_comps.get()).push(idx as u32) };
        }
    }

    /// Returns `false` if `key` was stale/disposed.
    #[inline]
    fn notify_one(&self, key: CompKey, sig_id: u64) -> bool {
        let (idx, gen) = unpack_key(key);
        let action = unsafe {
            let comps = &mut *self.comps.get();
            let slot = &mut comps[idx];
            if slot.gen != gen {
                return false;
            }
            if (slot.flags & FLAG_IS_COMPUTED) != 0 {
                if self.batch_depth.get() > 0 {
                    if (slot.flags & FLAG_IN_PENDING_COMP) == 0 {
                        slot.flags |= FLAG_IN_PENDING_COMP;
                        (*self.pending_computeds.get()).push(key);
                    }
                    return true;
                }
                slot.flags &= !FLAG_IN_PENDING_COMP;
                if (slot.flags & FLAG_RUNNING) != 0 {
                    return true;
                }
                let Some(body) = slot.body.take() else {
                    return true;
                };
                slot.flags |= FLAG_RUNNING;
                let old_run_scope = std::mem::replace(&mut slot.run_scope, NONE_KEY);
                Some((old_run_scope, body))
            } else {
                if (slot.flags & FLAG_RUNNING) != 0 {
                    return true;
                }
                if self.batch_depth.get() > 0 {
                    if (slot.flags & FLAG_IN_PENDING_EFFECT) == 0 {
                        slot.flags |= FLAG_IN_PENDING_EFFECT;
                        (*self.pending_effects.get()).push(key);
                    }
                    return true;
                }
                if self.prop_depth.get() > 0 || self.flushing.get() {
                    if (slot.flags & FLAG_IN_EFFECT_QUEUE) == 0 {
                        slot.flags |= FLAG_IN_EFFECT_QUEUE;
                        (*self.effect_queue.get()).push(key);
                    }
                    return true;
                }
                let Some(body) = slot.body.take() else {
                    return true;
                };
                slot.flags |= FLAG_RUNNING;
                let old_run_scope = std::mem::replace(&mut slot.run_scope, NONE_KEY);
                Some((old_run_scope, body))
            }
        };
        if let Some((old_run_scope, body)) = action {
            self.run_taken(key, old_run_scope, body, sig_id);
        }
        true
    }

    fn drain_effects(&self) {
        while let Some(key) = unsafe { (*self.effect_queue.get()).pop() } {
            let (idx, gen) = unpack_key(key);
            let Some((old_run_scope, body)) = (unsafe {
                let comps = &mut *self.comps.get();
                let slot = &mut comps[idx];
                slot.flags &= !FLAG_IN_EFFECT_QUEUE;
                if slot.gen != gen || (slot.flags & FLAG_RUNNING) != 0 {
                    None
                } else if let Some(body) = slot.body.take() {
                    slot.flags |= FLAG_RUNNING;
                    let old_run_scope = std::mem::replace(&mut slot.run_scope, NONE_KEY);
                    Some((old_run_scope, body))
                } else {
                    None
                }
            }) else {
                continue;
            };
            self.run_taken(key, old_run_scope, body, 0);
        }
    }

    fn flush_effects(&self) {
        if self.flushing.get() {
            return;
        }
        struct FlushGuard<'a>(&'a Runtime);
        impl Drop for FlushGuard<'_> {
            fn drop(&mut self) {
                self.0.flushing.set(false);
                self.0.fast_blocked.set(self.0.fast_blocked.get() - 1);
            }
        }
        self.flushing.set(true);
        self.fast_blocked.set(self.fast_blocked.get() + 1);
        let _guard = FlushGuard(self);
        self.drain_effects();
    }

    fn flush_batch(&self) {
        struct RestoreFlushing<'a>(&'a Runtime, bool);
        impl Drop for RestoreFlushing<'_> {
            fn drop(&mut self) {
                if !self.1 {
                    self.0.flushing.set(false);
                    self.0.fast_blocked.set(self.0.fast_blocked.get() - 1);
                }
            }
        }
        let was_flushing = self.flushing.replace(true);
        if !was_flushing {
            self.fast_blocked.set(self.fast_blocked.get() + 1);
        }
        let _guard = RestoreFlushing(self, was_flushing);

        while let Some(key) = unsafe { (*self.pending_computeds.get()).pop() } {
            let (idx, gen) = unpack_key(key);
            let Some((old_run_scope, body)) = (unsafe {
                let comps = &mut *self.comps.get();
                let slot = &mut comps[idx];
                if slot.gen != gen || (slot.flags & FLAG_IN_PENDING_COMP) == 0 {
                    None
                } else {
                    slot.flags &= !FLAG_IN_PENDING_COMP;
                    if (slot.flags & FLAG_RUNNING) != 0 {
                        None
                    } else if let Some(body) = slot.body.take() {
                        slot.flags |= FLAG_RUNNING;
                        let old_run_scope = std::mem::replace(&mut slot.run_scope, NONE_KEY);
                        Some((old_run_scope, body))
                    } else {
                        None
                    }
                }
            }) else {
                continue;
            };
            self.run_taken(key, old_run_scope, body, 0);
        }

        if !was_flushing && self.prop_depth.get() == 0 {
            while let Some(key) = unsafe { (*self.pending_effects.get()).pop() } {
                let (idx, gen) = unpack_key(key);
                let Some((old_run_scope, body)) = (unsafe {
                    let comps = &mut *self.comps.get();
                    let slot = &mut comps[idx];
                    slot.flags &= !FLAG_IN_PENDING_EFFECT;
                    if slot.gen != gen || (slot.flags & (FLAG_IN_EFFECT_QUEUE | FLAG_RUNNING)) != 0
                    {
                        None
                    } else if let Some(body) = slot.body.take() {
                        slot.flags |= FLAG_RUNNING;
                        let old_run_scope = std::mem::replace(&mut slot.run_scope, NONE_KEY);
                        Some((old_run_scope, body))
                    } else {
                        None
                    }
                }) else {
                    continue;
                };
                self.run_taken(key, old_run_scope, body, 0);
            }
            if unsafe { !(*self.effect_queue.get()).is_empty() } {
                self.drain_effects();
            }
        } else {
            while let Some(key) = unsafe { (*self.pending_effects.get()).pop() } {
                let (idx, gen) = unpack_key(key);
                unsafe {
                    let comps = &mut *self.comps.get();
                    let slot = &mut comps[idx];
                    slot.flags &= !FLAG_IN_PENDING_EFFECT;
                    if slot.gen != gen {
                        continue;
                    }
                    if (slot.flags & (FLAG_IN_EFFECT_QUEUE | FLAG_RUNNING)) == 0 {
                        slot.flags |= FLAG_IN_EFFECT_QUEUE;
                        (*self.effect_queue.get()).push(key);
                    }
                }
            }
        }
    }

    /// Returns: 0 = dead/stale, 1 = ran or already running, 2 = is Computed (use general path).
    #[inline(always)]
    fn run_leaf_fast(&self, key: CompKey) -> u8 {
        let (idx, gen) = unpack_key(key);
        let Some((old_run_scope, body)) = (unsafe {
            let comps = &mut *self.comps.get();
            let slot = &mut comps[idx];
            if slot.gen != gen {
                return 0;
            }
            if (slot.flags & FLAG_IS_COMPUTED) != 0 {
                return 2;
            }
            if (slot.flags & FLAG_RUNNING) != 0 {
                return 1;
            }
            slot.body.take().map(|body| {
                slot.flags |= FLAG_RUNNING;
                let old_run_scope = std::mem::replace(&mut slot.run_scope, NONE_KEY);
                (old_run_scope, body)
            })
        }) else {
            return 1;
        };

        if old_run_scope != NONE_KEY {
            self.dispose_scope(old_run_scope, false);
        }

        struct LeafFastGuard<'a> {
            rt: &'a Runtime,
            key: CompKey,
            prev_current: CompKey,
            prev_scope: ScopeKey,
            body: Option<Box<dyn FnMut()>>,
        }
        impl Drop for LeafFastGuard<'_> {
            fn drop(&mut self) {
                self.rt.current_scope.set(self.prev_scope);
                self.rt.current_comp.set(self.prev_current);
                let (idx, gen) = unpack_key(self.key);
                let mut dead_body = None;
                let mut push_free = false;
                unsafe {
                    let comps = &mut *self.rt.comps.get();
                    let slot = &mut comps[idx];
                    slot.flags &= !FLAG_RUNNING;
                    if slot.gen == gen {
                        slot.body = self.body.take();
                    } else {
                        dead_body = self.body.take();
                        push_free = true;
                    }
                }
                if push_free {
                    unsafe { (*self.rt.free_comps.get()).push(idx as u32) };
                }
                drop(dead_body);
                self.rt.flushing.set(false);
                self.rt.fast_blocked.set(self.rt.fast_blocked.get() - 1);
            }
        }

        self.flushing.set(true);
        self.fast_blocked.set(self.fast_blocked.get() + 1);
        let prev_current = self.current_comp.replace(key);
        let prev_scope = self.current_scope.replace(NONE_KEY);
        let mut guard = LeafFastGuard {
            rt: self,
            key,
            prev_current,
            prev_scope,
            body: Some(body),
        };
        if let Some(ref mut f) = guard.body {
            f();
        }
        self.current_scope.set(guard.prev_scope);
        self.current_comp.set(guard.prev_current);
        let body = guard.body.take();
        std::mem::forget(guard);
        let mut dead_body = None;
        let mut push_free = false;
        unsafe {
            let comps = &mut *self.comps.get();
            let slot = &mut comps[idx];
            slot.flags &= !FLAG_RUNNING;
            if slot.gen == gen {
                slot.body = body;
            } else {
                dead_body = body;
                push_free = true;
            }
        }
        if push_free {
            unsafe { (*self.free_comps.get()).push(idx as u32) };
        }
        drop(dead_body);
        if unsafe { !(*self.effect_queue.get()).is_empty() } {
            self.drain_effects();
        }
        self.flushing.set(false);
        self.fast_blocked.set(self.fast_blocked.get() - 1);
        1
    }

    #[inline(always)]
    fn notify_signal(&self, header: &SignalHeader, sub0: CompKey) {
        if sub0 != SPILLED_KEY {
            let sub1 = header.sub1.get();
            if sub1 == NONE_KEY {
                if self.fast_blocked.get() == 0 {
                    match self.run_leaf_fast(sub0) {
                        0 => {
                            header.sub0.set(NONE_KEY);
                            return;
                        }
                        1 => return,
                        _ => {}
                    }
                } else if self.batch_depth.get() > 0 {
                    let (idx, gen) = unpack_key(sub0);
                    unsafe {
                        let comps = &mut *self.comps.get();
                        let slot = &mut comps[idx];
                        if slot.gen != gen {
                            header.sub0.set(NONE_KEY);
                            return;
                        }
                        if (slot.flags & FLAG_IS_COMPUTED) != 0 {
                            if (slot.flags & FLAG_IN_PENDING_COMP) == 0 {
                                slot.flags |= FLAG_IN_PENDING_COMP;
                                (*self.pending_computeds.get()).push(sub0);
                            }
                        } else if (slot.flags & (FLAG_RUNNING | FLAG_IN_PENDING_EFFECT)) == 0 {
                            slot.flags |= FLAG_IN_PENDING_EFFECT;
                            (*self.pending_effects.get()).push(sub0);
                        }
                    }
                    return;
                }

                let _prop = self.enter_prop();
                let alive = self.notify_one(sub0, header.sig_id);
                if !alive && header.sub0.get() == sub0 {
                    header.sub0.set(NONE_KEY);
                }
                drop(_prop);
                if self.fast_blocked.get() == 0 {
                    self.flush_effects();
                }
                return;
            }

            self.notify_two(header, sub0, sub1);
            return;
        }

        self.notify_spilled(header);
    }

    #[inline(never)]
    fn notify_two(&self, header: &SignalHeader, sub0: CompKey, sub1: CompKey) {
        {
            let _prop = self.enter_prop();
            let alive0 = self.notify_one(sub0, header.sig_id);
            let alive1 = self.notify_one(sub1, header.sig_id);
            if (!alive0 || !alive1) && header.sub0.get() != SPILLED_KEY {
                match (alive0, alive1) {
                    (true, true) => {}
                    (true, false) => header.sub1.set(NONE_KEY),
                    (false, true) => {
                        header.sub0.set(sub1);
                        header.sub1.set(NONE_KEY);
                    }
                    (false, false) => {
                        header.sub0.set(NONE_KEY);
                        header.sub1.set(NONE_KEY);
                    }
                }
            }
        }
        if self.fast_blocked.get() == 0 {
            self.flush_effects();
        }
    }

    #[inline(never)]
    fn notify_spilled(&self, header: &SignalHeader) {
        const STACK_CAP: usize = 128;
        let mut stack_buf: [MaybeUninit<CompKey>; STACK_CAP] =
            [const { MaybeUninit::uninit() }; STACK_CAP];
        let mut heap_buf: Option<Vec<CompKey>> = None;
        let len = unsafe {
            let opt = &*header.many_subs.get();
            let Some(subs) = opt.as_ref() else {
                header.sub0.set(NONE_KEY);
                header.sub1.set(NONE_KEY);
                return;
            };
            let len = subs.len();
            if len <= STACK_CAP {
                std::ptr::copy_nonoverlapping(
                    subs.as_ptr(),
                    stack_buf.as_mut_ptr() as *mut CompKey,
                    len,
                );
            } else {
                heap_buf = Some(subs.clone());
            }
            len
        };
        let slice: &[CompKey] = match heap_buf.as_deref() {
            Some(v) => v,
            None => unsafe {
                std::slice::from_raw_parts(stack_buf.as_ptr() as *const CompKey, len)
            },
        };

        // Direct leaf-effect loop when top-level and no Computed subscribers.
        if self.fast_blocked.get() == 0 {
            let (any_computed, any_dead) = unsafe {
                let comps = &*self.comps.get();
                let mut has_comp = false;
                let mut has_dead = false;
                for &k in slice {
                    let (idx, gen) = unpack_key(k);
                    let slot = &comps[idx];
                    if slot.gen != gen {
                        has_dead = true;
                    } else if (slot.flags & FLAG_IS_COMPUTED) != 0 {
                        has_comp = true;
                        break;
                    }
                }
                (has_comp, has_dead)
            };

            if !any_computed {
                struct DirectFlushGuard<'a> {
                    rt: &'a Runtime,
                    prev_current: CompKey,
                    prev_scope: ScopeKey,
                    prev_sig: u64,
                    prev_comp: CompKey,
                }
                impl Drop for DirectFlushGuard<'_> {
                    fn drop(&mut self) {
                        self.rt.notifying_comp.set(self.prev_comp);
                        self.rt.notifying_sig.set(self.prev_sig);
                        self.rt.current_scope.set(self.prev_scope);
                        self.rt.current_comp.set(self.prev_current);
                        self.rt.flushing.set(false);
                        self.rt.fast_blocked.set(self.rt.fast_blocked.get() - 1);
                    }
                }
                struct BodyGuard<'a> {
                    rt: &'a Runtime,
                    key: CompKey,
                    body: Option<Box<dyn FnMut()>>,
                }
                impl Drop for BodyGuard<'_> {
                    fn drop(&mut self) {
                        let (idx, gen) = unpack_key(self.key);
                        let mut dead_body = None;
                        let mut push_free = false;
                        unsafe {
                            let comps = &mut *self.rt.comps.get();
                            let slot = &mut comps[idx];
                            slot.flags &= !FLAG_RUNNING;
                            if slot.gen == gen {
                                slot.body = self.body.take();
                            } else {
                                dead_body = self.body.take();
                                push_free = true;
                            }
                        }
                        if push_free {
                            unsafe { (*self.rt.free_comps.get()).push(idx as u32) };
                        }
                        drop(dead_body);
                    }
                }
                self.flushing.set(true);
                self.fast_blocked.set(self.fast_blocked.get() + 1);
                let prev_current = self.current_comp.get();
                let prev_scope = self.current_scope.replace(NONE_KEY);
                let prev_sig = self.notifying_sig.replace(header.sig_id);
                let prev_comp = self.notifying_comp.get();
                let _fg = DirectFlushGuard {
                    rt: self,
                    prev_current,
                    prev_scope,
                    prev_sig,
                    prev_comp,
                };

                for &k in slice {
                    let (idx, gen) = unpack_key(k);
                    let Some((old_run_scope, body)) = (unsafe {
                        let comps = &mut *self.comps.get();
                        let slot = &mut comps[idx];
                        if slot.gen != gen || (slot.flags & FLAG_RUNNING) != 0 {
                            None
                        } else if let Some(body) = slot.body.take() {
                            slot.flags |= FLAG_RUNNING;
                            let old_run_scope = std::mem::replace(&mut slot.run_scope, NONE_KEY);
                            Some((old_run_scope, body))
                        } else {
                            None
                        }
                    }) else {
                        continue;
                    };
                    if old_run_scope != NONE_KEY {
                        self.dispose_scope(old_run_scope, false);
                    }
                    self.current_comp.set(k);
                    self.notifying_comp.set(k);
                    let mut bg = BodyGuard {
                        rt: self,
                        key: k,
                        body: Some(body),
                    };
                    if let Some(ref mut f) = bg.body {
                        f();
                    }
                    drop(bg);
                }

                if unsafe { !(*self.effect_queue.get()).is_empty() } {
                    self.notifying_comp.set(prev_comp);
                    self.notifying_sig.set(prev_sig);
                    self.current_comp.set(prev_current);
                    self.drain_effects();
                }
                drop(_fg);
                if any_dead {
                    self.prune_many_subs(header);
                }
                return;
            }
        }

        let prop_guard = self.enter_prop();
        let batch_depth = self.batch_depth.get();
        let mut any_dead = false;
        let mut computeds_buf: [MaybeUninit<CompKey>; 32] = [const { MaybeUninit::uninit() }; 32];
        let mut computeds_len = 0usize;
        let mut computeds_heap: Option<Vec<CompKey>> = None;

        unsafe {
            let comps = &mut *self.comps.get();
            if batch_depth > 0 {
                let pc = &mut *self.pending_computeds.get();
                let pe = &mut *self.pending_effects.get();
                for &k in slice {
                    let (idx, gen) = unpack_key(k);
                    let slot = &mut comps[idx];
                    if slot.gen != gen {
                        any_dead = true;
                        continue;
                    }
                    if (slot.flags & FLAG_IS_COMPUTED) != 0 {
                        if (slot.flags & FLAG_IN_PENDING_COMP) == 0 {
                            slot.flags |= FLAG_IN_PENDING_COMP;
                            pc.push(k);
                        }
                    } else if (slot.flags & (FLAG_RUNNING | FLAG_IN_PENDING_EFFECT)) == 0 {
                        slot.flags |= FLAG_IN_PENDING_EFFECT;
                        pe.push(k);
                    }
                }
            } else {
                let eq = &mut *self.effect_queue.get();
                for &k in slice {
                    let (idx, gen) = unpack_key(k);
                    let slot = &mut comps[idx];
                    if slot.gen != gen {
                        any_dead = true;
                        continue;
                    }
                    if (slot.flags & FLAG_IS_COMPUTED) != 0 {
                        slot.flags &= !FLAG_IN_PENDING_COMP;
                        if (slot.flags & FLAG_RUNNING) == 0 {
                            if let Some(ref mut v) = computeds_heap {
                                v.push(k);
                            } else if computeds_len < 32 {
                                computeds_buf[computeds_len].write(k);
                                computeds_len += 1;
                            } else {
                                let mut v = Vec::with_capacity(48);
                                let cur_slice = std::slice::from_raw_parts(
                                    computeds_buf.as_ptr() as *const CompKey,
                                    32,
                                );
                                v.extend_from_slice(cur_slice);
                                v.push(k);
                                computeds_heap = Some(v);
                            }
                        }
                    } else if (slot.flags & (FLAG_RUNNING | FLAG_IN_EFFECT_QUEUE)) == 0 {
                        slot.flags |= FLAG_IN_EFFECT_QUEUE;
                        eq.push(k);
                    }
                }
            }
        }

        let comp_slice: &[CompKey] = match computeds_heap.as_deref() {
            Some(v) => v,
            None => unsafe {
                std::slice::from_raw_parts(computeds_buf.as_ptr() as *const CompKey, computeds_len)
            },
        };
        for &k in comp_slice {
            self.run_comp(k);
        }

        if any_dead {
            self.prune_many_subs(header);
        }
        drop(prop_guard);
        if self.fast_blocked.get() == 0 {
            self.flush_effects();
        }
    }

    #[cold]
    fn prune_many_subs(&self, header: &SignalHeader) {
        if header.sub0.get() != SPILLED_KEY {
            return;
        }
        unsafe {
            let opt = &mut *header.many_subs.get();
            if let Some(subs) = opt.as_mut() {
                let comps = &*self.comps.get();
                subs.retain(|&k| {
                    let (idx, gen) = unpack_key(k);
                    comps.get(idx).is_some_and(|s| s.gen == gen)
                });
                match subs.len() {
                    0 => {
                        *opt = None;
                        header.sub0.set(NONE_KEY);
                        header.sub1.set(NONE_KEY);
                    }
                    1 => {
                        let only = subs[0];
                        *opt = None;
                        header.sub0.set(only);
                        header.sub1.set(NONE_KEY);
                    }
                    2 => {
                        let s0 = subs[0];
                        let s1 = subs[1];
                        *opt = None;
                        header.sub0.set(s0);
                        header.sub1.set(s1);
                    }
                    _ => {}
                }
            }
        }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let scopes = std::mem::take(&mut *self.scopes.borrow_mut());
        for mut sc in scopes {
            for cb in sc.cleanups.drain(..).rev() {
                cb();
            }
        }
        let comps = std::mem::take(self.comps.get_mut());
        for mut slot in comps {
            drop(slot.body.take());
        }
        let drops = std::mem::take(&mut *self.signal_drops.borrow_mut());
        for entry in drops.into_iter().flatten() {
            unsafe { entry.1(entry.0) };
        }
    }
}

thread_local! {
    static RT: Runtime = const { Runtime::new() };
}

#[cold]
fn subscribe_slow(header: &SignalHeader, rt: &Runtime, cur: CompKey) {
    let sub0 = header.sub0.get();
    if sub0 == NONE_KEY {
        header.sub0.set(cur);
        return;
    }
    if sub0 != SPILLED_KEY {
        let sub1 = header.sub1.get();
        if sub1 == NONE_KEY {
            if !rt.is_alive(sub0) {
                header.sub0.set(cur);
            } else {
                header.sub1.set(cur);
            }
            return;
        }
        if !rt.is_alive(sub0) {
            header.sub0.set(sub1);
            header.sub1.set(cur);
            return;
        }
        if !rt.is_alive(sub1) {
            header.sub1.set(cur);
            return;
        }
        unsafe {
            *header.many_subs.get() = Some(vec![sub0, sub1, cur]);
        }
        header.sub0.set(SPILLED_KEY);
        header.sub1.set(NONE_KEY);
        let (c_idx, c_gen) = unpack_key(cur);
        unsafe {
            let comps = &mut *rt.comps.get();
            if let Some(slot) = comps.get_mut(c_idx) {
                if slot.gen == c_gen {
                    slot.record_known_sig(header.sig_id);
                }
            }
        }
        return;
    }

    let (c_idx, c_gen) = unpack_key(cur);
    unsafe {
        let comps = &*rt.comps.get();
        if let Some(slot) = comps.get(c_idx) {
            if slot.gen == c_gen && slot.has_known_sig(header.sig_id) {
                return;
            }
        }
        let opt = &mut *header.many_subs.get();
        let vec = opt.as_mut().expect("spilled signal without subscriber vec");
        if vec.last() == Some(&cur) || vec.contains(&cur) {
            let comps = &mut *rt.comps.get();
            if let Some(slot) = comps.get_mut(c_idx) {
                if slot.gen == c_gen {
                    slot.record_known_sig(header.sig_id);
                }
            }
            return;
        }
        let comps = &mut *rt.comps.get();
        let pos = vec.iter().position(|&k| {
            let (idx, gen) = unpack_key(k);
            !comps.get(idx).is_some_and(|s| s.gen == gen)
        });
        if let Some(i) = pos {
            vec[i] = cur;
        } else {
            vec.push(cur);
        }
        if let Some(slot) = comps.get_mut(c_idx) {
            if slot.gen == c_gen {
                slot.record_known_sig(header.sig_id);
            }
        }
    }
}

/// Hierarchical owner for effects, computeds, and cleanup callbacks.
/// Disposing a `Scope` stops all computations under it and runs its
/// `on_cleanup` hooks in reverse order.
#[derive(Clone, Copy)]
pub struct Scope {
    key: ScopeKey,
}

impl Default for Scope {
    fn default() -> Self {
        Self::new()
    }
}

impl Scope {
    /// Create a detached root scope.
    pub fn new() -> Self {
        let key = RT.with(|rt| rt.alloc_scope());
        Self { key }
    }

    /// Create a child scope that is disposed when `self` is disposed.
    pub fn child(&self) -> Self {
        RT.with(|rt| {
            if !rt.is_scope_alive(self.key) {
                let dead = rt.alloc_scope();
                rt.dispose_scope(dead, false);
                return Self { key: dead };
            }
            let child_key = rt.alloc_scope();
            let (idx, gen) = unpack_key(self.key);
            let (child_idx, _) = unpack_key(child_key);
            let mut scopes = rt.scopes.borrow_mut();
            if let Some(child_slot) = scopes.get_mut(child_idx) {
                child_slot.parent = self.key;
            }
            if let Some(slot) = scopes.get_mut(idx) {
                if slot.gen == gen {
                    if slot.children.len() == slot.children.capacity() && slot.children.len() >= 16
                    {
                        let mut existing = std::mem::take(&mut slot.children);
                        existing.retain(|&c| {
                            let (ci, cg) = unpack_key(c);
                            scopes.get(ci).is_some_and(|s| s.gen == cg)
                        });
                        if let Some(slot) = scopes.get_mut(idx) {
                            slot.children = existing;
                        }
                    }
                    if let Some(slot) = scopes.get_mut(idx) {
                        slot.children.push(child_key);
                    }
                }
            }
            Self { key: child_key }
        })
    }

    /// Run `f` with this scope installed as the current owner.
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        struct RestoreScope(ScopeKey);
        impl Drop for RestoreScope {
            fn drop(&mut self) {
                let _ = RT.try_with(|rt| rt.current_scope.set(self.0));
            }
        }
        let prev = RT.with(|rt| rt.current_scope.replace(self.key));
        let _guard = RestoreScope(prev);
        f()
    }

    /// Register a cleanup callback to run once when this scope is disposed.
    pub fn on_cleanup(&self, f: impl FnOnce() + 'static) {
        let _ = RT.try_with(|rt| {
            let (idx, gen) = unpack_key(self.key);
            let mut scopes = rt.scopes.borrow_mut();
            if let Some(slot) = scopes.get_mut(idx) {
                if slot.gen == gen {
                    slot.cleanups.push(Box::new(f));
                    return;
                }
            }
            drop(scopes);
            drop(f);
        });
    }

    /// Dispose this scope, child scopes, owned effects/computeds, and cleanups.
    /// Idempotent. Signals created inside remain readable.
    pub fn dispose(&self) {
        let _ = RT.try_with(|rt| rt.dispose_scope(self.key, false));
    }

    /// Dispose this scope and also free all `Signal` allocations created
    /// while this scope (or `with_ssr_scope`) was active.
    pub fn dispose_all(&self) {
        let _ = RT.try_with(|rt| rt.dispose_scope(self.key, true));
    }

    #[inline]
    pub fn is_disposed(&self) -> bool {
        RT.try_with(|rt| !rt.is_scope_alive(self.key))
            .unwrap_or(true)
    }

    /// Provide a typed context value on this scope for descendant scopes and computations.
    /// Providing the same type again on the same scope replaces the previous value.
    pub fn provide_context<T: 'static>(&self, val: T) {
        let tid = TypeId::of::<T>();
        let boxed: Rc<dyn Any> = Rc::new(val);
        let mut old: Option<Rc<dyn Any>> = None;
        let _ = RT.try_with(|rt| {
            let (idx, gen) = unpack_key(self.key);
            let mut scopes = rt.scopes.borrow_mut();
            if let Some(slot) = scopes.get_mut(idx) {
                if slot.gen == gen {
                    if let Some((_, existing)) = slot.contexts.iter_mut().find(|(id, _)| *id == tid)
                    {
                        old = Some(std::mem::replace(existing, boxed));
                    } else {
                        slot.contexts.push((tid, boxed));
                    }
                }
            }
        });
        drop(old);
    }

    /// Look up a context value on this scope or any ancestor scope.
    pub fn use_context<T: Clone + 'static>(&self) -> Option<T> {
        let tid = TypeId::of::<T>();
        let found: Option<Rc<dyn Any>> = RT
            .try_with(|rt| {
                let scopes = rt.scopes.borrow();
                let mut cur = self.key;
                while cur != NONE_KEY {
                    let (idx, gen) = unpack_key(cur);
                    let Some(slot) = scopes.get(idx) else {
                        break;
                    };
                    if slot.gen != gen {
                        break;
                    }
                    if let Some((_, rc)) = slot.contexts.iter().find(|(id, _)| *id == tid) {
                        return Some(Rc::clone(rc));
                    }
                    cur = slot.parent;
                }
                None
            })
            .ok()
            .flatten();
        found.and_then(|rc| rc.downcast_ref::<T>().cloned())
    }
}

/// Return the active [`Scope`] if currently inside `scope.run(...)`, or the
/// owning scope of the currently executing effect/computed, if any.
pub fn current_scope() -> Option<Scope> {
    RT.try_with(|rt| {
        let sc = rt.current_scope.get();
        if sc != NONE_KEY {
            return rt.is_scope_alive(sc).then_some(Scope { key: sc });
        }
        let comp = rt.current_comp.get();
        if comp != NONE_KEY {
            let (idx, gen) = unpack_key(comp);
            let owner = unsafe {
                let comps = &*rt.comps.get();
                comps
                    .get(idx)
                    .filter(|s| s.gen == gen)
                    .map(|s| s.owner_scope)
                    .unwrap_or(NONE_KEY)
            };
            return (owner != NONE_KEY && rt.is_scope_alive(owner)).then_some(Scope { key: owner });
        }
        None
    })
    .ok()
    .flatten()
}

/// Provide a typed context value in the currently active [`Scope`].
/// No-op if called outside any active `Scope`.
pub fn provide_context<T: 'static>(val: T) {
    let sc = RT.with(|rt| rt.current_scope.get());
    if sc != NONE_KEY {
        Scope { key: sc }.provide_context(val);
    }
}

/// Look up a typed context value from the active [`Scope`] (or owning effect's scope)
/// walking up the parent chain.
pub fn use_context<T: Clone + 'static>() -> Option<T> {
    current_scope().and_then(|s| s.use_context::<T>())
}

/// Run `f` inside a temporary root scope and reclaim all signals, effects,
/// computeds, and cleanups created during `f` when it returns.
/// Ideal for per-request SSR rendering on long-lived servers.
pub fn with_ssr_scope<R>(f: impl FnOnce() -> R) -> R {
    let scope = Scope::new();
    struct SsrGuard {
        scope: Scope,
        prev_ssr: ScopeKey,
    }
    impl Drop for SsrGuard {
        fn drop(&mut self) {
            let _ = RT.try_with(|rt| rt.ssr_scope.set(self.prev_ssr));
            self.scope.dispose_all();
        }
    }
    let prev_ssr = RT.with(|rt| rt.ssr_scope.replace(scope.key));
    let _guard = SsrGuard { scope, prev_ssr };
    scope.run(f)
}

/// Run `f`, deferring all notifications until it returns.
/// Coalesces bursts (e.g. a store update touching many signals) into
/// one effect run per effect. At flush, computeds settle before effects.
pub fn batch(f: impl FnOnce()) {
    struct BatchGuard;
    impl Drop for BatchGuard {
        fn drop(&mut self) {
            RT.with(|rt| {
                let d = rt.batch_depth.get();
                let next = d.saturating_sub(1);
                rt.batch_depth.set(next);
                rt.fast_blocked.set(rt.fast_blocked.get().saturating_sub(1));
                if next == 0 {
                    rt.flush_batch();
                }
            });
        }
    }
    RT.with(|rt| {
        rt.batch_depth.set(rt.batch_depth.get() + 1);
        rt.fast_blocked.set(rt.fast_blocked.get() + 1);
    });
    let _guard = BatchGuard;
    f();
}

/// Run `f` without subscribing any enclosing [`Effect`] or [`Computed`]
/// to signals read inside `f`.
pub fn untrack<R>(f: impl FnOnce() -> R) -> R {
    struct RestoreCurrent(CompKey);
    impl Drop for RestoreCurrent {
        fn drop(&mut self) {
            let _ = RT.try_with(|rt| rt.current_comp.set(self.0));
        }
    }
    let prev = RT.with(|rt| rt.current_comp.replace(NONE_KEY));
    let _guard = RestoreCurrent(prev);
    f()
}

/// A reactive value. `Copy` handle backed by a thread-local arena;
/// copies share the same underlying value and subscribers.
pub struct Signal<T> {
    ptr: *const SignalBox<T>,
    _marker: PhantomData<*const T>,
}

impl<T> Copy for Signal<T> {}

impl<T> Clone for Signal<T> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Signal<T> {
    #[inline(always)]
    fn subscribe_current(&self) {
        let sb = unsafe { &*self.ptr };
        let rt = unsafe { &*sb.header.rt };
        let cur = rt.current_comp.get();
        if cur != NONE_KEY
            && sb.header.sub0.get() != cur
            && sb.header.sub1.get() != cur
            && !(rt.notifying_comp.get() == cur && rt.notifying_sig.get() == sb.header.sig_id)
        {
            subscribe_slow(&sb.header, rt, cur);
        }
    }

    #[inline(always)]
    fn notify_all(&self) {
        let sb = unsafe { &*self.ptr };
        let sub0 = sb.header.sub0.get();
        if sub0 != NONE_KEY {
            let rt = unsafe { &*sb.header.rt };
            rt.notify_signal(&sb.header, sub0);
        }
    }

    /// Borrowed tracked read: subscribes like [`Signal::get`], but `f`
    /// receives `&T` instead of a clone. The closure runs under the
    /// borrow — do not `set`/`update` this signal inside it.
    #[inline]
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.subscribe_current();
        let sb = unsafe { &*self.ptr };
        f(&sb.value.borrow())
    }

    /// Borrowed read without subscribing — like [`Signal::with`], but
    /// untracked (use in event handlers).
    #[inline]
    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let sb = unsafe { &*self.ptr };
        f(&sb.value.borrow())
    }

    /// Assign and notify unconditionally. Escape hatch for
    /// `T: PartialEq` when a refresh must be forced, and the only
    /// named write (besides [`Signal::update`]) for `T` without
    /// `PartialEq`.
    #[inline]
    pub fn set_always(&self, v: T) {
        let sb = unsafe { &*self.ptr };
        *sb.value.borrow_mut() = v;
        self.notify_all();
    }

    /// Mutate in place; always notifies, even if nothing changed.
    #[inline]
    pub fn update(&self, f: impl FnOnce(&mut T)) {
        let sb = unsafe { &*self.ptr };
        f(&mut sb.value.borrow_mut());
        self.notify_all();
    }
}

impl<T: Clone> Signal<T> {
    /// Current value. Inside an [`Effect`] this subscribes the effect.
    #[inline]
    pub fn get(&self) -> T {
        self.subscribe_current();
        let sb = unsafe { &*self.ptr };
        sb.value.borrow().clone()
    }

    /// Read without subscribing (use in event handlers).
    #[inline]
    pub fn get_untracked(&self) -> T {
        let sb = unsafe { &*self.ptr };
        sb.value.borrow().clone()
    }
}

impl<T: PartialEq> Signal<T> {
    /// Assign and notify only if `v` differs from the current value;
    /// an equal write is a no-op (compares by borrow, no clone).
    /// `NaN != NaN`, so NaN writes always notify. Force a refresh
    /// with [`Signal::set_always`]. `PartialEq` runs under a borrow:
    /// a custom `eq` must not touch this same signal.
    #[inline]
    pub fn set(&self, v: T) {
        let sb = unsafe { &*self.ptr };
        {
            let mut val = sb.value.borrow_mut();
            if *val == v {
                return;
            }
            *val = v;
        }
        let sub0 = sb.header.sub0.get();
        if sub0 != NONE_KEY {
            let rt = unsafe { &*sb.header.rt };
            rt.notify_signal(&sb.header, sub0);
        }
    }
}

/// Create a signal: `let count = signal(0);`
pub fn signal<T: 'static>(initial: T) -> Signal<T> {
    let ptr = RT.with(|rt| {
        let sig_id = rt.next_sig_id.get();
        let next_id = sig_id.wrapping_add(1);
        rt.next_sig_id.set(if next_id == 0 { 1 } else { next_id });
        let boxed = Box::new(SignalBox {
            header: SignalHeader {
                rt: rt as *const Runtime,
                sig_id,
                sub0: Cell::new(NONE_KEY),
                sub1: Cell::new(NONE_KEY),
                many_subs: UnsafeCell::new(None),
            },
            value: RefCell::new(initial),
        });
        let ptr = Box::into_raw(boxed);
        let entry = Some((
            ptr as *mut SignalHeader,
            drop_signal_box::<T> as unsafe fn(*mut SignalHeader),
        ));
        let drop_idx = if let Some(idx) = rt.free_signal_drops.borrow_mut().pop() {
            rt.signal_drops.borrow_mut()[idx] = entry;
            idx
        } else {
            let mut drops = rt.signal_drops.borrow_mut();
            let idx = drops.len();
            drops.push(entry);
            idx
        };
        let owner_sc = {
            let sc = rt.current_scope.get();
            if sc != NONE_KEY {
                sc
            } else {
                rt.ssr_scope.get()
            }
        };
        if owner_sc != NONE_KEY {
            let (idx, gen) = unpack_key(owner_sc);
            let mut scopes = rt.scopes.borrow_mut();
            if let Some(slot) = scopes.get_mut(idx) {
                if slot.gen == gen {
                    slot.signals.push(drop_idx);
                }
            }
        }
        ptr
    });
    Signal {
        ptr,
        _marker: PhantomData,
    }
}

/// A lazily-recomputed derived value. `Copy` handle; recomputes when a
/// dependency changes, then notifies its own readers only if the value changed.
pub struct Computed<T> {
    inner: Signal<T>,
    _comp: CompKey,
}

impl<T> Copy for Computed<T> {}

impl<T> Clone for Computed<T> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Clone + PartialEq + 'static> Computed<T> {
    pub fn new(f: impl FnMut() -> T + 'static) -> Self {
        Self::create_with_owner(None, f)
    }

    /// Create a computed explicitly owned by `scope`.
    pub fn new_in(scope: Scope, f: impl FnMut() -> T + 'static) -> Self {
        Self::create_with_owner(Some(scope.key), f)
    }

    fn create_with_owner(
        explicit_owner: Option<ScopeKey>,
        mut f: impl FnMut() -> T + 'static,
    ) -> Self {
        let inner = signal(untrack(&mut f));
        let comp = RT.with(|rt| {
            let owner = explicit_owner.or_else(|| rt.resolve_owner_scope());
            if let Some(sc_key) = owner {
                if !rt.is_scope_alive(sc_key) {
                    return NONE_KEY;
                }
                let key = rt.alloc_comp(Box::new(move || inner.set(f())), true, true, sc_key);
                let (idx, gen) = unpack_key(sc_key);
                let mut scopes = rt.scopes.borrow_mut();
                if let Some(slot) = scopes.get_mut(idx) {
                    if slot.gen == gen {
                        slot.comps.push(key);
                        drop(scopes);
                        rt.run_comp(key);
                        return key;
                    }
                }
                drop(scopes);
                rt.dispose_comp(key);
                return NONE_KEY;
            }
            let key = rt.alloc_comp(Box::new(move || inner.set(f())), true, false, NONE_KEY);
            rt.run_comp(key);
            key
        });
        Self { inner, _comp: comp }
    }

    #[inline]
    pub fn get(&self) -> T {
        self.inner.get()
    }

    /// Read without subscribing (use in event handlers).
    #[inline]
    pub fn get_untracked(&self) -> T {
        self.inner.get_untracked()
    }

    /// Borrowed tracked read, like [`Signal::with`].
    #[inline]
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.inner.with(f)
    }

    /// Borrowed read without subscribing, like [`Signal::with_untracked`].
    #[inline]
    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.inner.with_untracked(f)
    }

    /// The inner signal: bind a `Computed` wherever a `Signal<T>` is
    /// expected. Writing through it bypasses the computed until its
    /// next recomputation.
    #[inline]
    pub fn as_signal(&self) -> Signal<T> {
        self.inner
    }
}

/// Create a derived computed signal: `let doubled = computed(move || count.get() * 2);`
#[inline]
pub fn computed<T: Clone + PartialEq + 'static>(f: impl FnMut() -> T + 'static) -> Computed<T> {
    Computed::new(f)
}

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
        let key = RT.with(|rt| {
            let owner = explicit_owner.or_else(|| rt.resolve_owner_scope());
            if let Some(sc_key) = owner {
                if !rt.is_scope_alive(sc_key) {
                    return NONE_KEY;
                }
                let key = rt.alloc_comp(Box::new(f), false, true, sc_key);
                let (idx, gen) = unpack_key(sc_key);
                let mut scopes = rt.scopes.borrow_mut();
                if let Some(slot) = scopes.get_mut(idx) {
                    if slot.gen == gen {
                        slot.comps.push(key);
                        drop(scopes);
                        rt.run_comp(key);
                        return key;
                    }
                }
                drop(scopes);
                rt.dispose_comp(key);
                return NONE_KEY;
            }
            let key = rt.alloc_comp(Box::new(f), false, false, NONE_KEY);
            rt.run_comp(key);
            key
        });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_reruns_on_change_only_for_its_deps() {
        let a = signal(1);
        let b = signal(10);
        let seen = signal(0);
        let runs = signal(0);
        let _e = Effect::new(move || {
            seen.set(a.get());
            runs.update(|n| *n += 1);
            let _ = b.get_untracked();
        });
        assert_eq!(seen.get_untracked(), 1);
        b.set(99); // not a dependency
        assert_eq!(runs.get_untracked(), 1);
        a.set(2);
        assert_eq!(seen.get_untracked(), 2);
        assert_eq!(runs.get_untracked(), 2);
    }

    #[test]
    fn batch_coalesces() {
        let a = signal(0);
        let b = signal(0);
        let runs = signal(0);
        let _e = Effect::new(move || {
            let _ = a.get() + b.get();
            runs.update(|n| *n += 1);
        });
        batch(|| {
            a.set(1);
            b.set(2);
        });
        assert_eq!(runs.get_untracked(), 2); // initial + one coalesced
    }

    #[test]
    fn computed_caches_and_propagates() {
        let n = signal(2);
        let doubled = Computed::new(move || n.get() * 2);
        assert_eq!(doubled.get(), 4);
        n.set(5);
        assert_eq!(doubled.get(), 10);
    }

    #[test]
    fn disposed_effect_stops() {
        let s = signal(0);
        let runs = signal(0);
        let e = Effect::new(move || {
            let _ = s.get();
            runs.update(|n| *n += 1);
        });
        s.set(1);
        e.dispose();
        s.set(2);
        assert_eq!(runs.get_untracked(), 2);
    }
}
