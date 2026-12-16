//! Minimal WebAssembly reader: sections, function bodies and the `name`
//! section. Enough to show where the bytes of a bundle go.

use crate::demangle::{crate_name, demangle};

/// One top-level section. `name` is set for custom sections.
pub(crate) struct Section<'a> {
    pub(crate) id: u8,
    pub(crate) name: &'a str,
    pub(crate) data: &'a [u8],
}

pub(crate) struct Reader<'a> {
    pub(crate) data: &'a [u8],
    pub(crate) pos: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    pub(crate) fn done(&self) -> bool {
        self.pos >= self.data.len()
    }

    pub(crate) fn byte(&mut self) -> Option<u8> {
        let b = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    pub(crate) fn u32(&mut self) -> Option<u32> {
        let mut result = 0u32;
        for shift in (0..35).step_by(7) {
            let b = self.byte()?;
            result |= u32::from(b & 0x7f).checked_shl(shift)?;
            if b & 0x80 == 0 {
                return Some(result);
            }
        }
        None
    }

    /// Skips a signed or unsigned LEB of up to 32 bits.
    pub(crate) fn u32_any(&mut self) -> Option<()> {
        self.skip_leb(5)
    }

    /// Skips a signed or unsigned LEB of up to 64 bits.
    pub(crate) fn u64_any(&mut self) -> Option<()> {
        self.skip_leb(10)
    }

    fn skip_leb(&mut self, max: usize) -> Option<()> {
        for _ in 0..max {
            if self.byte()? & 0x80 == 0 {
                return Some(());
            }
        }
        None
    }

    pub(crate) fn bytes(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(len)?;
        let out = self.data.get(self.pos..end)?;
        self.pos = end;
        Some(out)
    }

    pub(crate) fn name(&mut self) -> Option<&'a str> {
        let len = self.u32()? as usize;
        std::str::from_utf8(self.bytes(len)?).ok()
    }
}

/// Splits a module into its sections.
pub(crate) fn sections(module: &[u8]) -> Option<Vec<Section<'_>>> {
    if module.get(..8)? != b"\0asm\x01\0\0\0" {
        return None;
    }
    let mut r = Reader::new(&module[8..]);
    let mut out = Vec::new();
    while !r.done() {
        let id = r.byte()?;
        let len = r.u32()? as usize;
        let mut body = Reader::new(r.bytes(len)?);
        let name = if id == 0 { body.name()? } else { "" };
        out.push(Section {
            id,
            name,
            data: &body.data[body.pos..],
        });
    }
    Some(out)
}

/// Code bytes per function, with the function's name when known.
pub(crate) struct Breakdown {
    pub(crate) total: u64,
    pub(crate) code: u64,
    pub(crate) data: u64,
    /// `wasm-bindgen` descriptor functions, which `wasm-bindgen` removes.
    pub(crate) descriptors: u64,
    /// `(name, bytes)`, largest first, without descriptors.
    pub(crate) functions: Vec<(String, u64)>,
}

impl Breakdown {
    pub(crate) fn read(module: &[u8]) -> Option<Self> {
        let sections = sections(module)?;
        let mut imported = 0u32;
        let mut bodies: Vec<u64> = Vec::new();
        let mut names: Vec<(u32, &str)> = Vec::new();
        let (mut code, mut data) = (0u64, 0u64);
        for s in &sections {
            match s.id {
                2 => imported = count_func_imports(s.data)?,
                10 => {
                    code = s.data.len() as u64;
                    let mut r = Reader::new(s.data);
                    for _ in 0..r.u32()? {
                        let len = r.u32()?;
                        r.bytes(len as usize)?;
                        bodies.push(u64::from(len));
                    }
                }
                11 => data = s.data.len() as u64,
                0 if s.name == "name" => names = function_names(s.data).unwrap_or_default(),
                _ => {}
            }
        }
        let mut functions: Vec<(String, u64)> = bodies
            .iter()
            .enumerate()
            .map(|(i, &len)| {
                let index = imported + i as u32;
                let name = names
                    .binary_search_by_key(&index, |&(k, _)| k)
                    .map_or_else(|_| format!("func[{index}]"), |p| demangle(names[p].1));
                (name, len)
            })
            .collect();
        let mut descriptors = 0;
        functions.retain(|(name, len)| {
            let keep = !name.starts_with("__wbindgen_describe");
            if !keep {
                descriptors += len;
            }
            keep
        });
        functions.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        Some(Self {
            total: module.len() as u64,
            code,
            data,
            descriptors,
            functions,
        })
    }

    /// Code bytes per crate, largest first.
    pub(crate) fn crates(&self) -> Vec<(String, u64)> {
        let mut out: Vec<(String, u64)> = Vec::new();
        for (name, len) in &self.functions {
            let krate = crate_of(name);
            match out.iter_mut().find(|(k, _)| k == krate) {
                Some(entry) => entry.1 += len,
                None => out.push((krate.to_string(), *len)),
            }
        }
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    }
}

fn count_func_imports(data: &[u8]) -> Option<u32> {
    let mut r = Reader::new(data);
    let mut funcs = 0;
    for _ in 0..r.u32()? {
        r.name()?;
        r.name()?;
        match r.byte()? {
            0 => {
                r.u32()?;
                funcs += 1;
            }
            1 => {
                r.byte()?;
                limits(&mut r)?;
            }
            2 => limits(&mut r)?,
            3 => {
                r.byte()?;
                r.byte()?;
            }
            4 => {
                r.byte()?;
                r.u32()?;
            }
            _ => return None,
        }
    }
    Some(funcs)
}

fn limits(r: &mut Reader<'_>) -> Option<()> {
    let flags = r.byte()?;
    r.u32()?;
    if flags & 1 != 0 {
        r.u32()?;
    }
    Some(())
}

/// Function names from the `name` section, sorted by index.
fn function_names(data: &[u8]) -> Option<Vec<(u32, &str)>> {
    let mut r = Reader::new(data);
    while !r.done() {
        let id = r.byte()?;
        let len = r.u32()? as usize;
        let body = r.bytes(len)?;
        if id == 1 {
            let mut m = Reader::new(body);
            let count = m.u32()?;
            let mut out = Vec::with_capacity(count as usize);
            for _ in 0..count {
                out.push((m.u32()?, m.name()?));
            }
            out.sort_unstable_by_key(|&(i, _)| i);
            return Some(out);
        }
    }
    None
}

/// Crate a demangled or legacy mangled Rust symbol belongs to.
pub(crate) fn crate_of(name: &str) -> &str {
    if let Some(rest) = name.strip_prefix("_ZN") {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let len = rest[..digits].parse::<usize>().unwrap_or(0);
        return rest.get(digits..digits + len).unwrap_or("?");
    }
    let mut s = name;
    while let Some(rest) = s.strip_prefix('<') {
        s = rest.trim_start_matches('&').trim_start_matches("mut ");
        s = s.trim_start_matches("dyn ");
    }
    match crate_name(s) {
        Some(k) => k,
        None if name.starts_with("func[") => "(unnamed)",
        None => "(other)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn section(id: u8, body: &[u8], out: &mut Vec<u8>) {
        out.push(id);
        leb(body.len() as u32, out);
        out.extend_from_slice(body);
    }

    #[test]
    fn reads_bodies_and_names() {
        let mut m = b"\0asm\x01\0\0\0".to_vec();
        // One imported function `env.f`.
        section(2, &[1, 3, b'e', b'n', b'v', 1, b'f', 0, 0], &mut m);
        // Two bodies of 3 and 1 bytes.
        section(10, &[2, 2, 0, 0x0b, 0, 0x0b], &mut m);
        let mut names = vec![4, b'n', b'a', b'm', b'e'];
        let mut sub = vec![2];
        for (i, n) in [(1u32, "app::big"), (2, "<core::fmt::X as T>::f")] {
            leb(i, &mut sub);
            leb(n.len() as u32, &mut sub);
            sub.extend_from_slice(n.as_bytes());
        }
        names.push(1);
        leb(sub.len() as u32, &mut names);
        names.extend_from_slice(&sub);
        section(0, &names, &mut m);

        let b = Breakdown::read(&m).unwrap();
        assert_eq!(b.functions[0], ("app::big".to_string(), 2));
        assert_eq!(b.functions[1].1, 0);
        assert_eq!(b.crates()[0], ("app".to_string(), 2));
        assert_eq!(b.crates()[1].0, "core");
    }

    #[test]
    fn finds_crate_names() {
        assert_eq!(crate_of("lumivy_web::web::mount"), "lumivy_web");
        assert_eq!(
            crate_of("<&mut alloc::vec::Vec<u8> as core::fmt::Write>::write_str"),
            "alloc"
        );
        assert_eq!(crate_of("_ZN4core3fmt5write17h0123456789abcdefE"), "core");
        assert_eq!(crate_of("memcpy"), "(other)");
        assert_eq!(crate_of("func[12]"), "(unnamed)");
    }
}
