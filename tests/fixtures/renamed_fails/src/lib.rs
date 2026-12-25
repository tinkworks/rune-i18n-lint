//! Text builders with other names than Rune's: `renamed.toml` has them.
use rune::{El, col, headline};

pub fn view(s: &State) -> El {
    col()
        .child(headline("Inbox").caption("Messages show here"))
        // Only the first argument is text.
        .child(Field::new("search").hint("Search mail", rgb("#888888 gray")))
        // Not one of the names.
        .child(s.icon().label("Rune's own name"))
}
