//! The Lumivy website. Pages are rendered to HTML at build time by the
//! `site` binary; the interactive parts ("islands") are hydrated in the
//! browser by this crate compiled to WebAssembly.

pub mod content;
pub mod demos;
mod docs_list;
pub mod highlight;
pub mod islands;
pub mod platform;
pub mod search;
pub mod slug;

#[cfg(test)]
mod snippets;

#[cfg(target_arch = "wasm32")]
mod client;
