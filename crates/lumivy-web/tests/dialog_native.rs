#![cfg(not(target_arch = "wasm32"))]

// Native-only: mount() takes &str here, &web_sys::Element on wasm32.
// On native there is no DOM, so this only proves mounting a dialog
// with a BoundBool `open` binding (and toggling it) does not panic;
// modal showModal()/close() sync is wasm-only (docs/dialog.md §5.1).

use lumivy_core::signal;
use lumivy_view::el;

#[test]
fn mount_dialog_bound_bool_open_does_not_panic_native() {
    let open = signal(false);
    let v = el("dialog")
        .bound_bool_attr("open", open)
        .child("hi")
        .build();
    let _m = lumivy_web::mount(&v, "#app");

    open.set(true);
    let _m2 = lumivy_web::mount(&v, "#app");

    open.set(false);
    let _m3 = lumivy_web::mount(&v, "#app");
}

#[test]
fn mount_generic_bound_bool_does_not_panic_native() {
    let hidden = signal(true);
    let v = el("div")
        .bound_bool_attr("hidden", hidden)
        .child("hi")
        .build();
    let _m = lumivy_web::mount(&v, "#app");

    hidden.set(false);
    let _m2 = lumivy_web::mount(&v, "#app");
}
