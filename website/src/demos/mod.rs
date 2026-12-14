//! Playground demos. Each one is an island, and the playground page shows
//! its source file next to it.

pub mod settings;
pub mod sortable;
pub mod wave;

/// Source files shown on the playground: (island name, source).
pub const SOURCES: [(&str, &str); 3] = [
    ("sortable", include_str!("sortable.rs")),
    ("settings", include_str!("settings.rs")),
    ("wave", include_str!("wave.rs")),
];
