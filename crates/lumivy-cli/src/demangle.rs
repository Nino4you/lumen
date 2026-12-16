//! Readable names for Rust v0 symbols (`_R...`) in size reports. Generic
//! arguments are left out; unknown input comes back unchanged.

/// `_RNvNtCs..._10lumivy_web3web9build_web` -> `lumivy_web::web::build_web`.
pub(crate) fn demangle(sym: &str) -> String {
    let Some(rest) = sym.strip_prefix("_R") else {
        return sym.to_string();
    };
    let mut p = P {
        s: rest.as_bytes(),
        pos: 0,
        depth: 0,
    };
    // Optional encoding version.
    while p.peek().is_some_and(|c| c.is_ascii_digit()) {
        p.pos += 1;
    }
    let mut out = String::new();
    match p.path(&mut out) {
        Some(()) => out,
        None => sym.to_string(),
    }
}

/// First segment of a demangled path: the crate.
pub(crate) fn crate_name(demangled: &str) -> Option<&str> {
    let s = demangled.trim_start_matches('<');
    let end = s.find("::")?;
    let krate = &s[..end];
    krate
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        .then_some(krate)
}

struct P<'a> {
    s: &'a [u8],
    pos: usize,
    depth: u32,
}

impl P<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn base62(&mut self) -> Option<usize> {
        if self.eat(b'_') {
            return Some(0);
        }
        let mut n = 0usize;
        loop {
            let c = self.next()?;
            let d = match c {
                b'0'..=b'9' => c - b'0',
                b'a'..=b'z' => c - b'a' + 10,
                b'A'..=b'Z' => c - b'A' + 36,
                b'_' => return n.checked_add(1),
                _ => return None,
            };
            n = n.checked_mul(62)?.checked_add(usize::from(d))?;
        }
    }

    fn disambiguator(&mut self) -> Option<()> {
        if self.eat(b's') {
            self.base62()?;
        }
        Some(())
    }

    fn ident(&mut self) -> Option<&str> {
        self.disambiguator()?;
        let _punycode = self.eat(b'u');
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.pos += 1;
        }
        let len: usize = std::str::from_utf8(&self.s[start..self.pos])
            .ok()?
            .parse()
            .ok()?;
        self.eat(b'_');
        let end = self.pos.checked_add(len)?;
        let bytes = self.s.get(self.pos..end)?;
        self.pos = end;
        std::str::from_utf8(bytes).ok()
    }

    /// Runs `f` at a back-reference target and returns to the current spot.
    fn backref(&mut self, f: impl FnOnce(&mut Self) -> Option<()>) -> Option<()> {
        let target = self.base62()?;
        if target >= self.pos.saturating_sub(1) || self.depth > 64 {
            return None;
        }
        let saved = self.pos;
        self.pos = target;
        self.depth += 1;
        let r = f(self);
        self.depth -= 1;
        self.pos = saved;
        r
    }

    fn path(&mut self, out: &mut String) -> Option<()> {
        self.depth += 1;
        if self.depth > 200 {
            return None;
        }
        let r = self.path_inner(out);
        self.depth -= 1;
        r
    }

    fn path_inner(&mut self, out: &mut String) -> Option<()> {
        match self.next()? {
            b'C' => out.push_str(self.ident()?),
            b'N' => {
                let ns = self.next()?;
                self.path(out)?;
                let name = self.ident()?.to_string();
                if ns.is_ascii_uppercase() {
                    // Closures and shims: `{closure}` or `{shim}`.
                    out.push_str(if ns == b'C' {
                        "::{closure}"
                    } else {
                        "::{shim}"
                    });
                    if !name.is_empty() {
                        out.push('#');
                        out.push_str(&name);
                    }
                } else if !name.is_empty() {
                    out.push_str("::");
                    out.push_str(&name);
                }
            }
            b'M' => {
                self.disambiguator()?;
                self.path(&mut String::new())?;
                out.push('<');
                self.ty(out)?;
                out.push('>');
            }
            b'X' => {
                self.disambiguator()?;
                self.path(&mut String::new())?;
                out.push('<');
                self.ty(out)?;
                out.push_str(" as ");
                self.path(out)?;
                out.push('>');
            }
            b'Y' => {
                out.push('<');
                self.ty(out)?;
                out.push_str(" as ");
                self.path(out)?;
                out.push('>');
            }
            b'I' => {
                self.path(out)?;
                while !self.eat(b'E') {
                    self.generic_arg()?;
                }
            }
            b'B' => self.backref(|p| p.path(out))?,
            _ => return None,
        }
        Some(())
    }

    fn generic_arg(&mut self) -> Option<()> {
        if self.eat(b'L') {
            self.base62()?;
            return Some(());
        }
        if self.eat(b'K') {
            return self.konst();
        }
        self.ty(&mut String::new())
    }

    fn konst(&mut self) -> Option<()> {
        if self.eat(b'p') {
            return Some(());
        }
        if self.eat(b'B') {
            return self.backref(|p| p.konst());
        }
        self.ty(&mut String::new())?;
        self.eat(b'n');
        while self.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
            self.pos += 1;
        }
        self.eat(b'_').then_some(())
    }

    fn ty(&mut self, out: &mut String) -> Option<()> {
        let c = self.peek()?;
        if let Some(name) = basic(c) {
            self.pos += 1;
            out.push_str(name);
            return Some(());
        }
        self.pos += 1;
        match c {
            b'R' | b'Q' => {
                if self.eat(b'L') {
                    self.base62()?;
                }
                out.push_str(if c == b'R' { "&" } else { "&mut " });
                self.ty(out)?;
            }
            b'P' | b'O' => {
                out.push_str(if c == b'P' { "*const " } else { "*mut " });
                self.ty(out)?;
            }
            b'S' => {
                out.push('[');
                self.ty(out)?;
                out.push(']');
            }
            b'A' => {
                out.push('[');
                self.ty(out)?;
                out.push_str("; _]");
                self.konst()?;
            }
            b'T' => {
                out.push('(');
                let mut first = true;
                while !self.eat(b'E') {
                    if !first {
                        out.push_str(", ");
                    }
                    first = false;
                    self.ty(out)?;
                }
                out.push(')');
            }
            b'F' => {
                if self.eat(b'G') {
                    self.base62()?;
                }
                self.eat(b'U');
                if self.eat(b'K') && !self.eat(b'C') {
                    self.ident()?;
                }
                while !self.eat(b'E') {
                    self.ty(&mut String::new())?;
                }
                self.ty(&mut String::new())?;
                out.push_str("fn(..)");
            }
            b'D' => {
                if self.eat(b'G') {
                    self.base62()?;
                }
                out.push_str("dyn ");
                let mut first = true;
                while !self.eat(b'E') {
                    if !first {
                        out.push_str(" + ");
                    }
                    first = false;
                    self.path(out)?;
                    while self.eat(b'p') {
                        self.ident()?;
                        self.ty(&mut String::new())?;
                    }
                }
                if self.eat(b'L') {
                    self.base62()?;
                }
            }
            b'B' => self.backref(|p| p.ty(out))?,
            b'C' | b'N' | b'M' | b'X' | b'Y' | b'I' => {
                self.pos -= 1;
                self.path(out)?;
            }
            _ => return None,
        }
        Some(())
    }
}

fn basic(c: u8) -> Option<&'static str> {
    Some(match c {
        b'a' => "i8",
        b'b' => "bool",
        b'c' => "char",
        b'd' => "f64",
        b'e' => "str",
        b'f' => "f32",
        b'h' => "u8",
        b'i' => "isize",
        b'j' => "usize",
        b'l' => "i32",
        b'm' => "u32",
        b'n' => "i128",
        b'o' => "u128",
        b's' => "i16",
        b't' => "u16",
        b'u' => "()",
        b'v' => "...",
        b'x' => "i64",
        b'y' => "u64",
        b'z' => "!",
        b'p' => "_",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demangles_v0_paths() {
        assert_eq!(
            demangle("_RNvNtCsiOv5ZXj5Ter_10lumivy_web3web9build_web"),
            "lumivy_web::web::build_web"
        );
        assert_eq!(
            demangle("_RNvMsa_NtCsaLlAxGApxxT_4core3fmtNtB5_9Formatter3pad"),
            "<core::fmt::Formatter>::pad"
        );
        assert_eq!(
            demangle("_RINvNtNtCsiOv5ZXj5Ter_10lumivy_web3web10static_tpl14emit_walk_argsKb0_EB6_"),
            "lumivy_web::web::static_tpl::emit_walk_args"
        );
        assert_eq!(
            demangle("_RINvNtCsaLlAxGApxxT_4core3ptr9drop_glueNtNtCs3iUT2oz8oWv_11lumivy_view4view4ViewEBF_"),
            "core::ptr::drop_glue"
        );
        assert_eq!(demangle("memcpy"), "memcpy");
        assert_eq!(demangle("_RZZ"), "_RZZ");
    }

    #[test]
    fn finds_crates() {
        assert_eq!(crate_name("lumivy_web::web::build_web"), Some("lumivy_web"));
        assert_eq!(crate_name("<core::fmt::Formatter>::pad"), Some("core"));
        assert_eq!(crate_name("memcpy"), None);
    }
}
