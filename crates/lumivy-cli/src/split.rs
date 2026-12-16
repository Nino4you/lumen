//! WebAssembly splitter for `lumivy build --split`.
//!
//! Input is cargo's `wasm32` output linked with `--emit-relocs`, before
//! `wasm-bindgen`. Every `#[lazy]` body is exported as
//! `__lumivy_lazy#<chunk>#<path>`. The splitter follows direct calls (from
//! the relocations) to find the code only those entries use, moves it into
//! one module per chunk and leaves a 3-byte `unreachable` body in its place
//! in the main module, so no function index of the main module changes.
//!
//! A chunk imports the main module's memory, function table and globals
//! (`main.memory`, `main.__lumivy_table`, `main.__lumivy_g<i>`). It calls
//! main functions through stubs that `call_indirect` a table slot the main
//! module reserves for them. Address-taken functions (vtables, closures)
//! and data (strings, statics) that only one chunk uses move too, keeping
//! their original table slots and memory addresses; shared, main-used and
//! passive data stay in the main module. Modules with overlapping active
//! segments or bulk-memory data instructions are rejected.

use crate::report::quote;
use crate::wasm::{sections, Reader};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const ENTRY_PREFIX: &str = "__lumivy_lazy#";
/// Globals of the main module are exported as `__lumivy_g<index>`.
const GLOBAL_EXPORT: &str = "__lumivy_g";

/// Result of a split: the new main module and one module per chunk.
pub(crate) struct Split {
    pub(crate) main: Vec<u8>,
    pub(crate) chunks: Vec<Chunk>,
}

pub(crate) struct Chunk {
    pub(crate) name: String,
    pub(crate) wasm: Vec<u8>,
    /// Export names of the `#[lazy]` functions in this chunk.
    pub(crate) entries: Vec<String>,
    /// Functions moved out of the main module.
    pub(crate) functions: usize,
}

// Relocation types (tool-conventions/Linking.md).
const R_FUNCTION_INDEX_LEB: u8 = 0;
const R_FUNCTION_INDEX_I32: u8 = 26;

#[derive(Clone, Copy)]
struct Reloc {
    ty: u8,
    offset: u32,
    symbol: u32,
    addend: i64,
}

/// Direct callees and relocations, per defined function.
type CallGraph = (Vec<Vec<u32>>, Vec<Vec<Reloc>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Node {
    Func(u32),
    Data(usize),
}

/// Overlapping data symbols share bytes and move together.
struct DataCluster {
    segment: usize,
    start: u32,
    end: u32,
}

struct DataPiece<'a> {
    base: u32,
    bytes: &'a [u8],
}

#[derive(Clone)]
struct Export {
    name: String,
    kind: u8,
    index: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct DataSym {
    segment: u32,
    offset: u32,
    size: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Symbol {
    Func(u32),
    Data(DataSym),
    Other,
}

struct DataSegment<'a> {
    /// Memory offset for an active segment; `None` keeps passive data in main.
    base: Option<u32>,
    data: &'a [u8],
    payload_start: usize,
    raw: &'a [u8],
}

struct ElemSegment {
    /// Table slot for an active segment; `None` is passive/declarative.
    base: Option<i32>,
    funcs: Vec<u32>,
}

struct Module<'a> {
    raw: Vec<(u8, &'a str, &'a [u8])>,
    func_import_types: Vec<u32>,
    imported_globals: u32,
    imported_tables: u32,
    imported_memories: u32,
    func_types: Vec<u32>,
    /// Function bodies (without the size prefix) with their offset in the
    /// code section payload.
    bodies: Vec<(usize, &'a [u8])>,
    exports: Vec<Export>,
    start: Option<u32>,
    elem_segments: Vec<ElemSegment>,
    data_segments: Vec<DataSegment<'a>>,
    data_relocs: Vec<Reloc>,
    /// `(valtype, mutable)` per defined global.
    globals: Vec<(u8, bool)>,
    /// `(flags, min, max)` of the defined memory.
    memory: Option<(u8, u32, Option<u32>)>,
    /// Function/data symbol per symbol index (`Other` for table/tag symbols).
    symbols: Vec<Symbol>,
    code_relocs: Vec<Reloc>,
    has_data_count: bool,
}

fn err<T>(msg: impl Into<String>) -> Result<T, String> {
    Err(format!("split: {}", msg.into()))
}

fn bad() -> String {
    "split: malformed WebAssembly module".to_string()
}

impl<'a> Module<'a> {
    fn parse(wasm: &'a [u8]) -> Result<Self, String> {
        let secs = sections(wasm).ok_or_else(bad)?;
        let mut m = Module {
            raw: secs.iter().map(|s| (s.id, s.name, s.data)).collect(),
            func_import_types: Vec::new(),
            imported_globals: 0,
            imported_tables: 0,
            imported_memories: 0,
            func_types: Vec::new(),
            bodies: Vec::new(),
            exports: Vec::new(),
            start: None,
            elem_segments: Vec::new(),
            data_segments: Vec::new(),
            data_relocs: Vec::new(),
            globals: Vec::new(),
            memory: None,
            symbols: Vec::new(),
            code_relocs: Vec::new(),
            has_data_count: false,
        };
        let code_index = secs.iter().position(|s| s.id == 10);
        let data_index = secs.iter().position(|s| s.id == 11);
        for s in &secs {
            let mut r = Reader::new(s.data);
            match s.id {
                2 => m.parse_imports(&mut r).ok_or_else(bad)?,
                3 => {
                    for _ in 0..r.u32().ok_or_else(bad)? {
                        m.func_types.push(r.u32().ok_or_else(bad)?);
                    }
                }
                5 => {
                    if r.u32().ok_or_else(bad)? != 1 {
                        return err("expected one memory");
                    }
                    let flags = r.byte().ok_or_else(bad)?;
                    let min = r.u32().ok_or_else(bad)?;
                    let max = if flags & 1 != 0 {
                        Some(r.u32().ok_or_else(bad)?)
                    } else {
                        None
                    };
                    m.memory = Some((flags, min, max));
                }
                6 => m.parse_globals(&mut r).ok_or_else(bad)?,
                7 => {
                    for _ in 0..r.u32().ok_or_else(bad)? {
                        let name = r.name().ok_or_else(bad)?.to_string();
                        let kind = r.byte().ok_or_else(bad)?;
                        let index = r.u32().ok_or_else(bad)?;
                        m.exports.push(Export { name, kind, index });
                    }
                }
                8 => m.start = Some(r.u32().ok_or_else(bad)?),
                9 => m.parse_elems(&mut r)?,
                10 => {
                    for _ in 0..r.u32().ok_or_else(bad)? {
                        let len = r.u32().ok_or_else(bad)? as usize;
                        let at = r.pos;
                        m.bodies.push((at, r.bytes(len).ok_or_else(bad)?));
                    }
                }
                11 => m.parse_data(s.data)?,
                12 => m.has_data_count = true,
                0 if s.name == "linking" => m.parse_linking(&mut r).ok_or_else(bad)?,
                0 if s.name == "reloc.CODE" => {
                    let target = r.u32().ok_or_else(bad)? as usize;
                    if Some(target) != code_index {
                        return err("reloc.CODE does not point at the code section");
                    }
                    m.code_relocs = parse_relocs(&mut r).ok_or_else(bad)?;
                }
                0 if s.name == "reloc.DATA" => {
                    let target = r.u32().ok_or_else(bad)? as usize;
                    if Some(target) != data_index {
                        return err("reloc.DATA does not point at the data section");
                    }
                    m.data_relocs = parse_relocs(&mut r).ok_or_else(bad)?;
                }
                _ => {}
            }
        }
        if m.symbols.is_empty() || m.code_relocs.is_empty() {
            return err("no relocations; link with `-C link-arg=--emit-relocs`");
        }
        if m.imported_globals + m.imported_tables + m.imported_memories > 0 {
            return err("modules that import memory, tables or globals are not supported");
        }
        if m.memory.is_none() {
            return err("no memory");
        }
        Ok(m)
    }

    fn parse_imports(&mut self, r: &mut Reader<'_>) -> Option<()> {
        for _ in 0..r.u32()? {
            r.name()?;
            r.name()?;
            match r.byte()? {
                0 => self.func_import_types.push(r.u32()?),
                1 => {
                    r.byte()?;
                    limits(r)?;
                    self.imported_tables += 1;
                }
                2 => {
                    limits(r)?;
                    self.imported_memories += 1;
                }
                3 => {
                    r.byte()?;
                    r.byte()?;
                    self.imported_globals += 1;
                }
                4 => {
                    r.byte()?;
                    r.u32()?;
                }
                _ => return None,
            }
        }
        Some(())
    }

    fn parse_globals(&mut self, r: &mut Reader<'_>) -> Option<()> {
        for _ in 0..r.u32()? {
            let ty = r.byte()?;
            let mutable = r.byte()? == 1;
            skip_const_expr(r)?;
            self.globals.push((ty, mutable));
        }
        Some(())
    }

    fn parse_elems(&mut self, r: &mut Reader<'a>) -> Result<(), String> {
        for _ in 0..r.u32().ok_or_else(bad)? {
            let flags = r.u32().ok_or_else(bad)?;
            let base = match flags {
                0 => Some(read_i32_const(r).ok_or_else(bad)?),
                1 | 3 => {
                    r.byte().ok_or_else(bad)?;
                    None
                }
                2 => {
                    let table = r.u32().ok_or_else(bad)?;
                    if table != 0 {
                        return err("element segments on other tables are not supported");
                    }
                    let base = read_i32_const(r).ok_or_else(bad)?;
                    r.byte().ok_or_else(bad)?;
                    Some(base)
                }
                _ => return err(format!("element segment kind {flags} is not supported")),
            };
            let mut funcs = Vec::new();
            for _ in 0..r.u32().ok_or_else(bad)? {
                funcs.push(r.u32().ok_or_else(bad)?);
            }
            self.elem_segments.push(ElemSegment { base, funcs });
        }
        Ok(())
    }

    fn parse_data(&mut self, data: &'a [u8]) -> Result<(), String> {
        let mut r = Reader::new(data);
        for _ in 0..r.u32().ok_or_else(bad)? {
            let start = r.pos;
            let flags = r.u32().ok_or_else(bad)?;
            let base = match flags {
                0 => Some(read_i32_const(&mut r).ok_or_else(bad)? as u32),
                1 => None,
                2 => {
                    let memory = r.u32().ok_or_else(bad)?;
                    if memory != 0 {
                        return err("data segments on other memories are not supported");
                    }
                    Some(read_i32_const(&mut r).ok_or_else(bad)? as u32)
                }
                _ => return err(format!("data segment flags {flags} are not supported")),
            };
            let len = r.u32().ok_or_else(bad)? as usize;
            let payload_start = r.pos;
            let bytes = r.bytes(len).ok_or_else(bad)?;
            let raw = &data[start..r.pos];
            self.data_segments.push(DataSegment {
                base,
                data: bytes,
                payload_start,
                raw,
            });
        }
        Ok(())
    }

    fn parse_linking(&mut self, r: &mut Reader<'_>) -> Option<()> {
        if r.u32()? != 2 {
            return None;
        }
        while !r.done() {
            let kind = r.byte()?;
            let len = r.u32()? as usize;
            let body = r.bytes(len)?;
            if kind != 8 {
                continue;
            }
            let mut s = Reader::new(body);
            for _ in 0..s.u32()? {
                let sym_kind = s.byte()?;
                let flags = s.u32()?;
                let undefined = flags & 0x10 != 0;
                let explicit_name = flags & 0x40 != 0;
                match sym_kind {
                    // function, global, tag, table
                    0 | 2 | 4 | 5 => {
                        let index = s.u32()?;
                        if !undefined || explicit_name {
                            s.name()?;
                        }
                        self.symbols.push(if sym_kind == 0 {
                            Symbol::Func(index)
                        } else {
                            Symbol::Other
                        });
                    }
                    1 => {
                        s.name()?;
                        if !undefined {
                            let segment = s.u32()?;
                            let offset = s.u32()?;
                            let size = s.u32()?;
                            self.symbols.push(Symbol::Data(DataSym {
                                segment,
                                offset,
                                size,
                            }));
                        } else {
                            self.symbols.push(Symbol::Other);
                        }
                    }
                    3 => {
                        s.u32()?;
                        self.symbols.push(Symbol::Other);
                    }
                    _ => return None,
                }
            }
        }
        Some(())
    }

    fn func_symbol(&self, symbol: u32) -> Option<u32> {
        match self.symbols.get(symbol as usize) {
            Some(Symbol::Func(f)) => Some(*f),
            _ => None,
        }
    }

    /// Segment and offset of a `reloc.DATA` location.
    fn data_location(&self, offset: u32) -> Option<(usize, u32)> {
        let offset = offset as usize;
        self.data_segments.iter().enumerate().find_map(|(i, seg)| {
            let start = seg.payload_start;
            (offset >= start && offset < start + seg.data.len())
                .then_some((i, (offset - start) as u32))
        })
    }

    fn imported_funcs(&self) -> u32 {
        self.func_import_types.len() as u32
    }

    fn func_type(&self, f: u32) -> u32 {
        let n = self.imported_funcs();
        if f < n {
            self.func_import_types[f as usize]
        } else {
            self.func_types[(f - n) as usize]
        }
    }

    /// Direct callees per defined function, and the relocations per body.
    fn call_graph(&self) -> Result<CallGraph, String> {
        let mut calls = vec![Vec::new(); self.bodies.len()];
        let mut relocs = vec![Vec::new(); self.bodies.len()];
        let mut relocs_sorted = self.code_relocs.clone();
        relocs_sorted.sort_by_key(|r| r.offset);
        let mut b = 0;
        for rel in relocs_sorted {
            let off = rel.offset as usize;
            while b < self.bodies.len() && self.bodies[b].0 + self.bodies[b].1.len() <= off {
                b += 1;
            }
            if b == self.bodies.len() || off < self.bodies[b].0 {
                return err("relocation outside a function body");
            }
            if matches!(rel.ty, R_FUNCTION_INDEX_LEB | R_FUNCTION_INDEX_I32) {
                let Some(f) = self.func_symbol(rel.symbol) else {
                    return err("relocation to an unknown function symbol");
                };
                calls[b].push(f);
            }
            relocs[b].push(rel);
        }
        Ok((calls, relocs))
    }
}

fn limits(r: &mut Reader<'_>) -> Option<()> {
    let flags = r.byte()?;
    r.u32()?;
    if flags & 1 != 0 {
        r.u32()?;
    }
    Some(())
}

/// Skips a constant expression up to and including `end`.
fn skip_const_expr(r: &mut Reader<'_>) -> Option<()> {
    loop {
        match r.byte()? {
            0x0b => return Some(()),
            0x41 | 0x23 | 0xd2 => {
                // i32.const (signed LEB, same length rules), global.get, ref.func
                r.u32_any()?;
            }
            0x42 => {
                r.u64_any()?;
            }
            0x43 => {
                r.bytes(4)?;
            }
            0x44 => {
                r.bytes(8)?;
            }
            0xd0 => {
                r.byte()?;
            }
            0x6a | 0x6b | 0x6c | 0x7c | 0x7d | 0x7e => {}
            _ => return None,
        }
    }
}

/// Reads `i32.const <sleb>; end` for an active segment offset.
fn read_i32_const(r: &mut Reader<'_>) -> Option<i32> {
    if r.byte()? != 0x41 {
        return None;
    }
    let mut result = 0i64;
    let mut shift = 0u32;
    loop {
        let b = r.byte()?;
        result |= i64::from(b & 0x7f) << shift;
        shift += 7;
        if b & 0x80 == 0 {
            if b & 0x40 != 0 {
                result |= !0i64 << shift;
            }
            return (r.byte()? == 0x0b).then_some(result as i32);
        }
        if shift >= 35 {
            return None;
        }
    }
}

fn data_clusters(m: &Module<'_>) -> (Vec<DataCluster>, Vec<Option<usize>>) {
    let mut entries = Vec::new();
    for (symbol, sym) in m.symbols.iter().enumerate() {
        let Symbol::Data(ds) = *sym else {
            continue;
        };
        let Some(seg) = m.data_segments.get(ds.segment as usize) else {
            continue;
        };
        if seg.base.is_none() || ds.size == 0 {
            continue;
        }
        let Some(end) = ds.offset.checked_add(ds.size) else {
            continue;
        };
        if end as usize <= seg.data.len() {
            entries.push((ds.segment as usize, ds.offset, end, symbol));
        }
    }
    entries.sort_unstable();
    let mut clusters: Vec<DataCluster> = Vec::new();
    let mut sym_cluster: Vec<Option<usize>> = vec![None; m.symbols.len()];
    let mut current: Option<(usize, u32, u32, Vec<usize>)> = None;
    for (segment, start, end, symbol) in entries {
        match current.as_mut() {
            Some((cur_seg, _, cur_end, symbols)) if *cur_seg == segment && start < *cur_end => {
                *cur_end = (*cur_end).max(end);
                symbols.push(symbol);
            }
            _ => {
                if let Some((segment, start, end, symbols)) = current.take() {
                    let idx = clusters.len();
                    for symbol in symbols {
                        sym_cluster[symbol] = Some(idx);
                    }
                    clusters.push(DataCluster {
                        segment,
                        start,
                        end,
                    });
                }
                current = Some((segment, start, end, vec![symbol]));
            }
        }
    }
    if let Some((segment, start, end, symbols)) = current {
        let idx = clusters.len();
        for symbol in symbols {
            sym_cluster[symbol] = Some(idx);
        }
        clusters.push(DataCluster {
            segment,
            start,
            end,
        });
    }
    (clusters, sym_cluster)
}

fn signed_leb(r: &mut Reader<'_>) -> Option<i64> {
    let mut result = 0i64;
    let mut shift = 0u32;
    loop {
        let b = r.byte()?;
        result |= i64::from(b & 0x7f) << shift;
        shift += 7;
        if b & 0x80 == 0 {
            if b & 0x40 != 0 && shift < 64 {
                result |= !0i64 << shift;
            }
            return Some(result);
        }
        if shift >= 70 {
            return None;
        }
    }
}

fn parse_relocs(r: &mut Reader<'_>) -> Option<Vec<Reloc>> {
    let count = r.u32()?;
    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let ty = r.byte()?;
        let offset = r.u32()?;
        let symbol = r.u32()?;
        let addend = if matches!(
            ty,
            3 | 4 | 5 | 8 | 9 | 11 | 14 | 15 | 16 | 17 | 21 | 22 | 23 | 25
        ) {
            signed_leb(r)?
        } else {
            0
        };
        out.push(Reloc {
            ty,
            offset,
            symbol,
            addend,
        });
    }
    Some(out)
}

fn cluster_at_segment(clusters: &[DataCluster], segment: usize, offset: u32) -> Option<usize> {
    let idx = clusters
        .partition_point(|c| c.segment < segment || (c.segment == segment && c.start <= offset));
    let idx = idx.checked_sub(1)?;
    let c = &clusters[idx];
    (c.segment == segment && offset < c.end).then_some(idx)
}

fn clusters_in_abs_range(abs: &[(u64, u64, usize)], start: u64, end: u64) -> Vec<usize> {
    let mut idx = abs.partition_point(|&(_, cluster_end, _)| cluster_end <= start);
    let mut out = Vec::new();
    while idx < abs.len() && abs[idx].0 < end {
        out.push(abs[idx].2);
        idx += 1;
    }
    out
}

fn data_symbol_addresses(m: &Module<'_>, ds: DataSym) -> Vec<u64> {
    let mut out = Vec::new();
    if ds.size == 0 {
        if let Some(seg) = m.data_segments.get(ds.segment as usize) {
            if let Some(base) = seg.base {
                if (ds.offset as usize) <= seg.data.len() {
                    out.push(u64::from(base) + u64::from(ds.offset));
                }
            }
        }
        // Linker-defined zero-sized anchors may store an absolute address.
        out.push(u64::from(ds.offset));
    } else if let Some(seg) = m.data_segments.get(ds.segment as usize) {
        if (ds.offset as usize) <= seg.data.len() {
            if let Some(base) = seg.base {
                out.push(u64::from(base) + u64::from(ds.offset));
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn data_reloc_nodes(
    m: &Module<'_>,
    rel: &Reloc,
    sym_cluster: &[Option<usize>],
    abs_clusters: &[(u64, u64, usize)],
) -> Vec<Node> {
    let Some(Symbol::Data(ds)) = m.symbols.get(rel.symbol as usize).copied() else {
        return Vec::new();
    };
    let mut out = BTreeSet::new();
    if let Some(Some(cluster)) = sym_cluster.get(rel.symbol as usize).copied() {
        out.insert(Node::Data(cluster));
    }
    for symbol_addr in data_symbol_addresses(m, ds) {
        let effective = i128::from(symbol_addr) + i128::from(rel.addend);
        if (0..=i128::from(u64::MAX)).contains(&effective) {
            let effective = effective as u64;
            // One access can span up to 16 bytes (v128); keep every cluster it
            // may touch, including for zero-addend relocations.
            for c in clusters_in_abs_range(abs_clusters, effective, effective.saturating_add(16)) {
                out.insert(Node::Data(c));
            }
        }
    }
    out.into_iter().collect()
}

/// Rejects valid-but-ambiguous layouts where active segments overlap and
/// initialization order determines the final table slot or memory bytes.
fn validate_no_overlaps(m: &Module<'_>) -> Result<(), String> {
    let mut ranges = Vec::new();
    for seg in &m.data_segments {
        if let Some(base) = seg.base {
            if !seg.data.is_empty() {
                let start = u64::from(base);
                let end = start.checked_add(seg.data.len() as u64).ok_or_else(bad)?;
                ranges.push((start, end));
            }
        }
    }
    ranges.sort_unstable();
    for pair in ranges.windows(2) {
        if pair[0].1 > pair[1].0 {
            return err("overlapping active data segments are not supported");
        }
    }
    let mut slots = Vec::new();
    for seg in &m.elem_segments {
        if let Some(base) = seg.base {
            let base = i64::from(base);
            if base < 0 {
                return err("negative table offset");
            }
            for i in 0..seg.funcs.len() {
                slots.push(base as u64 + i as u64);
            }
        }
    }
    slots.sort_unstable();
    if slots.windows(2).any(|w| w[0] == w[1]) {
        return err("overlapping active element segments are not supported");
    }
    Ok(())
}

/// Splits `wasm`. Returns `None` when it has no `#[lazy]` entries.
pub(crate) fn split(wasm: &[u8]) -> Result<Option<Split>, String> {
    let m = Module::parse(wasm)?;
    let n_imp = m.imported_funcs();
    let (calls, relocs) = m.call_graph()?;

    // Entries per chunk.
    let mut chunks: BTreeMap<String, Vec<(String, u32)>> = BTreeMap::new();
    for e in m.exports.iter().filter(|e| e.kind == 0) {
        if let Some(rest) = e.name.strip_prefix(ENTRY_PREFIX) {
            let chunk = rest.split('#').next().unwrap_or_default();
            if chunk.is_empty()
                || !chunk
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return err(format!("invalid chunk name in `{}`", e.name));
            }
            if e.index < n_imp {
                return err(format!("`{}` is not a defined function", e.name));
            }
            chunks
                .entry(chunk.to_string())
                .or_default()
                .push((e.name.clone(), e.index));
        }
    }
    if chunks.is_empty() {
        return Ok(None);
    }
    if m.has_data_count {
        return err("bulk-memory data instructions are not supported");
    }
    validate_no_overlaps(&m)?;

    let callees = |f: u32| -> &[u32] {
        if f < n_imp {
            &[]
        } else {
            &calls[(f - n_imp) as usize]
        }
    };

    let (clusters, sym_cluster) = data_clusters(&m);
    let mut abs_clusters: Vec<(u64, u64, usize)> = clusters
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let seg = &m.data_segments[c.segment];
            let base = seg.base?;
            let start = u64::from(base).checked_add(u64::from(c.start))?;
            let end = u64::from(base).checked_add(u64::from(c.end))?;
            Some((start, end, i))
        })
        .collect();
    abs_clusters.sort_unstable();
    let mut deps_func = vec![Vec::new(); m.bodies.len()];
    for (i, rels) in relocs.iter().enumerate() {
        for rel in rels {
            let targets = match rel.ty {
                R_FUNCTION_INDEX_LEB | R_FUNCTION_INDEX_I32 | 1 | 2 | 12 | 18 | 19 | 24 => m
                    .func_symbol(rel.symbol)
                    .map(|f| vec![Node::Func(f)])
                    .unwrap_or_default(),
                3 | 4 | 5 | 11 | 14 | 15 | 16 | 17 | 21 | 23 | 25 => {
                    data_reloc_nodes(&m, rel, &sym_cluster, &abs_clusters)
                }
                _ => Vec::new(),
            };
            deps_func[i].extend(targets);
        }
    }
    let mut deps_data = vec![Vec::new(); clusters.len()];
    let mut main_extra_roots = Vec::new();
    for rel in &m.data_relocs {
        let owner = m
            .data_location(rel.offset)
            .and_then(|(seg, off)| cluster_at_segment(&clusters, seg, off));
        let targets = match rel.ty {
            1 | 2 | 12 | 18 | 19 | 24 => m
                .func_symbol(rel.symbol)
                .map(|f| vec![Node::Func(f)])
                .unwrap_or_default(),
            3 | 4 | 5 | 11 | 14 | 15 | 16 | 17 | 21 | 23 | 25 => {
                data_reloc_nodes(&m, rel, &sym_cluster, &abs_clusters)
            }
            _ => Vec::new(),
        };
        for target in targets {
            match owner {
                Some(c) => deps_data[c].push(target),
                None => main_extra_roots.push(target),
            }
        }
    }

    let empty = BTreeSet::new();
    let closure = |roots: &[Node], stop: &BTreeSet<Node>| -> BTreeSet<Node> {
        let mut set = BTreeSet::new();
        let mut stack = roots.to_vec();
        while let Some(node) = stack.pop() {
            if stop.contains(&node) || !set.insert(node) {
                continue;
            }
            match node {
                Node::Func(f) => {
                    if f < n_imp {
                        set.remove(&node);
                        continue;
                    }
                    if let Some(deps) = deps_func.get((f - n_imp) as usize) {
                        stack.extend(deps.iter().copied());
                    }
                }
                Node::Data(c) => stack.extend(deps_data[c].iter().copied()),
            }
        }
        set
    };

    let mut main_roots = BTreeSet::new();
    for e in m
        .exports
        .iter()
        .filter(|e| e.kind == 0 && !e.name.starts_with(ENTRY_PREFIX))
    {
        main_roots.insert(Node::Func(e.index));
    }
    if let Some(start) = m.start {
        main_roots.insert(Node::Func(start));
    }
    for seg in &m.elem_segments {
        if seg.base.is_none() {
            for &f in &seg.funcs {
                main_roots.insert(Node::Func(f));
            }
        }
    }
    main_roots.extend(main_extra_roots);
    let mut main = closure(&main_roots.iter().copied().collect::<Vec<_>>(), &empty);

    // Per chunk, until no function or data cluster is claimed by two chunks.
    let (members, data_members) = loop {
        let mut members: BTreeMap<&str, BTreeSet<u32>> = BTreeMap::new();
        let mut data_members: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
        for (name, entries) in &chunks {
            let roots: Vec<Node> = entries.iter().map(|e| Node::Func(e.1)).collect();
            let set = closure(&roots, &main);
            let mut funcs = BTreeSet::new();
            let mut data = BTreeSet::new();
            for node in set {
                match node {
                    Node::Func(f) => {
                        funcs.insert(f);
                    }
                    Node::Data(c) => {
                        data.insert(c);
                    }
                }
            }
            members.insert(name.as_str(), funcs);
            data_members.insert(name.as_str(), data);
        }
        let mut seen = BTreeSet::new();
        let mut shared = Vec::new();
        for set in members.values() {
            for &f in set {
                if !seen.insert(Node::Func(f)) {
                    shared.push(Node::Func(f));
                }
            }
        }
        for set in data_members.values() {
            for &c in set {
                if !seen.insert(Node::Data(c)) {
                    shared.push(Node::Data(c));
                }
            }
        }
        if shared.is_empty() {
            break (members, data_members);
        }
        // Shared code or data stays in main, with everything it depends on.
        for node in shared {
            main_roots.insert(node);
        }
        main = closure(&main_roots.iter().copied().collect::<Vec<_>>(), &empty);
    };
    for (name, entries) in &chunks {
        if entries.iter().any(|e| main.contains(&Node::Func(e.1))) {
            return err(format!(
                "a `#[lazy]` function of chunk `{name}` is also called directly"
            ));
        }
    }

    // Main functions that chunks call get table slots after the existing ones.
    let mut shared: Vec<u32> = Vec::new();
    let mut slot_of: BTreeMap<u32, u32> = BTreeMap::new();
    for set in members.values() {
        for &f in set {
            for &c in callees(f) {
                if !set.contains(&c) && !slot_of.contains_key(&c) {
                    slot_of.insert(c, shared.len() as u32);
                    shared.push(c);
                }
            }
        }
    }
    let table_min = table_limits(&m)?;
    let slot_base = table_min;
    let new_table_min = table_min + shared.len() as u32;
    let slot_of: BTreeMap<u32, u32> = slot_of
        .into_iter()
        .map(|(f, index)| (f, slot_base + index))
        .collect();

    let moved: BTreeSet<u32> = members.values().flatten().copied().collect();
    let mut removed: BTreeMap<usize, Vec<(u32, u32)>> = BTreeMap::new();
    for set in data_members.values() {
        for &c in set {
            let cluster = &clusters[c];
            removed
                .entry(cluster.segment)
                .or_default()
                .push((cluster.start, cluster.end));
        }
    }
    let main_wasm = emit_main(&m, &moved, &shared, slot_base, new_table_min, &removed)?;

    let mut out = Vec::new();
    for (name, set) in &members {
        let entries = chunks.get(*name).expect("chunk entries");
        let mut pieces = Vec::new();
        for &c in &data_members[*name] {
            let cluster = &clusters[c];
            let seg = &m.data_segments[cluster.segment];
            let base = seg
                .base
                .expect("active data")
                .checked_add(cluster.start)
                .ok_or_else(bad)?;
            pieces.push(DataPiece {
                base,
                bytes: &seg.data[cluster.start as usize..cluster.end as usize],
            });
        }
        pieces.sort_by_key(|p| p.base);
        let wasm = emit_chunk(&m, set, entries, &relocs, &slot_of, new_table_min, &pieces)?;
        out.push(Chunk {
            name: name.to_string(),
            wasm,
            entries: entries.iter().map(|e| e.0.clone()).collect(),
            functions: set.len(),
        });
    }
    Ok(Some(Split {
        main: main_wasm,
        chunks: out,
    }))
}

/// Copies `wasm` without the `linking` and `reloc.*` sections.
pub(crate) fn strip_link_sections(wasm: &[u8]) -> Result<Vec<u8>, String> {
    let secs = sections(wasm).ok_or_else(bad)?;
    let mut out = b"\0asm\x01\0\0\0".to_vec();
    for s in secs {
        match s.id {
            0 if s.name == "linking" || s.name.starts_with("reloc.") => {}
            0 => custom(&mut out, s.name, s.data),
            id => section(&mut out, id, s.data),
        }
    }
    Ok(out)
}

/// `chunks.json`: chunk files and their `#[lazy]` entries, for preload links.
pub(crate) fn manifest(chunks: &[Chunk]) -> String {
    let body = chunks
        .iter()
        .map(|c| {
            let entries = c
                .entries
                .iter()
                .map(|e| quote(e))
                .collect::<Vec<_>>()
                .join(",");
            format!(
                r#"{}:{{"file":{},"entries":[{entries}]}}"#,
                quote(&c.name),
                quote(&format!("chunks/{}.wasm", c.name))
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"version":1,"chunks":{{{body}}}}}"#)
}

/// Current minimum size of the one funcref table.
fn table_limits(m: &Module<'_>) -> Result<u32, String> {
    let Some((_, _, data)) = m.raw.iter().find(|s| s.0 == 4) else {
        return err("no function table");
    };
    let mut r = Reader::new(data);
    if r.u32().ok_or_else(bad)? != 1 || r.byte().ok_or_else(bad)? != 0x70 {
        return err("expected one funcref table");
    }
    r.byte().ok_or_else(bad)?;
    r.u32().ok_or_else(bad)
}

fn emit_main(
    m: &Module<'_>,
    moved: &BTreeSet<u32>,
    shared: &[u32],
    slot_base: u32,
    table_min: u32,
    data_removed: &BTreeMap<usize, Vec<(u32, u32)>>,
) -> Result<Vec<u8>, String> {
    let n_imp = m.imported_funcs();
    let data_section = emit_main_data(m, data_removed)?;
    let mut out = b"\0asm\x01\0\0\0".to_vec();
    let mut wrote_elem = false;
    for &(id, name, data) in &m.raw {
        match id {
            0 if name == "linking" || name.starts_with("reloc.") => {}
            0 => custom(&mut out, name, data),
            4 => {
                // One funcref table without a maximum, so chunks can grow it.
                let mut t = vec![1, 0x70, 0];
                leb(table_min, &mut t);
                section(&mut out, 4, &t);
            }
            7 => {
                let mut e = Vec::new();
                let kept: Vec<&Export> = m
                    .exports
                    .iter()
                    .filter(|e| !(e.kind == 0 && e.name.starts_with(ENTRY_PREFIX)))
                    .collect();
                let globals = m.globals.len() as u32;
                leb(kept.len() as u32 + globals, &mut e);
                for x in kept {
                    name_bytes(&x.name, &mut e);
                    e.push(x.kind);
                    leb(x.index, &mut e);
                }
                for g in 0..globals {
                    name_bytes(&format!("{GLOBAL_EXPORT}{g}"), &mut e);
                    e.push(3);
                    leb(g, &mut e);
                }
                section(&mut out, 7, &e);
            }
            9 => {
                section(&mut out, 9, &append_elem(data, shared, slot_base)?);
                wrote_elem = true;
            }
            10..=12 if !wrote_elem => {
                section(&mut out, 9, &append_elem(&[0], shared, slot_base)?);
                wrote_elem = true;
                if id == 11 {
                    section(&mut out, 11, &data_section);
                } else {
                    emit_after_elem(&mut out, id, data, m, moved, n_imp);
                }
            }
            11 => section(&mut out, 11, &data_section),
            _ => emit_after_elem(&mut out, id, data, m, moved, n_imp),
        }
    }
    Ok(out)
}

/// Removes moved data clusters from active segments and splits the remaining
/// bytes into active segments at their original memory offsets.
fn emit_main_data(
    m: &Module<'_>,
    removed: &BTreeMap<usize, Vec<(u32, u32)>>,
) -> Result<Vec<u8>, String> {
    if removed.is_empty() {
        return Ok(m
            .raw
            .iter()
            .find(|s| s.0 == 11)
            .map(|s| s.2.to_vec())
            .unwrap_or_else(|| vec![0]));
    }
    let mut pieces: Vec<Vec<u8>> = Vec::new();
    let mut extra: Vec<Vec<u8>> = Vec::new();
    for (idx, seg) in m.data_segments.iter().enumerate() {
        let Some(base) = seg.base else {
            pieces.push(seg.raw.to_vec());
            continue;
        };
        let Some(cuts) = removed.get(&idx) else {
            pieces.push(seg.raw.to_vec());
            continue;
        };
        let mut cuts = cuts.clone();
        cuts.sort_unstable();
        let len = seg.data.len() as u32;
        let mut pos = 0u32;
        let mut ranges = Vec::new();
        for (a, b) in cuts {
            let a = a.min(len);
            let b = b.min(len);
            if b <= pos {
                continue;
            }
            if a > pos {
                ranges.push((pos, a));
            }
            pos = pos.max(b);
        }
        if pos < len {
            ranges.push((pos, len));
        }
        let mut segment_pieces = Vec::new();
        for (a, b) in ranges {
            if b <= a {
                continue;
            }
            let mut piece = Vec::new();
            piece.push(0);
            piece.push(0x41);
            sleb(i64::from(base.saturating_add(a) as i32), &mut piece);
            piece.push(0x0b);
            leb(b - a, &mut piece);
            piece.extend_from_slice(&seg.data[a as usize..b as usize]);
            segment_pieces.push(piece);
        }
        if segment_pieces.is_empty() {
            let mut empty = Vec::new();
            empty.push(0);
            empty.push(0x41);
            sleb(i64::from(base as i32), &mut empty);
            empty.push(0x0b);
            empty.push(0);
            pieces.push(empty);
        } else {
            let mut iter = segment_pieces.into_iter();
            pieces.push(iter.next().expect("one piece"));
            extra.extend(iter);
        }
    }
    pieces.extend(extra);
    let mut out = Vec::new();
    leb(pieces.len() as u32, &mut out);
    for piece in pieces {
        out.extend_from_slice(&piece);
    }
    Ok(out)
}

fn emit_after_elem(
    out: &mut Vec<u8>,
    id: u8,
    data: &[u8],
    m: &Module<'_>,
    moved: &BTreeSet<u32>,
    n_imp: u32,
) {
    if id != 10 {
        section(out, id, data);
        return;
    }
    let mut c = Vec::with_capacity(data.len());
    leb(m.bodies.len() as u32, &mut c);
    for (i, (_, body)) in m.bodies.iter().enumerate() {
        if moved.contains(&(n_imp + i as u32)) {
            // No locals, `unreachable`, `end`.
            c.extend_from_slice(&[3, 0, 0x00, 0x0b]);
        } else {
            leb(body.len() as u32, &mut c);
            c.extend_from_slice(body);
        }
    }
    section(out, 10, &c);
}

/// Adds an active segment at `offset` holding `funcs` to an element section.
/// Moved table functions stay listed here pointing at their `unreachable`
/// stubs; chunks overwrite the same slots when they instantiate, because
/// wasm-bindgen needs the original table entries present in main.
fn append_elem(data: &[u8], funcs: &[u32], offset: u32) -> Result<Vec<u8>, String> {
    let mut r = Reader::new(data);
    let count = r.u32().ok_or_else(bad)?;
    let rest = &data[r.pos..];
    let mut out = Vec::with_capacity(data.len() + funcs.len() * 3 + 8);
    if funcs.is_empty() {
        return Ok(data.to_vec());
    }
    leb(count + 1, &mut out);
    out.extend_from_slice(rest);
    out.push(0);
    out.push(0x41);
    sleb(i64::from(offset as i32), &mut out);
    out.push(0x0b);
    leb(funcs.len() as u32, &mut out);
    for &f in funcs {
        leb(f, &mut out);
    }
    Ok(out)
}

fn emit_chunk(
    m: &Module<'_>,
    set: &BTreeSet<u32>,
    entries: &[(String, u32)],
    relocs: &[Vec<Reloc>],
    slot_of: &BTreeMap<u32, u32>,
    table_min: u32,
    data_pieces: &[DataPiece<'_>],
) -> Result<Vec<u8>, String> {
    let n_imp = m.imported_funcs();
    let own: Vec<u32> = set.iter().copied().collect();
    let local_of: BTreeMap<u32, u32> = own
        .iter()
        .enumerate()
        .map(|(i, &f)| (f, i as u32))
        .collect();
    // Stubs for the main functions this chunk calls.
    let mut stubs: Vec<u32> = Vec::new();
    let mut stub_of: BTreeMap<u32, u32> = BTreeMap::new();
    for &f in &own {
        for rel in &relocs[(f - n_imp) as usize] {
            if !matches!(rel.ty, R_FUNCTION_INDEX_LEB | R_FUNCTION_INDEX_I32) {
                continue;
            }
            let target = m.func_symbol(rel.symbol).expect("function symbol");
            if !local_of.contains_key(&target) && !stub_of.contains_key(&target) {
                stub_of.insert(target, own.len() as u32 + stubs.len() as u32);
                stubs.push(target);
            }
        }
    }

    let mut out = b"\0asm\x01\0\0\0".to_vec();
    let types = m.raw.iter().find(|s| s.0 == 1).map(|s| s.2).unwrap_or(&[0]);
    section(&mut out, 1, types);

    // Imports: memory, table, every global in order.
    let mut imp = Vec::new();
    leb(2 + m.globals.len() as u32, &mut imp);
    let (flags, min, max) = m.memory.expect("memory checked");
    name_bytes("main", &mut imp);
    name_bytes("memory", &mut imp);
    imp.push(2);
    imp.push(flags & 1);
    leb(min, &mut imp);
    if let Some(max) = max.filter(|_| flags & 1 != 0) {
        leb(max, &mut imp);
    }
    name_bytes("main", &mut imp);
    name_bytes("__lumivy_table", &mut imp);
    imp.extend_from_slice(&[1, 0x70, 0]);
    leb(table_min, &mut imp);
    for (g, &(ty, mutable)) in m.globals.iter().enumerate() {
        name_bytes("main", &mut imp);
        name_bytes(&format!("{GLOBAL_EXPORT}{g}"), &mut imp);
        imp.extend_from_slice(&[3, ty, u8::from(mutable)]);
    }
    section(&mut out, 2, &imp);

    let mut funcs = Vec::new();
    leb((own.len() + stubs.len()) as u32, &mut funcs);
    for &f in own.iter().chain(&stubs) {
        leb(m.func_type(f), &mut funcs);
    }
    section(&mut out, 3, &funcs);

    let mut ex = Vec::new();
    leb(entries.len() as u32, &mut ex);
    for (name, f) in entries {
        name_bytes(name, &mut ex);
        ex.push(0);
        leb(local_of[f], &mut ex);
    }
    section(&mut out, 7, &ex);

    let mut elem_entries = Vec::new();
    for seg in &m.elem_segments {
        let Some(base) = seg.base else {
            continue;
        };
        for (i, &f) in seg.funcs.iter().enumerate() {
            let Some(&local) = local_of.get(&f) else {
                continue;
            };
            let slot = i64::from(base)
                .checked_add(i as i64)
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(bad)?;
            elem_entries.push((slot, local));
        }
    }
    if !elem_entries.is_empty() {
        let mut el = Vec::new();
        leb(elem_entries.len() as u32, &mut el);
        for (slot, local) in elem_entries {
            el.push(0);
            el.push(0x41);
            sleb(i64::from(slot as i32), &mut el);
            el.push(0x0b);
            leb(1, &mut el);
            leb(local, &mut el);
        }
        section(&mut out, 9, &el);
    }

    let mut code = Vec::new();
    leb((own.len() + stubs.len()) as u32, &mut code);
    for &f in &own {
        let (start, body) = m.bodies[(f - n_imp) as usize];
        let mut body = body.to_vec();
        for rel in &relocs[(f - n_imp) as usize] {
            let at = rel.offset as usize - start;
            match rel.ty {
                R_FUNCTION_INDEX_LEB => {
                    let target = m.func_symbol(rel.symbol).expect("function symbol");
                    let new = local_of
                        .get(&target)
                        .or_else(|| stub_of.get(&target))
                        .copied()
                        .expect("callee mapped");
                    patch_leb5(&mut body, at, new)?;
                }
                R_FUNCTION_INDEX_I32 => {
                    return err("FUNCTION_INDEX_I32 relocation in code is not supported");
                }
                _ => {}
            }
        }
        leb(body.len() as u32, &mut code);
        code.extend_from_slice(&body);
    }
    for &target in &stubs {
        let ty = m.func_type(target);
        let params = param_count(m, ty)?;
        let mut body = vec![0];
        for p in 0..params {
            body.push(0x20);
            leb(p, &mut body);
        }
        body.push(0x41);
        sleb(i64::from(slot_of[&target] as i32), &mut body);
        body.push(0x11);
        leb(ty, &mut body);
        body.push(0);
        body.push(0x0b);
        leb(body.len() as u32, &mut code);
        code.extend_from_slice(&body);
    }
    section(&mut out, 10, &code);
    if !data_pieces.is_empty() {
        let mut ds = Vec::new();
        leb(data_pieces.len() as u32, &mut ds);
        for piece in data_pieces {
            ds.push(0);
            ds.push(0x41);
            sleb(i64::from(piece.base as i32), &mut ds);
            ds.push(0x0b);
            leb(piece.bytes.len() as u32, &mut ds);
            ds.extend_from_slice(piece.bytes);
        }
        section(&mut out, 11, &ds);
    }
    // wasm-opt reads the enabled features from here.
    if let Some(&(_, name, data)) = m.raw.iter().find(|s| s.0 == 0 && s.1 == "target_features") {
        custom(&mut out, name, data);
    }
    Ok(out)
}

fn param_count(m: &Module<'_>, ty: u32) -> Result<u32, String> {
    let types = m
        .raw
        .iter()
        .find(|s| s.0 == 1)
        .map(|s| s.2)
        .ok_or_else(bad)?;
    let mut r = Reader::new(types);
    let count = r.u32().ok_or_else(bad)?;
    for i in 0..count {
        if r.byte().ok_or_else(bad)? != 0x60 {
            return err("unsupported type section entry");
        }
        let params = r.u32().ok_or_else(bad)?;
        r.bytes(params as usize).ok_or_else(bad)?;
        let results = r.u32().ok_or_else(bad)?;
        r.bytes(results as usize).ok_or_else(bad)?;
        if i == ty {
            return Ok(params);
        }
    }
    Err(bad())
}

/// Overwrites the 5-byte padded LEB at `at` with `value`.
fn patch_leb5(body: &mut [u8], at: usize, value: u32) -> Result<(), String> {
    let slot = body.get_mut(at..at + 5).ok_or_else(bad)?;
    if slot[..4].iter().any(|b| b & 0x80 == 0) {
        return err("relocated index is not a padded 5-byte LEB");
    }
    for (i, b) in slot.iter_mut().enumerate() {
        let part = ((value >> (7 * i)) & 0x7f) as u8;
        *b = if i < 4 { part | 0x80 } else { part };
    }
    Ok(())
}

fn leb(mut v: u32, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn sleb(mut v: i64, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if (v == 0 && b & 0x40 == 0) || (v == -1 && b & 0x40 != 0) {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn name_bytes(s: &str, out: &mut Vec<u8>) {
    leb(s.len() as u32, out);
    out.extend_from_slice(s.as_bytes());
}

fn section(out: &mut Vec<u8>, id: u8, data: &[u8]) {
    out.push(id);
    leb(data.len() as u32, out);
    out.extend_from_slice(data);
}

fn custom(out: &mut Vec<u8>, name: &str, data: &[u8]) {
    let mut body = Vec::with_capacity(name.len() + 5 + data.len());
    name_bytes(name, &mut body);
    body.extend_from_slice(data);
    section(out, 0, &body);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_lebs() {
        let mut v = Vec::new();
        sleb(64, &mut v);
        assert_eq!(v, [0xc0, 0x00]);
        v.clear();
        sleb(-1, &mut v);
        assert_eq!(v, [0x7f]);
        let mut body = vec![0x80, 0x80, 0x80, 0x80, 0x00];
        patch_leb5(&mut body, 0, 300).unwrap();
        let mut r = Reader::new(&body);
        assert_eq!(r.u32(), Some(300));
        assert!(patch_leb5(&mut [1, 0, 0, 0, 0], 0, 1).is_err());
    }

    fn padded(v: u32, out: &mut Vec<u8>) {
        for i in 0..5 {
            let part = ((v >> (7 * i)) & 0x7f) as u8;
            out.push(if i < 4 { part | 0x80 } else { part });
        }
    }

    /// `main` (0) calls `shared` (2); the lazy entry (1) calls `shared` and
    /// `only_lazy` (3); `pointer` (4) sits in the table.
    fn module(with_relocs: bool) -> Vec<u8> {
        let mut m = b"\0asm\x01\0\0\0".to_vec();
        section(&mut m, 1, &[1, 0x60, 0, 0]);
        section(&mut m, 3, &[5, 0, 0, 0, 0, 0]);
        section(&mut m, 4, &[1, 0x70, 1, 2, 2]);
        section(&mut m, 5, &[1, 0, 1]);
        section(&mut m, 6, &[1, 0x7f, 1, 0x41, 0x10, 0x0b]);
        let mut ex = Vec::new();
        leb(2, &mut ex);
        name_bytes("main", &mut ex);
        ex.extend_from_slice(&[0, 0]);
        name_bytes("__lumivy_lazy#report#app::report", &mut ex);
        ex.extend_from_slice(&[0, 1]);
        section(&mut m, 7, &ex);
        section(&mut m, 9, &[1, 0, 0x41, 1, 0x0b, 1, 4]);

        let mut code = vec![5];
        let mut relocs = Vec::new();
        let bodies: [&[u32]; 5] = [&[2], &[2, 3], &[], &[], &[]];
        for calls in bodies {
            let mut body = vec![0];
            let mut at = Vec::new();
            for &c in calls {
                body.push(0x10);
                at.push(body.len());
                padded(c, &mut body);
            }
            body.push(0x0b);
            leb(body.len() as u32, &mut code);
            let start = code.len();
            for (off, &c) in at.iter().zip(calls) {
                relocs.push(((start + off) as u32, c));
            }
            code.extend_from_slice(&body);
        }
        section(&mut m, 10, &code);
        if with_relocs {
            let mut syms = Vec::new();
            leb(5, &mut syms);
            for i in 0..5u32 {
                syms.extend_from_slice(&[0, 0]);
                leb(i, &mut syms);
                name_bytes(&format!("f{i}"), &mut syms);
            }
            let mut linking = vec![2, 8];
            leb(syms.len() as u32, &mut linking);
            linking.extend_from_slice(&syms);
            custom(&mut m, "linking", &linking);
            let mut rel = Vec::new();
            leb(7, &mut rel); // code is the 8th section
            leb(relocs.len() as u32, &mut rel);
            for (off, sym) in relocs {
                rel.push(R_FUNCTION_INDEX_LEB);
                leb(off, &mut rel);
                leb(sym, &mut rel);
            }
            custom(&mut m, "reloc.CODE", &rel);
        }
        m
    }

    /// Lazy entry (`1`) uses data (`5`) whose vtable points at the
    /// address-taken `pointer` (`4`); main (`0`) uses its own data (`6`).
    fn table_and_data_module(with_relocs: bool, main_table_ref: bool) -> Vec<u8> {
        let mut m = b"\0asm\x01\0\0\0".to_vec();
        section(&mut m, 1, &[1, 0x60, 0, 0]);
        section(&mut m, 3, &[5, 0, 0, 0, 0, 0]);
        section(&mut m, 4, &[1, 0x70, 0, 2]);
        section(&mut m, 5, &[1, 0, 1]);
        let mut ex = Vec::new();
        leb(2, &mut ex);
        name_bytes("main", &mut ex);
        ex.extend_from_slice(&[0, 0]);
        name_bytes("__lumivy_lazy#report#app::report", &mut ex);
        ex.extend_from_slice(&[0, 1]);
        section(&mut m, 7, &ex);
        section(&mut m, 9, &[1, 0, 0x41, 1, 0x0b, 1, 4]);

        let mut code = vec![5];
        let mut relocs = Vec::new();
        for index in 0..5u32 {
            let start = code.len();
            let mut body = vec![0];
            match index {
                0 => {
                    body.push(0x10);
                    let at = body.len();
                    padded(2, &mut body);
                    relocs.push((R_FUNCTION_INDEX_LEB, (start + at) as u32, 2, None));
                    body.push(0x41);
                    let at = body.len();
                    padded(0, &mut body);
                    relocs.push((4, (start + at) as u32, 6, Some(0)));
                    body.push(0x1a);
                    if main_table_ref {
                        body.push(0x41);
                        let at = body.len();
                        padded(0, &mut body);
                        relocs.push((1, (start + at) as u32, 4, None));
                        body.push(0x1a);
                    }
                }
                1 => {
                    body.push(0x41);
                    let at = body.len();
                    padded(0, &mut body);
                    relocs.push((4, (start + at) as u32, 5, Some(0)));
                    body.push(0x1a);
                }
                _ => {}
            }
            body.push(0x0b);
            leb(body.len() as u32, &mut code);
            code.extend_from_slice(&body);
        }
        section(&mut m, 10, &code);

        let mut data = Vec::new();
        leb(1, &mut data);
        data.push(0);
        data.push(0x41);
        sleb(1024, &mut data);
        data.push(0x0b);
        leb(8, &mut data);
        let data_payload = data.len() as u32;
        data.extend_from_slice(&[1, 0, 0, 0, 1, 2, 3, 4]);
        section(&mut m, 11, &data);

        if with_relocs {
            let mut syms = Vec::new();
            leb(7, &mut syms);
            for i in 0..5u32 {
                syms.extend_from_slice(&[0, 0]);
                leb(i, &mut syms);
                name_bytes(&format!("f{i}"), &mut syms);
            }
            for (name, off) in [("lazy_data", 0), ("main_data", 4)] {
                syms.push(1);
                leb(0, &mut syms);
                name_bytes(name, &mut syms);
                leb(0, &mut syms);
                leb(off, &mut syms);
                leb(4, &mut syms);
            }
            let mut linking = vec![2, 8];
            leb(syms.len() as u32, &mut linking);
            linking.extend_from_slice(&syms);
            custom(&mut m, "linking", &linking);

            // Sections: type, func, table, memory, export, elem, code, data.
            let mut rel = Vec::new();
            leb(6, &mut rel);
            leb(relocs.len() as u32, &mut rel);
            for (ty, off, sym, add) in &relocs {
                rel.push(*ty);
                leb(*off, &mut rel);
                leb(*sym, &mut rel);
                if let Some(add) = add {
                    leb(*add, &mut rel);
                }
            }
            custom(&mut m, "reloc.CODE", &rel);
            let mut rel = Vec::new();
            leb(7, &mut rel);
            leb(1, &mut rel);
            rel.push(2);
            leb(data_payload, &mut rel);
            leb(4, &mut rel);
            custom(&mut m, "reloc.DATA", &rel);
        }
        m
    }

    #[test]
    fn moves_address_taken_function_and_data_only_used_by_lazy() {
        let out = split(&table_and_data_module(true, false)).unwrap().unwrap();
        assert_eq!(out.chunks.len(), 1);
        let chunk = &out.chunks[0];
        assert_eq!(chunk.name, "report");
        assert_eq!(chunk.functions, 2, "entry and address-taken pointer");

        let main = &out.main;
        let code = section_data(main, 10);
        let mut r = Reader::new(&code);
        assert_eq!(r.u32(), Some(5));
        let bodies: Vec<&[u8]> = (0..5)
            .map(|_| {
                let len = r.u32().unwrap() as usize;
                r.bytes(len).unwrap()
            })
            .collect();
        assert_eq!(bodies[1], [0, 0, 0x0b], "lazy entry stubbed");
        assert_eq!(bodies[4], [0, 0, 0x0b], "table function stubbed");
        assert_ne!(bodies[0], [0, 0, 0x0b], "main stays");

        assert_eq!(
            section_data(main, 9),
            [1, 0, 0x41, 1, 0x0b, 1, 4],
            "wasm-bindgen keeps the original table entry"
        );
        let mut expected = vec![1, 0, 0x41];
        sleb(1028, &mut expected);
        expected.extend_from_slice(&[0x0b, 4, 1, 2, 3, 4]);
        assert_eq!(section_data(main, 11), expected, "main data kept");

        assert_eq!(
            section_data(&chunk.wasm, 9),
            [1, 0, 0x41, 1, 0x0b, 1, 1],
            "chunk writes pointer into table slot 1"
        );
        let mut expected = vec![1, 0, 0x41];
        sleb(1024, &mut expected);
        expected.extend_from_slice(&[0x0b, 4, 1, 0, 0, 0]);
        assert_eq!(section_data(&chunk.wasm, 11), expected, "chunk data moved");
    }

    fn data_module<'a>(data_segments: Vec<DataSegment<'a>>, symbols: Vec<Symbol>) -> Module<'a> {
        Module {
            raw: Vec::new(),
            func_import_types: Vec::new(),
            imported_globals: 0,
            imported_tables: 0,
            imported_memories: 0,
            func_types: Vec::new(),
            bodies: Vec::new(),
            exports: Vec::new(),
            start: None,
            elem_segments: Vec::new(),
            data_segments,
            data_relocs: Vec::new(),
            globals: Vec::new(),
            memory: None,
            symbols,
            code_relocs: Vec::new(),
            has_data_count: false,
        }
    }

    #[test]
    fn relocation_addend_retains_the_effective_data_cluster() {
        let bytes = [0u8; 8];
        let m = data_module(
            vec![DataSegment {
                base: Some(0x1000),
                data: &bytes,
                payload_start: 0,
                raw: &[],
            }],
            vec![
                Symbol::Data(DataSym {
                    segment: 0,
                    offset: 0,
                    size: 4,
                }),
                Symbol::Data(DataSym {
                    segment: 0,
                    offset: 4,
                    size: 4,
                }),
                Symbol::Data(DataSym {
                    segment: 0,
                    offset: 2,
                    size: 0,
                }),
            ],
        );
        let sym_cluster = [Some(0), Some(1), None];
        let abs = [(0x1000u64, 0x1004u64, 0usize), (0x1004, 0x1008, 1)];
        for (symbol, addend) in [(0, 4), (0, 2), (0, 0), (2, 0)] {
            let rel = Reloc {
                ty: 4,
                offset: 0,
                symbol,
                addend,
            };
            assert_eq!(
                data_reloc_nodes(&m, &rel, &sym_cluster, &abs),
                vec![Node::Data(0), Node::Data(1)],
                "symbol {symbol} addend {addend}"
            );
        }
    }

    #[test]
    fn zero_sized_anchor_keeps_both_address_interpretations() {
        let bytes = vec![0u8; 0x2000];
        let m = data_module(
            vec![DataSegment {
                base: Some(0x1000),
                data: &bytes,
                payload_start: 0,
                raw: &[],
            }],
            Vec::new(),
        );
        let addresses = data_symbol_addresses(
            &m,
            DataSym {
                segment: 0,
                offset: 0x1004,
                size: 0,
            },
        );
        assert_eq!(addresses, vec![0x1004, 0x2004]);
    }

    #[test]
    fn main_data_keeps_original_segment_indices_when_splitting() {
        let active = [1u8, 2, 3, 4];
        let raw = [1u8, 3, 9, 9, 9];
        let m = data_module(
            vec![
                DataSegment {
                    base: Some(0x1000),
                    data: &active,
                    payload_start: 0,
                    raw: &[],
                },
                DataSegment {
                    base: None,
                    data: &[9, 9, 9],
                    payload_start: 0,
                    raw: &raw,
                },
            ],
            Vec::new(),
        );
        let mut removed = BTreeMap::new();
        removed.insert(0, vec![(1, 3)]);
        let data = emit_main_data(&m, &removed).unwrap();
        let mut r = Reader::new(&data);
        assert_eq!(r.u32(), Some(3), "original passive index preserved");
        assert_eq!(r.u32(), Some(0));
        assert_eq!(read_i32_const(&mut r), Some(0x1000));
        let len = r.u32().unwrap() as usize;
        assert_eq!(r.bytes(len).unwrap(), [1]);
        for _ in 0..raw.len() {
            r.byte().unwrap();
        }
        assert_eq!(r.u32(), Some(0));
        assert_eq!(read_i32_const(&mut r), Some(0x1003));
        let len = r.u32().unwrap() as usize;
        assert_eq!(r.bytes(len).unwrap(), [4]);
    }

    #[test]
    fn high_memory_addresses_encode_as_signed_i32() {
        let bytes = [1u8, 2];
        let m = data_module(
            vec![DataSegment {
                base: Some(0x8000_0000),
                data: &bytes,
                payload_start: 0,
                raw: &[],
            }],
            Vec::new(),
        );
        let mut removed = BTreeMap::new();
        removed.insert(0, vec![(0, 1)]);
        let data = emit_main_data(&m, &removed).unwrap();
        let mut expected = vec![1, 0, 0x41];
        sleb(i64::from(0x8000_0001u32 as i32), &mut expected);
        expected.extend_from_slice(&[0x0b, 1, 2]);
        assert_eq!(data, expected);
    }

    #[test]
    fn overlapping_active_segments_are_rejected() {
        let a = [0u8; 4];
        let b = [0u8; 4];
        let m = data_module(
            vec![
                DataSegment {
                    base: Some(100),
                    data: &a,
                    payload_start: 0,
                    raw: &[],
                },
                DataSegment {
                    base: Some(102),
                    data: &b,
                    payload_start: 0,
                    raw: &[],
                },
            ],
            Vec::new(),
        );
        assert!(validate_no_overlaps(&m)
            .unwrap_err()
            .contains("overlapping active data"));
    }

    #[test]
    fn main_table_reference_keeps_address_taken_function_in_main() {
        let out = split(&table_and_data_module(true, true)).unwrap().unwrap();
        let chunk = &out.chunks[0];
        assert_eq!(chunk.functions, 1, "only the entry moves");
        assert!(
            sections(&chunk.wasm).unwrap().iter().all(|s| s.id != 9),
            "no table slot is written by the chunk"
        );
        let main = &out.main;
        let code = section_data(main, 10);
        let mut r = Reader::new(&code);
        assert_eq!(r.u32(), Some(5));
        let mut bodies = Vec::new();
        for _ in 0..5 {
            let len = r.u32().unwrap() as usize;
            bodies.push(r.bytes(len).unwrap().to_vec());
        }
        assert_ne!(bodies[4], [0, 0, 0x0b], "pointer stays in main");
        assert_eq!(section_data(main, 9), [1, 0, 0x41, 1, 0x0b, 1, 4]);
        let mut expected = vec![1, 0, 0x41];
        sleb(1028, &mut expected);
        expected.extend_from_slice(&[0x0b, 4, 1, 2, 3, 4]);
        assert_eq!(section_data(main, 11), expected);
    }

    fn section_data(wasm: &[u8], id: u8) -> Vec<u8> {
        sections(wasm)
            .unwrap()
            .into_iter()
            .find(|s| s.id == id)
            .unwrap()
            .data
            .to_vec()
    }

    #[test]
    fn moves_lazy_only_code_into_a_chunk() {
        let out = split(&module(true)).unwrap().unwrap();
        assert_eq!(out.chunks.len(), 1);
        let chunk = &out.chunks[0];
        assert_eq!(chunk.name, "report");
        assert_eq!(chunk.functions, 2);
        assert_eq!(chunk.entries, ["__lumivy_lazy#report#app::report"]);

        // Main: entry export gone, globals exported, lazy bodies stubbed,
        // `shared` in a new table slot after the two existing ones.
        let main = &out.main;
        let exports = section_data(main, 7);
        assert!(!exports.windows(14).any(|w| w == b"__lumivy_lazy#"));
        assert!(exports.windows(11).any(|w| w == b"__lumivy_g0"));
        assert_eq!(section_data(main, 4), [1, 0x70, 0, 3]);
        assert_eq!(
            section_data(main, 9),
            [2, 0, 0x41, 1, 0x0b, 1, 4, 0, 0x41, 2, 0x0b, 1, 2]
        );
        let code = section_data(main, 10);
        let mut r = Reader::new(&code);
        let bodies: Vec<&[u8]> = (0..r.u32().unwrap())
            .map(|_| {
                let len = r.u32().unwrap() as usize;
                r.bytes(len).unwrap()
            })
            .collect();
        assert_eq!(bodies[1], [0, 0, 0x0b]);
        assert_eq!(bodies[3], [0, 0, 0x0b]);
        assert_eq!(bodies[2], [0, 0x0b]);
        assert_eq!(bodies[0].len(), 8);
        assert!(sections(main).unwrap().iter().all(|s| s.name != "linking"));

        // Chunk: own functions 0 (entry) and 1 (`only_lazy`), stub 2 for
        // `shared`, which calls table slot 2.
        let code = section_data(&chunk.wasm, 10);
        let mut r = Reader::new(&code);
        assert_eq!(r.u32(), Some(3));
        let len = r.u32().unwrap() as usize;
        let entry = r.bytes(len).unwrap();
        let mut calls = Reader::new(&entry[2..]);
        assert_eq!(calls.u32(), Some(2));
        calls.byte();
        assert_eq!(calls.u32(), Some(1));
        let len = r.u32().unwrap() as usize;
        r.bytes(len).unwrap();
        let len = r.u32().unwrap() as usize;
        let stub = r.bytes(len).unwrap();
        assert_eq!(stub, [0, 0x41, 2, 0x11, 0, 0, 0x0b]);
        let imports = section_data(&chunk.wasm, 2);
        assert!(imports.windows(14).any(|w| w == b"__lumivy_table"));
    }

    #[test]
    fn requires_relocations() {
        let e = split(&module(false)).err().unwrap();
        assert!(e.contains("--emit-relocs"), "{e}");
    }

    #[test]
    fn strips_link_sections_and_writes_a_manifest() {
        let stripped = strip_link_sections(&module(true)).unwrap();
        assert!(sections(&stripped).unwrap().iter().all(|s| s.id != 0));
        let m = manifest(&[Chunk {
            name: "report".into(),
            wasm: Vec::new(),
            entries: vec!["e#1".into()],
            functions: 1,
        }]);
        assert_eq!(
            m,
            r#"{"version":1,"chunks":{"report":{"file":"chunks/report.wasm","entries":["e#1"]}}}"#
        );
    }
}
