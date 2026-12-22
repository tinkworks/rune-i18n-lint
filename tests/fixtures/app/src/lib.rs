//! A small Rune app with text given to each builder in each way `tests/cli.rs` asks about.
use rune::{El, col, row, text};

mod settings;

const TITLE: &str = "Inbox";

fn header(s: &State) -> El {
    row()
        .child(text(TITLE))
        .child(text(format!("{} unread", s.unread)))
        .label(if s.open { "Close inbox" } else { "Open inbox" })
}

pub fn view(s: &State) -> El {
    col()
        .child(header(s))
        .child(text("Nothing here yet").help("Messages show here"))
        .child(text(r#"Say "hi""#))
        .child(row().key("search").placeholder("Search mail").description(s.hint()))
        .child(text(match s.sort {
            Sort::New => "Newest first",
            Sort::Old => "Oldest first",
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe() -> El {
        text("Only in a test").label("Test label")
    }
}
