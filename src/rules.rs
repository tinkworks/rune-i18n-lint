//! The rules, on the literals [`crate::strings::list`] found, and the comments that silence them.

use std::collections::HashSet;

use rune_a11y_lint::Tree;

use crate::comments::{self, Silencer};
use crate::roles::Role;
use crate::strings::{Listing, Literal};

pub(crate) const UNTRANSLATED_TEXT: &str = "untranslated-text";
/// Every rule, by the name a finding and `// i18n-ok(<rule>): <why>` give it.
pub(crate) const RULES: &[&str] = &[UNTRANSLATED_TEXT];
/// What a finding about a silencing comment itself is named.
pub(crate) const SILENCER: &str = "i18n-ok";

/// One mistake.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Finding {
    pub(crate) rule: &'static str,
    /// An index into [`Tree::files`].
    pub(crate) file: usize,
    pub(crate) line: usize,
    /// In characters, from 1.
    pub(crate) column: usize,
    pub(crate) message: String,
}

/// What [`check`] found, and what it passed over.
#[derive(Debug, Default)]
pub(crate) struct Checked {
    /// By file, line and column.
    pub(crate) findings: Vec<Finding>,
    /// Text a comment with a reason silenced.
    pub(crate) silenced: usize,
    /// Text with no letter in it: `"{} · {}"`.
    pub(crate) no_letter: usize,
    /// Text that is one word written as code: `user_id`, `serde::Value`, `https://…`, `iPhone`.
    pub(crate) identifiers: usize,
}

/// Every finding among the literals of `listing`, and every silencing comment in `tree` that is wrong.
pub(crate) fn check(tree: &Tree, listing: &Listing) -> Checked {
    let silencers: Vec<Vec<Silencer>> = tree.files.iter().map(|f| comments::silencers(&f.text)).collect();
    let mut used = HashSet::new();
    let mut checked = Checked::default();
    for l in &listing.literals {
        let Role::Text { template } = l.role else { continue };
        let words = outside_placeholders(&l.value, template);
        if !words.chars().any(char::is_alphabetic) {
            checked.no_letter += 1;
            continue;
        }
        if identifier(&words) {
            checked.identifiers += 1;
            continue;
        }
        let file = l.place.file;
        let message = match pardon(tree, &silencers, file, l.place.line, UNTRANSLATED_TEXT) {
            Some((at, reason)) => {
                used.insert((file, at));
                if reason {
                    checked.silenced += 1;
                    continue;
                }
                format!("`i18n-ok({UNTRANSLATED_TEXT})` needs a reason: `// i18n-ok({UNTRANSLATED_TEXT}): why`")
            }
            None => format!("{} is written in the code, not taken from a catalog", shown(l)),
        };
        checked.findings.push(Finding { rule: UNTRANSLATED_TEXT, file, line: l.place.line, column: l.place.column, message });
    }
    for (file, found) in silencers.iter().enumerate() {
        for (_, s) in found.iter().enumerate().filter(|(at, _)| !used.contains(&(file, *at))) {
            let message = if RULES.contains(&s.rule.as_str()) {
                format!("`i18n-ok({})` silences nothing here: remove it", s.rule)
            } else {
                format!("no rule is named `{}`: the rules are {}", s.rule, RULES.join(", "))
            };
            checked.findings.push(Finding { rule: SILENCER, file, line: s.line, column: s.column, message });
        }
    }
    checked.findings.sort_by_key(|f| (f.file, f.line, f.column));
    checked
}

/// `"Save" given to .label()`, `"{} unread" in format!, given to text()`.
fn shown(l: &Literal) -> String {
    let value = match l.value.char_indices().nth(60) {
        Some((at, _)) => format!("{:?}...", &l.value[..at]),
        None => format!("{:?}", l.value),
    };
    let builder = if l.builder == "text" { "text()".to_string() } else { format!(".{}()", l.builder) };
    match &l.in_macro {
        Some(m) => format!("{value} in {m}!, given to {builder},"),
        None => format!("{value} given to {builder}"),
    }
}

/// The silencing comment for `rule` on `line` of `file`, or in the comments right above it, the nearest first: its index
/// among the file's, and whether it gives a reason.
fn pardon(tree: &Tree, silencers: &[Vec<Silencer>], file: usize, line: usize, rule: &str) -> Option<(usize, bool)> {
    let found = silencers.get(file)?;
    let text = tree.files.get(file)?.text.as_str();
    let lines: Vec<&str> = text.lines().take(line).collect();
    let above = (1..line).rev().take_while(|&l| lines.get(l - 1).is_some_and(|t| t.trim_start().starts_with("//")));
    std::iter::once(line)
        .chain(above)
        .find_map(|l| found.iter().position(|s| s.line == l && s.rule == rule).map(|at| (at, found[at].reason)))
}

/// The text of `value` without a template's `{name}`s: `{{` and `}}` are a brace.
fn outside_placeholders(value: &str, template: bool) -> String {
    if !template {
        return value.to_string();
    }
    let mut out = String::new();
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '{' => {
                for c in chars.by_ref() {
                    if c == '}' {
                        break;
                    }
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// One word written as code, not as a person writes: `user_id`, `serde::Value`, `https://…`, `iPhone`.
fn identifier(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || text.chars().any(char::is_whitespace) {
        return false;
    }
    let camel = text.chars().zip(text.chars().skip(1)).any(|(a, b)| a.is_lowercase() && b.is_uppercase());
    camel || text.contains('_') || text.contains("::") || text.contains("://")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use rune_a11y_lint::{Names, read_files};

    use super::*;
    use crate::strings;

    /// `line:column rule: message`, for each finding in `text`.
    fn findings(text: &str) -> Vec<String> {
        checked(text).1.findings.iter().map(|f| format!("{}:{} {}: {}", f.line, f.column, f.rule, f.message)).collect()
    }

    fn checked(text: &str) -> (Tree, Checked) {
        let tree = read_files(vec![(PathBuf::from("src/lib.rs"), text.to_string())], &Names::default()).expect("it parses");
        let checked = check(&tree, &strings::list(&tree));
        (tree, checked)
    }

    fn view(body: &str) -> String {
        format!("use rune::{{El, row, text}};\nfn view(s: &S) -> El {{\n{body}\n}}")
    }

    #[test]
    fn text_written_in_the_code_is_a_finding() {
        assert_eq!(
            findings(&view("row().child(text(\"Saved\")).label(format!(\"{} unread\", s.n))")),
            [
                "3:18 untranslated-text: \"Saved\" given to text() is written in the code, not taken from a catalog",
                "3:42 untranslated-text: \"{} unread\" in format!, given to .label(), is written in the code, not taken from a catalog",
            ]
        );
    }

    #[test]
    fn letters_of_any_script_are_letters() {
        let text = view("row().child(text(\"Сохранить\")).child(text(\"保存\")).child(text(\"حفظ\")).child(text(\"गया\"))");
        assert_eq!(findings(&text).len(), 4, "{:?}", findings(&text));
    }

    #[test]
    fn no_letter_no_finding() {
        let (_, c) =
            checked(&view("row().child(text(\"→\")).child(text(\"12:30\")).child(text(\"\")).label(format!(\"{name}: {} · {{}}\", s.n))"));
        assert_eq!((c.findings.len(), c.no_letter), (0, 4), "{:?}", c.findings);
    }

    #[test]
    fn a_key_an_identifier_and_a_test_are_no_finding() {
        let text = format!(
            "{}\n#[cfg(test)]\nmod tests {{ fn t() -> El {{ text(\"In a test\") }} }}",
            view(
                "row().child(text(I18N.text(Key::named(KEYS, \"inbox.title\")))).child(text(\"user_id\")).child(text(\"https://x.dev\")).child(text(\"iPhone\"))"
            )
        );
        let (_, c) = checked(&text);
        assert_eq!((c.findings.len(), c.identifiers), (0, 3), "{:?}", c.findings);
    }

    #[test]
    fn a_reason_silences_one_site() {
        let text = view(concat!(
            "row().child(text(\"mek\")) // i18n-ok(untranslated-text): the product's name\n",
            "    // i18n-ok(untranslated-text): the product's name, as above\n",
            "    // and more about it\n",
            "    .child(text(\"Rune\"))\n",
            "    .child(text(\"Shown\"))",
        ));
        let (_, c) = checked(&text);
        assert_eq!(c.silenced, 2);
        assert_eq!(findings(&text), ["7:17 untranslated-text: \"Shown\" given to text() is written in the code, not taken from a catalog"]);
    }

    #[test]
    fn a_silencer_without_a_reason_leaves_the_finding() {
        assert_eq!(
            findings(&view("row().child(text(\"mek\")) // i18n-ok(untranslated-text)")),
            ["3:18 untranslated-text: `i18n-ok(untranslated-text)` needs a reason: `// i18n-ok(untranslated-text): why`"]
        );
        assert_eq!(findings(&view("row().child(text(\"mek\")) // i18n-ok(untranslated-text):  ")).len(), 1);
    }

    #[test]
    fn a_silencer_that_silences_nothing_is_a_finding() {
        let text = view(concat!(
            "// i18n-ok(untranslated-text): not above the text: a line of code is between\n",
            "let k = 1;\n",
            "row().child(text(\"→\")) // i18n-ok(untranslated-text): no letter, nothing to silence\n",
            "    .child(text(\"Saved\")) // i18n-ok(untranslated-txt): a typo",
        ));
        assert_eq!(
            findings(&text),
            [
                "3:1 i18n-ok: `i18n-ok(untranslated-text)` silences nothing here: remove it",
                "5:24 i18n-ok: `i18n-ok(untranslated-text)` silences nothing here: remove it",
                "6:17 untranslated-text: \"Saved\" given to text() is written in the code, not taken from a catalog",
                "6:27 i18n-ok: no rule is named `untranslated-txt`: the rules are untranslated-text",
            ]
        );
    }

    #[test]
    fn text_given_to_code_it_does_not_follow_is_no_finding() {
        assert_eq!(findings(&view("row().child(text(t(\"Save\"))).label(tr!(\"save\"))")), Vec::<String>::new());
    }

    #[test]
    fn placeholders_are_left_out() {
        assert_eq!(outside_placeholders("{n} of {{all}} {:>8}", true), " of {all} ");
        assert_eq!(outside_placeholders("{n}", false), "{n}");
    }
}
