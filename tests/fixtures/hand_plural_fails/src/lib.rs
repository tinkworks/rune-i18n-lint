//! Each case of `hand-plural` written so that it is a finding.
//! `hand_plural_passes` has each written so that it isn't one.
use rune::{El, col, text};
use rune_i18n::Key;

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

pub fn view(s: &State) -> El {
    col()
        // Two messages, or two keys.
        .child(text(if s.unread == 1 { I18N.text(ONE) } else { I18N.text(MANY) }))
        .child(text(I18N.text(if s.unread > 1 { Key::named(KEYS, "many") } else { Key::named(KEYS, "one") })))
        // In a `match`, and an ending put into a template.
        .help(match s.unread {
            0 => I18N.text(NONE),
            1 => I18N.text(ONE),
            _ => I18N.text(MANY),
        })
        .label(format!("{}{}", s.word, if s.unread != 1 { "…" } else { "" }))
        // A silencer without a reason, and one for another rule.
        .label(if s.unread == 1 { I18N.text(ONE) } else { I18N.text(MANY) }) // i18n-ok(hand-plural)
        .label(if s.unread == 1 { I18N.text(ONE) } else { I18N.text(MANY) }) // i18n-ok(hand-format): not this rule
}
