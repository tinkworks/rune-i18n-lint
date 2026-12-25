//! Each case of `untranslated-text` written so that it is a finding.
//! `untranslated_text_passes` has each written so that it isn't one.
use rune::{El, col, row, text};

pub fn view(s: &State) -> El {
    col()
        // Text given to each builder.
        .child(text("Inbox").help("Messages show here"))
        .child(row().label("Search").placeholder("Search mail", s.faint).description("Finds any message"))
        // In a branch, and in a template.
        .child(text(if s.open { "Close" } else { "Open" }))
        .child(text(format!("{} unread", s.unread)))
        // Letters of other scripts.
        .child(text("Сохранить").label("保存"))
        // A silencer without a reason leaves the finding.
        .child(text("mek")) // i18n-ok(untranslated-text)
        // i18n-ok(untranslated-text): a silencer with a line of code under it silences nothing
        .child(text("→"))
        .child(text("Saved")) // i18n-ok(untranslated-txt): a rule that isn't there
        // Given to a function of the app that passes it to `text`.
        .child(hint("Try another word"))
}

fn hint(s: &str) -> El {
    text(s).font(small())
}
