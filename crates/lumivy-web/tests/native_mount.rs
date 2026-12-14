#![cfg(not(target_arch = "wasm32"))]

// Native-only: mount() takes &str here, &web_sys::Element on wasm32.

use lumivy_core::signal;
use lumivy_view::{el, fragment, text, View};

#[test]
fn mount_element_does_not_panic() {
    let v = el("p").class("greeting").child("hi").build();
    let _m = lumivy_web::mount(&v, "#app");
}

#[test]
fn mount_dynamic_signal_text_does_not_panic() {
    let s = signal("a".to_string());
    let v: View = s.into();
    let _m = lumivy_web::mount(&v, "#app");
    s.set("b".to_string());
    let _m2 = lumivy_web::mount(&v, "#app");
}

#[test]
fn mount_fragment_does_not_panic() {
    let s = signal("x".to_string());
    let v = fragment([text("v="), el("span").child(s).build(), View::Empty]);
    let _m = lumivy_web::mount(&v, "#app");
}

#[test]
fn mount_empty_does_not_panic() {
    let _m = lumivy_web::mount(&View::Empty, "#app");
}
