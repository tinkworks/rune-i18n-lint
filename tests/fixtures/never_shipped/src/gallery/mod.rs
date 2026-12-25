//! A gallery of every component, for development; never shipped.
use rune::{El, col, text};

pub fn view() -> El {
    col().child(text("Primary button")).child(text("Disabled button"))
}
