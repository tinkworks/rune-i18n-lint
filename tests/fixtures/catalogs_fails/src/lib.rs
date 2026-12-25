//! Its catalog has one mistake of each kind, and a message that isn't valid ICU, which isn't this lint's to report.
use rune::{El, col, text};
use rune_i18n::Key;

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

pub fn view(s: &State) -> El {
    col()
        .child(text(I18N.text(Key::named(KEYS, "inbox.title"))))
        .child(text(I18N.format(Key::named(KEYS, "inbox.from"), &[("name", &s.name)])))
        .child(text(I18N.text(Key::named(KEYS, "inbox.empty"))))
        .child(text(I18N.format_args(Key::named(KEYS, "inbox.invalid"), &[("n", s.n.into())])))
}
