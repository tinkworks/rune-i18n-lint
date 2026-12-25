//! Each case of `glued-sentence` written so that it isn't a finding.
//! `glued_sentence_fails` has each written so that it is one.
use rune::{El, col, text};
use rune_i18n::Key;

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

pub fn view(s: &State) -> El {
    col()
        // One message with a placeholder.
        .child(text(I18N.format(Key::named(KEYS, "opened.by"), &[("author", &s.author)])))
        // Texts read apart, and a sign beside one.
        .child(text(format!("{} · {}", I18N.text(SAVED), s.author)))
        .child(text(I18N.text(SAVED).to_string() + if s.open { " ▾" } else { " ▸" }))
        // Nothing translated in it.
        .child(text(format!("{}/{}", s.owner, s.name)))
        // Silenced, with a reason.
        .label(format!("{} {}", I18N.text(CODE), s.code)) // i18n-ok(glued-sentence): a code is after its name everywhere
}
