//! The comments that silence a rule at a site: `// i18n-ok(<rule>): <why>`.

/// The mark that begins one.
const MARK: &str = "i18n-ok(";

/// A `//` comment with the mark in it.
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
}

/// Each `//` comment of `text` that holds the mark, in order. Strings, characters and block comments are skipped, so
/// `"// i18n-ok(x): y"` in a literal isn't one.
pub(crate) fn silencers(text: &str) -> Vec<Silencer> {
    let mut found = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let (mut i, mut line, mut line_start) = (0, 1, 0);
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    while i < chars.len() {
        let c = at(i);
        match c {
            '\n' => {
                line += 1;
                line_start = i + 1;
                i += 1;
            }
            '/' if at(i + 1) == '/' => {
                let end = chars[i..].iter().position(|&c| c == '\n').map_or(chars.len(), |n| i + n);
                let comment: String = chars[i + 2..end].iter().collect();
                if let Some(s) = silencer(&comment) {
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

/// The mark in the text of a comment, after its `//`.
fn silencer(comment: &str) -> Option<Silencer> {
    let (_, after) = comment.split_once(MARK)?;
    let (rule, after) = after.split_once(')')?;
    let reason = after.strip_prefix(':').is_some_and(|why| !why.trim().is_empty());
    Some(Silencer { line: 0, column: 0, rule: rule.trim().to_string(), reason })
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
