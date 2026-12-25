//! Each case of the catalog rules written so that it isn't a finding. `catalogs_fails` has the mistakes.
use rune::{El, col, text};
use rune_i18n::{Key, PluralKey};

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

pub fn view(s: &State) -> El {
    col()
        // Named in a macro of the app, as a plural, and put together.
        .child(text(tr!("inbox.title")))
        .child(text(I18N.format(Key::named(KEYS, "inbox.from"), &[("name", &s.name)])))
        .child(text(I18N.plural_format(PluralKey::named(PLURALS, "inbox.unread"), s.unread, &[])))
        .child(text(I18N.text(CATALOG.find_key(&format!("status.{}", s.status)).unwrap_or(UNKNOWN))))
}
