//! The same builders as in `renamed_fails`, with their text from the catalog.
use rune::{El, col, headline};
use rune_i18n::Key;

pub fn view(s: &State) -> El {
    col()
        .child(headline(I18N.text(Key::named(KEYS, "inbox.title"))).caption(I18N.text(Key::named(KEYS, "inbox.help"))))
        .child(Field::new("search").hint(I18N.text(Key::named(KEYS, "search.hint")), rgb("#888888 gray")))
        .child(headline("mek")) // i18n-ok(untranslated-text): the product's name
}
