//! Each case of `glued-sentence` written so that it is a finding.
//! `glued_sentence_passes` has each written so that it isn't one.
use rune::{El, col, text};
use rune_i18n::Key;

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

pub fn view(s: &State) -> El {
    col()
        // In a template, and with `+`.
        .child(text(format!("{} {}", I18N.text(Key::named(KEYS, "opened.by")), s.author)))
        .child(text(I18N.text(OPENED_BY).to_string() + " " + &s.author))
        // Joined with a second message, one of them in a branch.
        .help(format!("{}{}", I18N.text(SAVED), if s.late { I18N.text(LATE) } else { "" }))
        // A silencer without a reason, and one for another rule.
        .label(format!("{} {}", I18N.text(OPENED_BY), s.author)) // i18n-ok(glued-sentence)
        .label(format!("{} {}", I18N.text(OPENED_BY), s.author)) // i18n-ok(hand-plural): not this rule
}
