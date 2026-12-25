//! The comments that silence a rule: at a site, `// i18n-ok(<rule>): <why>`, or in a whole file,
//! `//! i18n-ok(<rule>): <why>` and `// i18n-ok-file(<rule>): <why>`.

/// The mark that begins one.
const MARK: &str = "i18n-ok(";
/// The mark that begins one for the whole file, in any `//` comment.
const FILE_MARK: &str = "i18n-ok-file(";

/// What a [`Silencer`] holds for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Its line, or the one below the comments it is in.
    Site,
    /// The file. `mark` is how it is written: `//! i18n-ok` or `// i18n-ok-file`.
    File { mark: &'static str },
    /// Nothing: a mark for the file that stands after its first item.
    Late,
}

/// A `//` comment with a mark in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Silencer {
    /// Its line, from 1.
    pub(crate) line: usize,
    /// The column of its `//`, in characters from 1.
    pub(crate) column: usize,
    /// What stands between the brackets.
    pub(crate) rule: String,
    /// Whether a reason follows: `): why`.
    pub(crate) reason: bool,
    pub(crate) scope: Scope,
}

/// Each `//` comment of `text` that holds a mark, in order. Strings, characters and block comments are skipped, so
/// `"// i18n-ok(x): y"` in a literal isn't one.
pub(crate) fn silencers(text: &str) -> Vec<Silencer> {
    let mut found = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let (mut i, mut line, mut line_start) = (0, 1, 0);
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    let mut head = Head::default();
    if text.starts_with("#!") && !opens_attribute(&chars) {
        // A script's first line.
        i = chars.iter().position(|&c| c == '\n').unwrap_or(chars.len());
    }
    while i < chars.len() {
        let c = at(i);
        head.see(&chars[i..]);
        match c {
            '\n' => {
                line += 1;
                line_start = i + 1;
                i += 1;
            }
            '/' if at(i + 1) == '/' => {
                let end = chars[i..].iter().position(|&c| c == '\n').map_or(chars.len(), |n| i + n);
                let comment: String = chars[i + 2..end].iter().collect();
                if let Some(s) = silencer(&comment, head.over) {
                    found.push(Silencer { line, column: i - line_start + 1, ..s });
                }
                i = end;
            }
            '/' if at(i + 1) == '*' => {
                let mut depth = 0usize;
                while i < chars.len() {
                    if at(i) == '/' && at(i + 1) == '*' {
                        depth += 1;
                        i += 2;
                    } else if at(i) == '*' && at(i + 1) == '/' {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        if at(i) == '\n' {
                            line += 1;
                            line_start = i + 1;
                        }
                        i += 1;
                    }
                }
            }
            '"' => {
                i += 1;
                while i < chars.len() && at(i) != '"' {
                    if at(i) == '\\' {
                        i += 1;
                    }
                    if at(i) == '\n' {
                        line += 1;
                        line_start = i + 1;
                    }
                    i += 1;
                }
                i += 1;
            }
            // A raw string: `r"..."`, `r#"..."#`, also after `b` or `c`.
            'r' if raw_start(&chars, i) => {
                let hashes = chars[i + 1..].iter().take_while(|&&c| c == '#').count();
                if at(i + 1 + hashes) != '"' {
                    i += 1;
                    continue;
                }
                i += hashes + 2;
                while i < chars.len() && !(at(i) == '"' && (1..=hashes).all(|h| at(i + h) == '#')) {
                    if at(i) == '\n' {
                        line += 1;
                        line_start = i + 1;
                    }
                    i += 1;
                }
                i += hashes + 1;
            }
            // A character, `'"'` or `'\''`, and not a lifetime, `'a`.
            '\'' if at(i + 1) == '\\' => {
                i += 2;
                while i < chars.len() && at(i) != '\'' {
                    i += 1;
                }
                i += 1;
            }
            '\'' if at(i + 2) == '\'' => i += 3,
            _ => i += 1,
        }
    }
    found
}

/// What stands before a file's first item: comments, and attributes of the file, `#![...]`.
#[derive(Debug, Default)]
struct Head {
    /// Whether an item was seen.
    over: bool,
    /// In an attribute, how many of its brackets are open.
    brackets: Option<usize>,
}

impl Head {
    /// Takes the next character of the code, with all that follow it. Not one in a string or a comment.
    fn see(&mut self, rest: &[char]) {
        let Some(c) = rest.first().filter(|_| !self.over) else { return };
        self.brackets = match (self.brackets, c) {
            (Some(open), '[') => Some(open + 1),
            (Some(open), ']') => open.checked_sub(1).filter(|open| *open > 0),
            (Some(open), _) => Some(open),
            (None, '#') if opens_attribute(rest) => Some(0),
            (None, _) => {
                self.over = !(c.is_whitespace() || *c == '/' && matches!(rest.get(1), Some('/' | '*')));
                None
            }
        };
    }
}

/// Whether `rest` begins with `#![`, which may have spaces in it.
fn opens_attribute(rest: &[char]) -> bool {
    rest.starts_with(&['#', '!']) && rest.iter().skip(2).find(|c| !c.is_whitespace()) == Some(&'[')
}

/// Whether the `r` at `i` begins a raw string: it is followed by `"` or `#`, and it is a word of its own or follows a
/// `b` or `c` that is (`br"..."`). `bar#` isn't one.
fn raw_start(chars: &[char], i: usize) -> bool {
    let before = |n: usize| i.checked_sub(n).and_then(|at| chars.get(at)).copied().filter(|&c| c == '_' || c.is_alphanumeric());
    let own_word = match before(1) {
        None => true,
        Some('b' | 'c') => before(2).is_none(),
        Some(_) => false,
    };
    own_word && matches!(chars.get(i + 1), Some('"' | '#'))
}

/// The mark in the text of a comment, after its `//`. `item` is whether an item of the file stands before it: a `//!` there
/// is a module's inside the file, and its mark holds for a site.
fn silencer(comment: &str, item: bool) -> Option<Silencer> {
    let (scope, after) = match (comment.split_once(FILE_MARK), comment.split_once(MARK)) {
        (Some((_, after)), _) => (if item { Scope::Late } else { Scope::File { mark: "// i18n-ok-file" } }, after),
        (None, Some((_, after))) if !item && comment.starts_with('!') => (Scope::File { mark: "//! i18n-ok" }, after),
        (None, after) => (Scope::Site, after?.1),
    };
    let (rule, after) = after.split_once(')')?;
    let reason = after.strip_prefix(':').is_some_and(|why| !why.trim().is_empty());
    Some(Silencer { line: 0, column: 0, rule: rule.trim().to_string(), reason, scope })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(usize, usize, String, bool)> {
        silencers(text).into_iter().map(|s| (s.line, s.column, s.rule, s.reason)).collect()
    }

    #[test]
    fn finds_the_mark_and_whether_it_has_a_reason() {
        let text = "let a = 1; // i18n-ok(untranslated-text): a brand\n  // i18n-ok(untranslated-text)\n/// i18n-ok(x):   \n// other\n";
        assert_eq!(
            found(text),
            [(1, 12, "untranslated-text".into(), true), (2, 3, "untranslated-text".into(), false), (3, 1, "x".into(), false)]
        );
    }

    fn scopes(text: &str) -> Vec<(usize, Scope)> {
        silencers(text).into_iter().map(|s| (s.line, s.scope)).collect()
    }

    #[test]
    fn a_mark_before_the_first_item_can_hold_for_the_file() {
        let doc = Scope::File { mark: "//! i18n-ok" };
        let file = Scope::File { mark: "// i18n-ok-file" };
        let text = "//! A gallery.\n//! i18n-ok(a): why\n// i18n-ok-file(b): why\n// i18n-ok(c): why\nuse x;\n// i18n-ok-file(d): why\n";
        assert_eq!(scopes(text), [(2, doc), (3, file), (4, Scope::Site), (6, Scope::Late)]);
        for before in
            ["#!/usr/bin/env run\n", "/* a\n */", "#![allow(a, reason = \"]\")]\n", "#!\n[cfg_attr(x, y[0])]", "\n#![a] #![b]\n#![c]\n"]
        {
            let lines = before.matches('\n').count() + 1;
            assert_eq!(scopes(&format!("{before}//! i18n-ok(a): why")), [(lines, doc)], "{before:?}");
        }
        // Inside a module of the file it is a comment like any other.
        assert_eq!(scopes("mod a {\n//! i18n-ok(a): why\n}"), [(2, Scope::Site)]);
        assert_eq!(scopes("#[cfg(x)]\n// i18n-ok-file(a): why\nmod a;"), [(2, Scope::Late)]);
    }

    #[test]
    fn a_mark_in_a_string_or_a_block_comment_is_none() {
        let text = concat!(
            "let a = \"// i18n-ok(a): in a string\";\n",
            "let b = r#\"\"// i18n-ok(b): raw\"#;\n",
            "let c = '\"'; let d = '\\''; fn f<'a>(x: &'a str) {} /* // i18n-ok(c): block /* nested */ */\n",
            "let e = br\"// i18n-ok(e): bytes\"; let rr = 1; // i18n-ok(f): after them all\n",
        );
        assert_eq!(found(text), [(4, 47, "f".into(), true)]);
    }

    #[test]
    fn counts_lines_inside_strings_and_comments() {
        let text = "let a = \"one\ntwo\"; /* x\ny */\n// i18n-ok(r): why";
        assert_eq!(found(text), [(4, 1, "r".into(), true)]);
    }
}
