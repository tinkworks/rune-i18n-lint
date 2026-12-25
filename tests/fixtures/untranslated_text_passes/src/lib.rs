//! Each case of `untranslated-text` written so that it isn't a finding.
//! `untranslated_text_fails` has each written so that it is one.
use rune::{El, col, row, text};
use rune_i18n::Key;

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

pub fn view(s: &State) -> El {
    col()
        // Text from the catalog: the literal is a key.
        .child(text(I18N.text(Key::named(KEYS, "inbox.title"))).help(I18N.text(Key::named(KEYS, "inbox.help"))))
        // Like an identifier, or without a letter. "newest" decides which text.
        .child(row().label("user_id").placeholder("https://example.com", s.faint).description("{}"))
        .child(text(if s.sort == "newest" { "▾" } else { "▸" }))
        .child(text(format!("{} · {:>3}", s.unread, s.total)))
        // Silenced, with a reason.
        .child(text("mek")) // i18n-ok(untranslated-text): the product's name, the same in every language
        // Given to code that isn't followed: counted, not a finding.
        .child(text(tr!("inbox.empty")))
        // Given to a function of the app that passes it to `text`: a key is one there too.
        .child(hint(I18N.text(Key::named(KEYS, "inbox.hint"))))
        // Given to one that changes it first: not followed.
        .child(shout("Saved"))
}

fn hint(s: &str) -> El {
    text(s).font(small())
}

fn shout(s: &str) -> El {
    let s = s.to_uppercase();
    text(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe() -> El {
        text("Only in a test")
    }
}
