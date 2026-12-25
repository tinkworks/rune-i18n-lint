//! The rules, on what [`crate::strings::list`] found, and the comments that silence them.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use rune_a11y_lint::{Place, Tree};

use crate::comments::{self, Scope, Silencer};
use crate::roles::Role;
use crate::shapes::{GLUED_SENTENCE, HAND_FORMAT, HAND_PLURAL};
use crate::strings::{Listing, Literal};

pub(crate) const UNTRANSLATED_TEXT: &str = "untranslated-text";
/// The rules on the catalogs, in [`crate::catalogs`]. No comment silences them: JSON has none.
pub(crate) const PLACEHOLDER_MISMATCH: &str = "placeholder-mismatch";
pub(crate) const MISSING_KEY: &str = "missing-key";
pub(crate) const UNUSED_KEY: &str = "unused-key";
/// What a glob of the `--config` file that matches nothing is named, in [`crate::files`].
pub(crate) const EXCLUDE: &str = "exclude";
/// Every rule that `// i18n-ok(<rule>): <why>` can silence.
pub(crate) const RULES: &[&str] = &[UNTRANSLATED_TEXT, GLUED_SENTENCE, HAND_PLURAL, HAND_FORMAT];
/// Every rule it can't.
pub(crate) const CATALOG_RULES: &[&str] = &[PLACEHOLDER_MISMATCH, MISSING_KEY, UNUSED_KEY];
/// What a finding about a silencing comment itself is named.
pub(crate) const SILENCER: &str = "i18n-ok";

/// One mistake.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Finding {
    pub(crate) rule: &'static str,
    pub(crate) file: PathBuf,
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
    /// Findings a comment with a reason silenced.
    pub(crate) silenced: usize,
    /// Text with no letter in it, `"{} · {}"`, or none but hex digits of colors: `"#AABBCC, #112233"`.
    pub(crate) no_letter: usize,
    /// Text that is one word written as code: `user_id`, `serde::Value`, `https://…`, `iPhone`.
    pub(crate) identifiers: usize,
}

/// Every finding in `listing`, and every silencing comment in `tree` that is wrong.
pub(crate) fn check(tree: &Tree, listing: &Listing) -> Checked {
    let silencers: Vec<Vec<Silencer>> = tree.files.iter().map(|f| comments::silencers(&f.text)).collect();
    let path = |file: usize| tree.files.get(file).map_or_default(|f| f.path.clone());
    let mut checked = Checked::default();
    // Each with the index of its file in `tree`.
    let mut found = Vec::new();
    for l in &listing.literals {
        let Role::Text { template } = l.role else { continue };
        let words = outside_placeholders(&l.value, template);
        if !words.chars().any(char::is_alphabetic) || hex_colors(&l.value) {
            checked.no_letter += 1;
        } else if identifier(&words) {
            checked.identifiers += 1;
        } else {
            let message = format!("{} is written in the code, not taken from a catalog", shown(l));
            let Place { file, line, column, .. } = l.place;
            found.push((file, Finding { rule: UNTRANSLATED_TEXT, file: path(file), line, column, message }));
        }
    }
    found.extend(listing.by_hand.iter().map(|b| {
        let message = format!("{} in `{}`, given to {}: {}", b.shape.what, b.written, called(&b.builder, b.method), b.shape.instead);
        (b.file, Finding { rule: b.shape.rule, file: path(b.file), line: b.line, column: b.column, message })
    }));
    let mut used = HashSet::new();
    // For a file and a rule, the comment that silences each line. A file without a silencing comment has none.
    let mut silenced = HashMap::new();
    for (file, mut f) in found {
        let comments = silencers.get(file).filter(|found| !found.is_empty());
        let pardon = comments.zip(tree.files.get(file)).and_then(|(found, source)| {
            let lines = silenced.entry((file, f.rule)).or_insert_with(|| pardons(&source.text, found, f.rule));
            let at_site = lines.get(f.line.checked_sub(1)?).copied().flatten();
            // The nearest first: one for the file only where none is at the site.
            let at = at_site.or_else(|| found.iter().position(|s| s.rule == f.rule && matches!(s.scope, Scope::File { .. })))?;
            Some((at, found.get(at)?))
        });
        if let Some((at, silencer)) = pardon {
            used.insert((file, at));
            if silencer.reason {
                checked.silenced += 1;
                continue;
            }
            // One for the file says so itself, once.
            if silencer.scope == Scope::Site {
                f.message = format!("`i18n-ok({0})` needs a reason: `// i18n-ok({0}): why`", f.rule);
            }
        }
        checked.findings.push(f);
    }
    for (file, found) in silencers.iter().enumerate() {
        for (at, s) in found.iter().enumerate() {
            let message = if used.contains(&(file, at)) {
                match s.scope {
                    Scope::File { mark } if !s.reason => format!("`{mark}({0})` needs a reason: `{mark}({0}): why`", s.rule),
                    _ => continue,
                }
            } else if RULES.contains(&s.rule.as_str()) {
                match s.scope {
                    Scope::Site => format!("`i18n-ok({})` silences nothing here: remove it", s.rule),
                    Scope::File { mark } => format!("`{mark}({})` silences nothing in this file: remove it", s.rule),
                    Scope::Late => format!("`i18n-ok-file({})` holds only before the file's first item: move it there", s.rule),
                }
            } else if CATALOG_RULES.contains(&s.rule.as_str()) {
                format!("no comment silences `{}`: its findings are in a catalog", s.rule)
            } else {
                format!("no rule is named `{}`: the rules are {}", s.rule, RULES.join(", "))
            };
            checked.findings.push(Finding { rule: SILENCER, file: path(file), line: s.line, column: s.column, message });
        }
    }
    sort(&mut checked.findings);
    checked
}

/// By file, line and column.
pub(crate) fn sort(findings: &mut [Finding]) {
    findings.sort_by(|a, b| (&a.file, a.line, a.column).cmp(&(&b.file, b.line, b.column)));
}

/// `"Save" given to .label()`, `"{} unread" in format!, given to text()`.
fn shown(l: &Literal) -> String {
    let value = match l.value.char_indices().nth(60) {
        Some((at, _)) => format!("{:?}...", &l.value[..at]),
        None => format!("{:?}", l.value),
    };
    let builder = called(&l.builder, l.method);
    match &l.in_macro {
        Some(m) => format!("{value} in {m}!, given to {builder},"),
        None => format!("{value} given to {builder}"),
    }
}

/// `text()`, `.label()`.
fn called(builder: &str, method: bool) -> String {
    if method { format!(".{builder}()") } else { format!("{builder}()") }
}

/// For each line of `text`, the silencing comment for `rule` on it or in the comments right above it, the nearest first:
/// its index in `found`, which is in the order of the lines. One pass, so many findings in one long file stay quick.
fn pardons(text: &str, found: &[Silencer], rule: &str) -> Vec<Option<usize>> {
    let mut silencers = found.iter().enumerate().peekable();
    let mut above = None;
    let mut pardons = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let mut here = above;
        while let Some((at, s)) = silencers.next_if(|(_, s)| s.line <= i + 1) {
            if s.rule == rule && s.scope == Scope::Site {
                here = Some(at);
            }
        }
        pardons.push(here);
        above = here.filter(|_| line.trim_start().starts_with("//"));
    }
    pardons
}

/// The text of `value` with a `0` for each `{name}` of a template, which has no letter and keeps what stands on its two
/// sides from being read as one word: `{{` and `}}` are a brace.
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
                out.push('0');
            }
            c => out.push(c),
        }
    }
    out
}

/// One word written as code, not as a person writes: `user_id`, `serde::Value`, `https://…`, `iPhone`. Not with a letter
/// outside ASCII: a sentence of a script without spaces, `在GitHub上打开`, looks like one word.
fn identifier(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || text.chars().any(|c| c.is_whitespace() || (c.is_alphabetic() && !c.is_ascii())) {
        return false;
    }
    let camel = text.chars().zip(text.chars().skip(1)).any(|(a, b)| a.is_lowercase() && b.is_uppercase());
    camel || text.contains('_') || text.contains("::") || text.contains("://")
}

/// Only hex colors, separated by commas and spaces: `#fff`, `#AABBCC, #112233`. They read the same in every language.
fn hex_colors(text: &str) -> bool {
    let mut colors = text.split([',', ' ']).filter(|c| !c.is_empty()).peekable();
    colors.peek().is_some()
        && colors.all(|c| {
            c.strip_prefix('#').is_some_and(|hex| matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()))
        })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use rune_a11y_lint::{Names, read_files};

    use super::*;
    use crate::config::Words;
    use crate::strings;

    /// `line:column rule: message`, for each finding in `text`.
    fn findings(text: &str) -> Vec<String> {
        checked(text).1.findings.iter().map(|f| format!("{}:{} {}: {}", f.line, f.column, f.rule, f.message)).collect()
    }

    fn checked(text: &str) -> (Tree, Checked) {
        let tree = read_files(vec![(PathBuf::from("src/lib.rs"), text.to_string())], &Names::default()).expect("it parses");
        let checked = check(&tree, &strings::list(&tree, &Words::default(), true));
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
    fn hex_colors_are_counted_with_text_without_a_letter() {
        let (_, c) = checked(&view(concat!(
            "row().child(row().label(\"Accent\").placeholder(\"#AABBCC, #112233\", s.faint))\n",
            ".child(row().label(\"Border\").placeholder(\"#fff\", s.faint))\n",
            ".child(row().label(\"Name\").placeholder(\"Type a name\", s.faint))",
        )));
        let reported: Vec<_> = c.findings.iter().filter_map(|f| f.message.split('"').nth(1)).collect();
        assert_eq!(reported, ["Accent", "Border", "Name", "Type a name"]);
        assert_eq!(c.no_letter, 2);
    }

    #[test]
    fn a_hex_color_has_a_sign_and_3_4_6_or_8_hex_digits() {
        for colors in ["#AABBCC, #112233", "#fff", "#fffa", "#AABBCC80", "#abc #DEF", " #aAbBcC,#123 "] {
            assert!(hex_colors(colors), "{colors}");
        }
        for text in ["#Accent", "Use #AABBCC", "#AABBCC or #112233", "AABBCC", "#ab", "#abcde", "#abcdefa", "#ggg", "#é1", "#", ", ", ""] {
            assert!(!hex_colors(text), "{text}");
        }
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
    fn a_reason_for_the_file_silences_each_site() {
        let body = view("row().child(text(\"One\")).child(text(\"Two\"))\n.label(s.names.join(\", \"))");
        for mark in ["//! i18n-ok(untranslated-text): a gallery\n", "// i18n-ok-file(untranslated-text): a gallery\n"] {
            let (_, c) = checked(&format!("{mark}{body}"));
            assert_eq!((c.silenced, c.findings.iter().map(|f| f.rule).collect::<Vec<_>>()), (2, vec![HAND_FORMAT]), "{mark}");
        }
        // The nearest counts: one at the site without a reason leaves its finding.
        let near = body.replace("\n.label", " // i18n-ok(untranslated-text)\n.label");
        let (_, c) = checked(&format!("//! i18n-ok(untranslated-text): a gallery\n{near}"));
        assert_eq!((c.silenced, c.findings.len()), (0, 4), "{:?}", c.findings);
    }

    #[test]
    fn a_silencer_for_the_file_that_is_wrong_is_a_finding() {
        let one = view("text(\"One\")");
        let written = "untranslated-text: \"One\" given to text() is written in the code, not taken from a catalog";
        assert_eq!(
            findings(&format!("//! i18n-ok(untranslated-text)\n{one}")),
            [
                "1:1 i18n-ok: `//! i18n-ok(untranslated-text)` needs a reason: `//! i18n-ok(untranslated-text): why`".to_string(),
                format!("4:6 {written}"),
            ]
        );
        assert_eq!(
            findings(&format!("// i18n-ok-file(hand-plural): none\n{one}\n// i18n-ok-file(untranslated-text): late")),
            [
                "1:1 i18n-ok: `// i18n-ok-file(hand-plural)` silences nothing in this file: remove it".to_string(),
                format!("4:6 {written}"),
                "6:1 i18n-ok: `i18n-ok-file(untranslated-text)` holds only before the file's first item: move it there".to_string(),
            ]
        );
    }

    #[test]
    fn a_silencer_that_silences_nothing_is_a_finding() {
        let text = view(concat!(
            "// i18n-ok(untranslated-text): not above the text: a line of code is between\n",
            "let k = 1;\n",
            "row().child(text(\"→\")) // i18n-ok(untranslated-text): no letter, nothing to silence\n",
            "    .child(text(\"Saved\")) // i18n-ok(untranslated-txt): a typo\n",
            "    // i18n-ok(unused-key): a rule on the catalogs",
        ));
        assert_eq!(
            findings(&text),
            [
                "3:1 i18n-ok: `i18n-ok(untranslated-text)` silences nothing here: remove it",
                "5:24 i18n-ok: `i18n-ok(untranslated-text)` silences nothing here: remove it",
                "6:17 untranslated-text: \"Saved\" given to text() is written in the code, not taken from a catalog",
                "6:27 i18n-ok: no rule is named `untranslated-txt`: the rules are untranslated-text, glued-sentence, hand-plural, hand-format",
                "7:5 i18n-ok: no comment silences `unused-key`: its findings are in a catalog",
            ]
        );
    }

    #[test]
    fn each_rule_is_silenced_only_by_its_own_name() {
        let hand = "text(if s.n == 1 { s.one.join(\", \") } else { format!(\"{} {}\", I18N.text(A), s.n) })";
        let rules = |comments: &str| checked(&view(&format!("{comments}{hand}"))).1.findings.iter().map(|f| f.rule).collect::<Vec<_>>();
        assert_eq!(rules(""), [HAND_PLURAL, HAND_FORMAT, GLUED_SENTENCE]);
        assert_eq!(rules("// i18n-ok(hand-plural): a page\n"), [HAND_FORMAT, GLUED_SENTENCE]);
        assert_eq!(rules("// i18n-ok(hand-format): names of files\n"), [HAND_PLURAL, GLUED_SENTENCE]);
        assert_eq!(rules("// i18n-ok(glued-sentence): a code\n"), [HAND_PLURAL, HAND_FORMAT]);
        assert_eq!(rules("// i18n-ok(untranslated-text): none\n"), [SILENCER, HAND_PLURAL, HAND_FORMAT, GLUED_SENTENCE]);
        assert_eq!(rules("// i18n-ok(hand-plural): a\n// i18n-ok(hand-format): b\n// i18n-ok(glued-sentence): c\n"), Vec::<&str>::new());
        assert_eq!(rules("// i18n-ok(hand-plural)\n").len(), 3);
    }

    #[test]
    fn text_given_to_code_it_does_not_follow_is_no_finding() {
        assert_eq!(findings(&view("row().child(text(t(\"Save\"))).label(tr!(\"save\"))")), Vec::<String>::new());
    }

    #[test]
    fn placeholders_are_left_out() {
        assert_eq!(outside_placeholders("{n} of {{all}} {:>8}", true), "0 of {all} 0");
        assert_eq!(outside_placeholders("{n}", false), "{n}");
        assert_eq!(findings(&view("text(format!(\"Hello{}World\", s.n))")).len(), 1);
        assert_eq!(findings(&view("text(format!(concat!(\"{name}\", \"→\"), name = 1))")), Vec::<String>::new());
    }

    #[test]
    fn an_identifier_is_one_word_written_as_code() {
        for code in ["user_id", "serde::Value", "https://x.dev", "iPhone", " user_id "] {
            assert!(identifier(code), "{code}");
        }
        for text in ["Save", "Open user_id", "在GitHub上打开", "e.g.", ""] {
            assert!(!identifier(text), "{text}");
        }
    }

    #[test]
    fn the_nearest_comment_for_the_rule_silences() {
        let text = "// i18n-ok(a)\n// i18n-ok(b): other\n// more\nx // i18n-ok(a): near\ny";
        assert_eq!(pardons(text, &comments::silencers(text), "a"), [Some(0), Some(0), Some(0), Some(2), None]);
    }
}
