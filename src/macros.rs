//! The app's own `macro_rules!` macros that name a message: `t!("inbox.title")`, when `t!` does nothing with its argument
//! but give it to `rune-i18n`'s `Key::named` or `PluralKey::named`. In doubt an argument is no key.

use std::collections::HashMap;

use proc_macro2::{LexError, TokenStream, TokenTree};
use rune_a11y_lint::Tree;
use syn::punctuated::Punctuated;
use syn::{Expr, Lit, Token};

use crate::roles::NAMED;

/// The rules of each macro a tree defines, by its name. Several macros with one name are taken together: which of them a
/// call means isn't known.
#[derive(Debug, Default)]
pub(crate) struct Macros(HashMap<String, Vec<Rule>>);

/// One `(matcher) => { body }`.
#[derive(Debug, PartialEq, Eq)]
struct Rule {
    /// For each argument, from the first, whether it is a key.
    keys: Vec<bool>,
    /// Whether it may take more than these, or something else after them: `$($rest:tt)*`.
    open: bool,
}

/// The tokens of a Rust file.
pub(crate) fn tokens(text: &str) -> Result<TokenStream, LexError> {
    // A script's first line isn't Rust; `#![...]` is.
    let script = text.starts_with("#!") && !text[2..].trim_start().starts_with('[');
    if script { text.split_once('\n').map_or("", |(_, rest)| rest) } else { text }.parse()
}

impl Macros {
    pub(crate) fn of(tree: &Tree) -> Macros {
        let mut macros = Macros::default();
        // The reader has parsed each file. One that has no tokens all the same has no macro known here.
        for tokens in tree.files.iter().filter(|f| f.text.contains("macro_rules")).filter_map(|f| tokens(&f.text).ok()) {
            macros.add(tokens);
        }
        macros
    }

    /// Adds every macro defined in `tokens`, at any depth.
    fn add(&mut self, tokens: TokenStream) {
        let mut open = vec![tokens];
        while let Some(tokens) = open.pop() {
            let tokens: Vec<TokenTree> = tokens.into_iter().collect();
            for at in tokens.windows(4) {
                if let [TokenTree::Ident(rules), bang, TokenTree::Ident(name), TokenTree::Group(g)] = at
                    && rules == "macro_rules"
                    && is(bang, '!')
                {
                    self.0.entry(name.to_string()).or_default().extend(rules_of(g.stream()));
                }
            }
            open.extend(tokens.into_iter().filter_map(|t| if let TokenTree::Group(g) = t { Some(g.stream()) } else { None }));
        }
    }

    /// The first byte of each string literal that the call `m` gives as a key.
    pub(crate) fn keys(&self, m: &syn::Macro) -> Vec<usize> {
        let mut path: Vec<String> = m.path.segments.iter().map(|s| s.ident.to_string()).collect();
        let Some(rules) = path.pop().and_then(|name| self.0.get(&name)) else { return Vec::new() };
        // `other::t!` may be another crate's.
        if m.path.leading_colon.is_some() || !path.iter().all(|s| matches!(s.as_str(), "crate" | "self" | "super")) {
            return Vec::new();
        }
        let Ok(args) = m.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated) else { return Vec::new() };
        let is_key = |at: usize| {
            let mut may_take = rules.iter().filter(|r| r.keys.len() == args.len() || (r.open && r.keys.len() <= args.len())).peekable();
            may_take.peek().is_some() && may_take.all(|r| r.keys.get(at) == Some(&true))
        };
        let literal = |e: &Expr| match e {
            Expr::Lit(l) => {
                if let Lit::Str(s) = &l.lit {
                    Some(s.span().byte_range().start)
                } else {
                    None
                }
            }
            _ => None,
        };
        args.iter().enumerate().filter(|(at, _)| is_key(*at)).filter_map(|(_, e)| literal(e)).collect()
    }
}

/// The rules in the braces of a `macro_rules!`.
fn rules_of(tokens: TokenStream) -> Vec<Rule> {
    let tokens: Vec<TokenTree> = tokens.into_iter().collect();
    let rules = tokens.split(|t| is(t, ';')).filter(|rule| !rule.is_empty());
    let rule = |tokens: &[TokenTree]| match tokens {
        [TokenTree::Group(matcher), equals, greater, TokenTree::Group(body)] if is(equals, '=') && is(greater, '>') => {
            let (names, open) = parameters(matcher.stream());
            let body: Vec<TokenTree> = body.stream().into_iter().collect();
            Rule { keys: names.iter().map(|name| only_names(&body, name)).collect(), open }
        }
        // Not understood, so it may take anything.
        _ => Rule { keys: Vec::new(), open: true },
    };
    rules.map(rule).collect()
}

/// The names of the parameters `$name:fragment` that `matcher` begins with, a comma between two, and whether anything but
/// an optional last comma follows them.
fn parameters(matcher: TokenStream) -> (Vec<String>, bool) {
    let tokens: Vec<TokenTree> = matcher.into_iter().collect();
    let (mut names, mut rest) = (Vec::new(), tokens.as_slice());
    while let [dollar, TokenTree::Ident(name), colon, TokenTree::Ident(_), after @ ..] = rest
        && is(dollar, '$')
        && is(colon, ':')
    {
        names.push(name.to_string());
        rest = after;
        match after {
            [comma, after @ ..] if is(comma, ',') => rest = after,
            _ => break,
        }
    }
    let last_comma = match rest {
        [] => true,
        // `$(,)?`
        [dollar, TokenTree::Group(g), _] => is(dollar, '$') && g.stream().to_string() == ",",
        _ => false,
    };
    (names, !last_comma)
}

/// Whether `body` gives the parameter `name` to `Key::named` or `PluralKey::named` as the key, and does nothing else with it.
fn only_names(body: &[TokenTree], name: &str) -> bool {
    let (mut uses, mut keys) = (0_usize, 0_usize);
    count(body, name, &mut uses, &mut keys);
    uses > 0 && uses == keys
}

/// Counts the uses of the parameter `name` in `body`, and those that are the key of a message.
fn count(body: &[TokenTree], name: &str, uses: &mut usize, keys: &mut usize) {
    let parameter = |tokens: &[TokenTree]| matches!(tokens, [dollar, TokenTree::Ident(n)] if is(dollar, '$') && n == name);
    *uses += body.windows(2).filter(|t| parameter(t)).count();
    for (at, t) in body.iter().enumerate() {
        let TokenTree::Group(g) = t else { continue };
        let inner: Vec<TokenTree> = g.stream().into_iter().collect();
        if names_a_message(&body[..at]) && inner.split(|t| is(t, ',')).nth(1).is_some_and(parameter) {
            *keys += 1;
        }
        count(&inner, name, uses, keys);
    }
}

/// Whether `before` ends with `Key::named` or `PluralKey::named`.
fn names_a_message(before: &[TokenTree]) -> bool {
    let [.., TokenTree::Ident(of), a, b, TokenTree::Ident(named)] = before else { return false };
    is(a, ':') && is(b, ':') && NAMED.iter().any(|path| matches!(path, [x, y] if of == x && named == y))
}

fn is(t: &TokenTree, sign: char) -> bool {
    matches!(t, TokenTree::Punct(p) if p.as_char() == sign)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The string literals that `call` gives as keys to the macros `source` defines. None has a `\"` in it.
    fn keys(source: &str, call: &str) -> Vec<String> {
        let mut macros = Macros::default();
        macros.add(tokens(source).expect("it has tokens"));
        let m: syn::ExprMacro = syn::parse_str(call).expect("it parses");
        macros.keys(&m.mac).into_iter().map(|at| call[at + 1..].split('"').next().unwrap_or_default().to_string()).collect()
    }

    #[test]
    fn an_argument_given_only_to_named_is_a_key() {
        for rules in [
            "($k:expr) => { Key::named(KEYS, $k) };",
            "($k:literal $(,)?) => {{ const K: rune_i18n::Key = rune_i18n::Key::named($crate::KEYS, $k); K }}",
            "($k:tt) => { I18N.plural(PluralKey::named(PLURALS, $k,), 2) }",
            "($k:literal) => { if x() { Key::named(A, $k) } else { Key::named(B, $k) } }",
            "($k:expr $(, $n:ident = $v:expr)*) => { I18N.format(Key::named(KEYS, $k), &[$((stringify!($n), $v)),*]) }",
        ] {
            let source = format!("mod i18n {{ macro_rules! t {{ {rules} }} }}");
            for call in ["t!(\"a.b\")", "t![\"a.b\",]", "crate::t!(\"a.b\")"] {
                assert_eq!(keys(&source, call), ["a.b"], "{rules} {call}");
            }
        }
    }

    #[test]
    fn an_argument_used_otherwise_is_no_key() {
        for body in [
            "$k",
            "tr($k)",
            "Key::named($k, KEYS)",
            "Key::named(KEYS, concat!(\"inbox.\", $k))",
            "Key::new(KEYS, $k)",
            "Other::named(KEYS, $k)",
            "{ log($k); Key::named(KEYS, $k) }",
            "Key::named(KEYS, \"fixed\")",
        ] {
            assert_eq!(keys(&format!("macro_rules! t {{ ($k:expr) => {{ {body} }} }}"), "t!(\"Save\")"), [""; 0], "{body}");
        }
    }

    #[test]
    fn only_the_argument_that_is_the_key_is_one() {
        let source = "macro_rules! t { ($a:expr, $k:literal, $($rest:tt)*) => { show($a, Key::named(KEYS, $k), $($rest)*) } }";
        assert_eq!(keys(source, "t!(\"Save\", \"a.b\", \"Now\")"), ["a.b"]);
        // Not a literal by itself, or not that many arguments.
        assert_eq!(keys(source, "t!(\"Save\", concat!(\"a\", \"b\"), \"Now\")"), [""; 0]);
        assert_eq!(keys(source, "t!(\"Save\")"), [""; 0]);
        // A comma of an argument's own separates none.
        assert_eq!(keys(source, "t!(f::<A, B>(), \"a.b\", \"Now\")"), ["a.b"]);
    }

    /// Every rule that may take a call must make a key of the argument.
    #[test]
    fn rules_that_differ_are_told_apart_by_the_number_of_arguments_only() {
        let named = "($k:literal) => { Key::named(KEYS, $k) };";
        let two = format!("macro_rules! t {{ {named} ($id:literal, $s:literal) => {{ show($id, $s) }}; }}");
        assert_eq!(keys(&two, "t!(\"a.b\")"), ["a.b"]);
        assert_eq!(keys(&two, "t!(\"id\", \"Save\")"), [""; 0]);
        for other in ["(\"Save\") => { \"Save\" }", "($($s:tt)*) => { concat!($($s)*) }", "(@x $s:expr) => { $s }"] {
            assert_eq!(keys(&format!("macro_rules! t {{ {other}; {named} }}"), "t!(\"Save\")"), [""; 0], "{other}");
        }
    }

    #[test]
    fn a_macro_of_the_same_name_that_differs_leaves_doubt() {
        let one = "macro_rules! t { ($k:expr) => { Key::named(KEYS, $k) } }";
        assert_eq!(keys(&format!("{one}\n{one}"), "t!(\"a.b\")"), ["a.b"]);
        assert_eq!(keys(&format!("{one}\nmod b {{ macro_rules! t {{ ($k:expr) => {{ $k }} }} }}"), "t!(\"a.b\")"), [""; 0]);
        assert_eq!(keys(one, "other::t!(\"a.b\")"), [""; 0]);
        assert_eq!(keys(one, "::t!(\"a.b\")"), [""; 0]);
    }
}
