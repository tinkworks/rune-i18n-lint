//! Each case of `hand-plural` written so that it isn't a finding.
//! `hand_plural_fails` has each written so that it is one.
use rune::{El, col, text};
use rune_i18n::PluralKey;

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

pub fn view(s: &State) -> El {
    col()
        // The language chooses.
        .child(text(I18N.plural(PluralKey::named(PLURALS, "unread"), s.unread)))
        // Nothing or something, and numbers told apart: no plural.
        .child(text(if s.unread == 0 { I18N.text(NONE) } else { I18N.text(SOME) }))
        .help(match s.level {
            1 => I18N.text(LOW),
            2 => I18N.text(MIDDLE),
            _ => I18N.text(HIGH),
        })
        // Silenced, with a reason.
        .label(if s.tab == 1 { I18N.text(INBOX) } else { I18N.text(SENT) }) // i18n-ok(hand-plural): a tab, not a count
}
