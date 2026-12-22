use rune::{El, row, text};

pub fn settings(name: &str) -> El {
    row().child(text(name)).label("Settings")
}
