use crate::cursor::compile_error;
use proc_macro::{Span, TokenStream, TokenTree};

// DOM events `on:<name>` accepts besides the typed ones (`click`, `input`,
// ...). Names containing `-` pass as custom events; anything else stays a
// compile error so a typo like `on:clik` is caught.
pub(crate) fn is_dom_event(name: &str) -> bool {
    matches!(
        name,
        "dblclick"
            | "auxclick"
            | "contextmenu"
            | "mousedown"
            | "mouseup"
            | "mousemove"
            | "mouseenter"
            | "mouseleave"
            | "mouseover"
            | "mouseout"
            | "pointerdown"
            | "pointerup"
            | "pointermove"
            | "pointerenter"
            | "pointerleave"
            | "pointerover"
            | "pointerout"
            | "pointercancel"
            | "gotpointercapture"
            | "lostpointercapture"
            | "wheel"
            | "scroll"
            | "scrollend"
            | "keyup"
            | "keypress"
            | "beforeinput"
            | "focusin"
            | "focusout"
            | "select"
            | "invalid"
            | "reset"
            | "drag"
            | "dragstart"
            | "dragend"
            | "dragenter"
            | "dragleave"
            | "dragover"
            | "drop"
            | "touchstart"
            | "touchend"
            | "touchmove"
            | "touchcancel"
            | "copy"
            | "cut"
            | "paste"
            | "compositionstart"
            | "compositionupdate"
            | "compositionend"
            | "load"
            | "error"
            | "abort"
            | "play"
            | "pause"
            | "playing"
            | "ended"
            | "seeking"
            | "seeked"
            | "timeupdate"
            | "durationchange"
            | "volumechange"
            | "ratechange"
            | "loadedmetadata"
            | "loadeddata"
            | "canplay"
            | "waiting"
            | "progress"
            | "animationstart"
            | "animationend"
            | "animationiteration"
            | "animationcancel"
            | "transitionrun"
            | "transitionstart"
            | "transitionend"
            | "transitioncancel"
            | "toggle"
            | "beforetoggle"
            | "close"
            | "cancel"
    )
}

// Common spelling mistakes should point at the replacement on the first try.
// Keep edit distance work on the error path.
pub(crate) fn event_suggestion(name: &str) -> String {
    const COMMON: &[&str] = &[
        "click",
        "input",
        "submit",
        "change",
        "keydown",
        "blur",
        "focus",
        "mount",
        "keyup",
        "dblclick",
        "dragstart",
        "dragover",
        "drop",
        "contextmenu",
        "pointerdown",
        "pointerup",
        "mouseenter",
        "mouseleave",
    ];
    let name = name.to_ascii_lowercase();
    let mut candidates = COMMON.iter().filter(|candidate| {
        let a = name.as_bytes();
        let b = candidate.as_bytes();
        if a.len().abs_diff(b.len()) > 1 {
            return false;
        }
        let i = a.iter().zip(b).take_while(|(x, y)| x == y).count();
        let (a, b) = (&a[i..], &b[i..]);
        match a.len().cmp(&b.len()) {
            std::cmp::Ordering::Less => a == &b[1..],
            std::cmp::Ordering::Greater => &a[1..] == b,
            std::cmp::Ordering::Equal => {
                a.is_empty()
                    || a[1..] == b[1..]
                    || (a.len() >= 2 && a[0] == b[1] && a[1] == b[0] && a[2..] == b[2..])
            }
        }
    });
    match (candidates.next(), candidates.next()) {
        (Some(ev), None) => format!("; did you mean `on:{ev}`?"),
        _ => String::new(),
    }
}

// Check only explicit closures. Leave function paths, macros and arbitrary
// expressions to rustc.
pub(crate) fn check_handler(name: &str, expr: &TokenStream) -> Result<(), TokenStream> {
    let mut tokens = expr.clone().into_iter().peekable();
    if matches!(tokens.peek(), Some(TokenTree::Ident(id)) if id.to_string() == "move") {
        tokens.next();
    }
    let Some(TokenTree::Punct(pipe)) = tokens.next() else {
        return Ok(());
    };
    if pipe.as_char() != '|' {
        return Ok(());
    }
    let empty = matches!(tokens.next(), Some(TokenTree::Punct(p)) if p.as_char() == '|');
    let needs_arg = !matches!(name, "mount" | "click" | "submit" | "blur" | "focus");
    if empty != needs_arg {
        return Ok(());
    }
    let (arity, example) = match name {
        "mount" | "click" | "submit" | "blur" | "focus" => ("0 arguments", "move || { ... }"),
        "input" | "change" => ("1 argument (String)", "move |value| { ... }"),
        "keydown" => ("1 argument (String)", "move |key| { ... }"),
        _ => ("1 argument (&Event)", "move |ev| { ... }"),
    };
    Err(compile_error(
        pipe.span(),
        &format!("`on:{name}` closure is expected to take {arity}. Use `on:{name}={{{example}}}`"),
    ))
}

// Same list as lumivy_view::is_void_tag.
pub(crate) fn is_void_tag(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "source"
            | "track"
            | "wbr"
    )
}

pub(crate) fn check_seen(
    seen: &mut Vec<String>,
    key: String,
    span: Span,
    msg: String,
) -> Result<(), TokenStream> {
    if seen.contains(&key) {
        Err(compile_error(span, &msg))
    } else {
        seen.push(key);
        Ok(())
    }
}
