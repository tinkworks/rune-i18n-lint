//! Each case of `hand-format` written so that it is a finding.
//! `hand_format_passes` has each written so that it isn't one.
use rune::{El, col, text};

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

pub fn view(s: &State) -> El {
    col()
        // A number: decimals, zeros in front, and one put into a message.
        .child(text(format!("{:.2}", s.price)))
        .child(text(format!("{:02}:{:02}", s.hour, s.minute)))
        .child(text(I18N.format(COST, &[("price", &format!("{:.2}", s.price))])))
        // A date and a list.
        .help(s.at.format("%d/%m/%Y").to_string())
        .label(s.names.join(", "))
        // A silencer without a reason, and one for another rule.
        .label(s.names.join(", ")) // i18n-ok(hand-format)
        .label(s.names.join(", ")) // i18n-ok(glued-sentence): not this rule
}
