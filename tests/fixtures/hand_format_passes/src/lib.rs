//! Each case of `hand-format` written so that it isn't a finding.
//! `hand_format_fails` has each written so that it is one.
use rune::{El, col, text};

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

pub fn view(s: &State) -> El {
    col()
        // As the language writes them.
        .child(text(I18N.decimal(s.price, 2)))
        .child(text(I18N.format(COST, &[("price", &I18N.decimal(s.price, 2))])))
        .help(I18N.date(s.at, DateSkeleton::YMD, s.zone))
        .label(I18N.list(&s.names))
        // Not a number a person reads, and not a list in a sentence.
        .child(text(format!("{:08x}", s.hash)))
        .child(text(s.folders.join("/")))
        // Silenced, with a reason.
        .label(format!("{:.1}", s.version)) // i18n-ok(hand-format): a version, the same in every language
}
