use rune::{El, text};

#[cfg(debug_assertions)]
mod gallery;

#[cfg(feature = "debug-panel")]
mod debug_panel;

pub fn title() -> El { text("Photos") }
