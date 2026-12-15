use crate::View;
use lumivy_core::{untrack, Computed, Signal};
use std::fmt::{self, Write as _};
use std::rc::Rc;

pub(crate) trait DynTextSource {
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result;
    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result;
    fn est_len(&self) -> usize;
}

/// Type-erased reactive text source used by [`View::DynamicText`].
#[derive(Clone)]
pub struct DynamicText(pub(crate) Rc<dyn DynTextSource>);

impl DynamicText {
    /// Format with tracked signal reads into `buf` (for WASM DOM effects).
    #[inline]
    pub fn fmt_tracked(&self, buf: &mut String) {
        let _ = self.0.fmt_tracked(buf);
    }

    /// Format with untracked signal reads into `w` (for SSR).
    #[inline]
    pub fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        self.0.fmt_untracked(w)
    }

    #[inline]
    pub(crate) fn est_len(&self) -> usize {
        self.0.est_len()
    }

    /// Untracked string form (SSR/hydration bridge; bool kinds excluded by callers).
    #[doc(hidden)]
    #[inline]
    pub fn to_string_untracked(&self) -> String {
        let mut s = String::new();
        let _ = self.fmt_untracked(&mut s);
        s
    }
}

pub(crate) struct SignalDisplaySource<T>(pub(crate) Signal<T>);

impl<T: fmt::Display> DynTextSource for SignalDisplaySource<T> {
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        self.0.with_untracked(|v| write!(w, "{v}"))
    }

    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result {
        self.0.with(|v| write!(buf, "{v}"))
    }

    fn est_len(&self) -> usize {
        8
    }
}

/// Fast decimal formatter avoiding `core::fmt::Formatter::pad_integral` on wasm32.
#[inline]
fn fmt_u64_buf(mut n: u64, out: &mut [u8; 21]) -> &str {
    let mut i = out.len();
    loop {
        i -= 1;
        out[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    unsafe { std::str::from_utf8_unchecked(&out[i..]) }
}

fn fmt_i64_buf(n: i64, out: &mut [u8; 21]) -> &str {
    let neg = n < 0;
    let abs = n.unsigned_abs();
    let mut i = out.len();
    let mut x = abs;
    loop {
        i -= 1;
        out[i] = b'0' + (x % 10) as u8;
        x /= 10;
        if x == 0 {
            break;
        }
    }
    if neg {
        i -= 1;
        out[i] = b'-';
    }
    unsafe { std::str::from_utf8_unchecked(&out[i..]) }
}

pub(crate) trait FastPrimitiveText: Copy + 'static {
    fn write_to_str(self, out: &mut [u8; 21]) -> &str;
}

impl FastPrimitiveText for i32 {
    fn write_to_str(self, out: &mut [u8; 21]) -> &str {
        fmt_i64_buf(self as i64, out)
    }
}
impl FastPrimitiveText for i64 {
    fn write_to_str(self, out: &mut [u8; 21]) -> &str {
        fmt_i64_buf(self, out)
    }
}
impl FastPrimitiveText for isize {
    fn write_to_str(self, out: &mut [u8; 21]) -> &str {
        fmt_i64_buf(self as i64, out)
    }
}
impl FastPrimitiveText for u32 {
    fn write_to_str(self, out: &mut [u8; 21]) -> &str {
        fmt_u64_buf(self as u64, out)
    }
}
impl FastPrimitiveText for u64 {
    fn write_to_str(self, out: &mut [u8; 21]) -> &str {
        fmt_u64_buf(self, out)
    }
}
impl FastPrimitiveText for usize {
    fn write_to_str(self, out: &mut [u8; 21]) -> &str {
        fmt_u64_buf(self as u64, out)
    }
}
impl FastPrimitiveText for bool {
    fn write_to_str(self, _out: &mut [u8; 21]) -> &str {
        if self {
            "true"
        } else {
            "false"
        }
    }
}

pub(crate) struct FastSignalSource<T: FastPrimitiveText>(pub(crate) Signal<T>);

impl<T: FastPrimitiveText> DynTextSource for FastSignalSource<T> {
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        let mut buf = [0u8; 21];
        w.write_str(self.0.get_untracked().write_to_str(&mut buf))
    }

    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result {
        let mut tmp = [0u8; 21];
        buf.push_str(self.0.get().write_to_str(&mut tmp));
        Ok(())
    }

    fn est_len(&self) -> usize {
        8
    }
}

#[inline]
pub(crate) fn fast_signal_text<T: FastPrimitiveText>(signal: Signal<T>) -> View {
    View::DynamicText(DynamicText(Rc::new(FastSignalSource(signal))))
}

pub(crate) struct ReactiveStringFnSource<F>(pub(crate) F);

impl<F: Fn() -> String> DynTextSource for ReactiveStringFnSource<F> {
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        w.write_str(&untrack(&self.0))
    }

    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result {
        buf.push_str(&(self.0)());
        Ok(())
    }

    fn est_len(&self) -> usize {
        16
    }
}

pub(crate) struct ReactiveFnSource<F>(pub(crate) F);

impl<F, R> DynTextSource for ReactiveFnSource<F>
where
    F: Fn() -> R,
    R: fmt::Display,
{
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        let v = untrack(&self.0);
        write!(w, "{v}")
    }

    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result {
        let v = (self.0)();
        write!(buf, "{v}")
    }

    fn est_len(&self) -> usize {
        16
    }
}

// Separator is written only when both merged pieces are non-empty.
struct CountingWriter<'a> {
    inner: &'a mut dyn fmt::Write,
    count: usize,
}

impl fmt::Write for CountingWriter<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.count += s.len();
        self.inner.write_str(s)
    }
}

struct BufferedWriter {
    stack: [u8; 256],
    len: usize,
    heap: Option<Vec<u8>>,
}

impl BufferedWriter {
    fn new() -> Self {
        Self {
            stack: [0; 256],
            len: 0,
            heap: None,
        }
    }

    fn flush(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match &self.heap {
            Some(v) => w.write_str(unsafe { std::str::from_utf8_unchecked(v) }),
            None => w.write_str(unsafe { std::str::from_utf8_unchecked(&self.stack[..self.len]) }),
        }
    }
}

impl fmt::Write for BufferedWriter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let bytes = s.as_bytes();
        if let Some(v) = &mut self.heap {
            v.extend_from_slice(bytes);
        } else if self.len + bytes.len() <= self.stack.len() {
            self.stack[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        } else {
            let mut v = Vec::with_capacity((self.len + bytes.len()).max(512));
            v.extend_from_slice(&self.stack[..self.len]);
            v.extend_from_slice(bytes);
            self.heap = Some(v);
        }
        self.len += bytes.len();
        Ok(())
    }
}

fn fmt_prefixed_untracked(
    prefix: &str,
    inner: &DynamicText,
    w: &mut dyn fmt::Write,
) -> fmt::Result {
    if prefix.is_empty() {
        return inner.fmt_untracked(w);
    }
    let mut bw = BufferedWriter::new();
    inner.fmt_untracked(&mut bw)?;
    if bw.len == 0 {
        w.write_str(prefix)
    } else {
        write!(w, "{} ", prefix)?;
        bw.flush(w)
    }
}

fn fmt_prefixed_tracked(prefix: &str, inner: &DynamicText, buf: &mut String) {
    if prefix.is_empty() {
        inner.fmt_tracked(buf);
        return;
    }
    buf.push_str(prefix);
    let start = buf.len();
    inner.fmt_tracked(buf);
    if buf.len() > start {
        buf.insert(start, ' ');
    }
}

// PrefixedSource ('static, macro) vs PrefixedOwnedSource (owned, builder):
// separate types so the macro path needs no allocation for its prefix.
pub(crate) struct PrefixedSource(pub(crate) &'static str, pub(crate) DynamicText);

impl DynTextSource for PrefixedSource {
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        fmt_prefixed_untracked(self.0, &self.1, w)
    }

    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result {
        fmt_prefixed_tracked(self.0, &self.1, buf);
        Ok(())
    }

    fn est_len(&self) -> usize {
        self.0.len() + 1 + self.1.est_len()
    }
}

// Builder class merge source: owned prefix, written into the caller's buffer.
pub(crate) struct PrefixedOwnedSource(pub(crate) String, pub(crate) DynamicText);

impl DynTextSource for PrefixedOwnedSource {
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        fmt_prefixed_untracked(&self.0, &self.1, w)
    }

    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result {
        fmt_prefixed_tracked(&self.0, &self.1, buf);
        Ok(())
    }

    fn est_len(&self) -> usize {
        self.0.len() + 1 + self.1.est_len()
    }
}

pub(crate) struct SuffixedSource(pub(crate) DynamicText, pub(crate) String);

impl DynTextSource for SuffixedSource {
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        let count = {
            let mut cw = CountingWriter { inner: w, count: 0 };
            self.0.fmt_untracked(&mut cw)?;
            cw.count
        };
        if self.1.is_empty() {
            Ok(())
        } else if count > 0 {
            write!(w, " {}", self.1)
        } else {
            w.write_str(&self.1)
        }
    }

    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result {
        let start = buf.len();
        self.0.fmt_tracked(buf);
        if !self.1.is_empty() {
            if buf.len() > start {
                buf.push(' ');
            }
            buf.push_str(&self.1);
        }
        Ok(())
    }

    fn est_len(&self) -> usize {
        self.0.est_len() + 1 + self.1.len()
    }
}

pub(crate) struct ConcatSource(pub(crate) DynamicText, pub(crate) DynamicText);

impl DynTextSource for ConcatSource {
    fn fmt_untracked(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        let count = {
            let mut cw = CountingWriter { inner: w, count: 0 };
            self.0.fmt_untracked(&mut cw)?;
            cw.count
        };
        if count == 0 {
            return self.1.fmt_untracked(w);
        }
        let mut bw = BufferedWriter::new();
        self.1.fmt_untracked(&mut bw)?;
        if bw.len > 0 {
            w.write_char(' ')?;
            bw.flush(w)
        } else {
            Ok(())
        }
    }

    fn fmt_tracked(&self, buf: &mut String) -> fmt::Result {
        let start = buf.len();
        self.0.fmt_tracked(buf);
        let mid = buf.len();
        self.1.fmt_tracked(buf);
        if mid > start && buf.len() > mid {
            buf.insert(mid, ' ');
        }
        Ok(())
    }

    fn est_len(&self) -> usize {
        self.0.est_len() + 1 + self.1.est_len()
    }
}

/// Bind a `Signal<String>` as a reactive text node (alias for [`View::Dynamic`]).
#[inline]
pub fn bound_text(signal: Signal<String>) -> View {
    View::Dynamic(signal)
}

/// Bind any `Signal<T: Display + 'static>` as a reactive text node without intermediate `String` mirrors.
#[inline]
pub fn dyn_text<T: fmt::Display + 'static>(signal: Signal<T>) -> View {
    View::DynamicText(DynamicText(Rc::new(SignalDisplaySource(signal))))
}

/// Bind a `Computed<T: Display>` directly as a reactive text node.
#[inline]
pub fn dyn_computed<T: fmt::Display + Clone + PartialEq + 'static>(computed: Computed<T>) -> View {
    dyn_text(computed.as_signal())
}

/// Bind a reactive closure returning any `Display` value as a single text node.
#[inline]
pub fn reactive<F, R>(f: F) -> View
where
    F: Fn() -> R + 'static,
    R: fmt::Display,
{
    View::DynamicText(DynamicText(Rc::new(ReactiveFnSource(f))))
}
