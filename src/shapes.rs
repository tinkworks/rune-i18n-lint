//! Text put together or formatted by hand in an argument of a text builder: a sentence joined from pieces, a plural
//! chosen by comparing with 1, a number, date or list formatted without `rune-i18n`.

use std::ops::Range;

use proc_macro2::{TokenStream, TokenTree};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{BinOp, Expr, Lit, Pat, Stmt, Token};

use crate::roles::{CONCAT, FORMAT, KEEP, KEEP_RECEIVER, NAMED, ends_with, path};

pub(crate) const GLUED_SENTENCE: &str = "glued-sentence";
pub(crate) const HAND_PLURAL: &str = "hand-plural";
pub(crate) const HAND_FORMAT: &str = "hand-format";

/// The methods of rune-i18n's `I18n` that give a message, and how many arguments each has: chrono's `.format("%H:%M")`
/// has one.
const MESSAGE: &[(&str, usize)] = &[
    ("format", 2),
    ("format_args", 2),
    ("plural", 2),
    ("plural_decimal", 2),
    ("plural_form", 2),
    ("plural_format", 3),
    ("plural_format_decimal", 3),
    ("plural_format_i64", 3),
    ("plural_i64", 2),
    ("text", 1),
    ("text_in", 2),
];
/// What stands between texts that are read apart, not as one sentence: `"{} · {}"`.
const APART: &[char] = &['·', '•', '|', '\n'];
/// What stands between the items of a list in a sentence.
const LIST: &[char] = &[',', ';', '،', '、'];

/// One mistake in an argument.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Shape {
    pub(crate) rule: &'static str,
    /// Its first byte in the argument.
    pub(crate) at: usize,
    /// The bytes of the whole expression it is.
    pub(crate) source: Range<usize>,
    /// What was done by hand.
    pub(crate) what: String,
    /// What to do instead.
    pub(crate) instead: &'static str,
}

/// Every mistake in `argument`. What only decides which text it is, a condition or a pattern, isn't looked at.
pub(crate) fn of(argument: &Expr) -> Vec<Shape> {
    let mut shapes = Shapes { found: Vec::new(), glued: false };
    shapes.visit_expr(argument);
    shapes.found
}

struct Shapes {
    found: Vec<Shape>,
    /// Inside a sentence already found to be glued: its parts aren't found again.
    glued: bool,
}

impl Shapes {
    fn add(&mut self, rule: &'static str, at: &impl Spanned, whole: &impl Spanned, what: String, instead: &'static str) {
        self.found.push(Shape { rule, at: at.span().byte_range().start, source: whole.span().byte_range(), what, instead });
    }

    fn plural(&mut self, at: &impl Spanned) {
        let instead = "other languages have other plural forms: use a plural message (`I18n::plural`)";
        self.add(HAND_PLURAL, at, at, "a plural chosen by comparing with 1".to_string(), instead);
    }

    /// An `if` and each `else if` after it: one plural at most.
    fn if_chain(&mut self, first: &syn::ExprIf) {
        let mut found = false;
        let mut next = first;
        loop {
            if !found && beside_one(&next.cond) && has_text(|v| visit_branches(v, next)) {
                self.plural(next);
                found = true;
            }
            self.visit_block(&next.then_branch);
            match next.else_branch.as_ref().map(|(_, e)| &**e) {
                Some(Expr::If(i)) => next = i,
                Some(e) => return self.visit_expr(e),
                None => return,
            }
        }
    }

    /// The placeholders of a template that format a number.
    fn template(&mut self, template: &Expr) {
        let Some(text) = literal(template) else { return };
        let by_hand = placeholders(&text).into_iter().find(Placeholder::formats_number);
        if let Some(p) = by_hand {
            let what = format!("a number formatted by hand with `{{:{}}}`", p.spec);
            self.add(HAND_FORMAT, template, template, what, "use `I18n::decimal`, or `I18n::time` for a time");
        }
    }

    fn method(&mut self, m: &syn::ExprMethodCall) {
        let name = m.method.to_string();
        let (Some(arg), 1) = (m.args.first(), m.args.len()) else { return };
        let given = literal(arg);
        let list = given.as_deref().is_some_and(separates_a_list);
        let date = match name.as_str() {
            "strftime" => true,
            // Of chrono, or with a format in a constant.
            "format" => given.as_deref().is_none_or(|g| g.contains('%')),
            _ => false,
        };
        if date {
            let what = format!("a date formatted by hand with `.{name}()`");
            self.add(HAND_FORMAT, &m.method, m, what, "use `I18n::date`, `I18n::time` or `I18n::date_time`");
        } else if let (true, "join", Some(given)) = (list, name.as_str(), given) {
            let what = format!("a list joined by hand with `.join({given:?})`");
            self.add(HAND_FORMAT, &m.method, m, what, "use `I18n::list` or `I18n::list_or`");
        }
    }
}

impl<'ast> Visit<'ast> for Shapes {
    fn visit_expr(&mut self, e: &'ast Expr) {
        let outside = self.glued;
        if !self.glued
            && let Some(by) = joins(e)
            && glued(e)
        {
            let what = format!("translated text joined with other pieces by {by}");
            self.add(GLUED_SENTENCE, e, e, what, "another language may order them differently: make it one message with placeholders");
            self.glued = true;
        }
        match e {
            Expr::If(i) => self.if_chain(i),
            Expr::Match(m) => {
                if one_and_others(m) && has_text(|v| m.arms.iter().for_each(|a| v.visit_expr(&a.body))) {
                    self.plural(m);
                }
                m.arms.iter().for_each(|a| self.visit_expr(&a.body));
            }
            Expr::MethodCall(m) => {
                self.method(m);
                visit::visit_expr(self, e);
            }
            _ => visit::visit_expr(self, e),
        }
        self.glued = outside;
    }

    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        let Some((format, args)) = followed(m) else { return };
        if let (true, Some(template)) = (format, args.first()) {
            self.template(template);
        }
        for a in &args {
            // `n = count`: the name isn't a value.
            self.visit_expr(if let Expr::Assign(a) = a { &a.right } else { a });
        }
    }
}

/// The arguments of `format!`, `format_args!` or `concat!`, and whether the first is a template. `None` for another macro.
fn followed(m: &syn::Macro) -> Option<(bool, Vec<Expr>)> {
    let name = m.path.segments.last()?.ident.to_string();
    let format = FORMAT.contains(&name.as_str());
    if !format && !CONCAT.contains(&name.as_str()) {
        return None;
    }
    let args = m.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated).ok()?;
    Some((format, args.into_iter().collect()))
}

/// The value of a string literal, or of a `concat!` of them.
fn literal(e: &Expr) -> Option<String> {
    match e {
        Expr::Lit(l) => match &l.lit {
            Lit::Str(s) => Some(s.value()),
            _ => None,
        },
        Expr::Paren(p) => literal(&p.expr),
        Expr::Group(g) => literal(&g.expr),
        Expr::Reference(r) => literal(&r.expr),
        Expr::Macro(m) => match followed(&m.mac)? {
            (false, args) => args.iter().map(literal).collect(),
            _ => None,
        },
        _ => None,
    }
}

/// `", "`, `" and "`, `" & "`. Not `"/"`, `" "` or a file's name.
fn separates_a_list(s: &str) -> bool {
    s.contains(LIST) || (s.starts_with(char::is_whitespace) && s.contains(|c: char| c.is_alphabetic() || c == '&'))
}

// Plurals.

/// Whether a condition compares with 1, or with 2 where that means the same: `n == 1`, `n > 1`, `n < 2`.
fn beside_one(e: &Expr) -> bool {
    match e {
        Expr::Paren(p) => beside_one(&p.expr),
        Expr::Group(g) => beside_one(&g.expr),
        Expr::Unary(u) => beside_one(&u.expr),
        Expr::Binary(b) => {
            let (left, right) = (integer(&b.left), integer(&b.right));
            match b.op {
                BinOp::And(_) | BinOp::Or(_) => beside_one(&b.left) || beside_one(&b.right),
                BinOp::Eq(_) | BinOp::Ne(_) => left == Some(1) || right == Some(1),
                BinOp::Gt(_) | BinOp::Le(_) => right == Some(1) || left == Some(2),
                BinOp::Lt(_) | BinOp::Ge(_) => right == Some(2) || left == Some(1),
                _ => false,
            }
        }
        _ => false,
    }
}

fn integer(e: &Expr) -> Option<u64> {
    match e {
        Expr::Lit(l) => number(&l.lit),
        Expr::Paren(p) => integer(&p.expr),
        Expr::Group(g) => integer(&g.expr),
        Expr::Reference(r) => integer(&r.expr),
        _ => None,
    }
}

fn number(l: &Lit) -> Option<u64> {
    if let Lit::Int(n) = l { n.base10_parse().ok() } else { None }
}

/// `match n { 1 => .., _ => .. }`, also with an arm for 0. Not a `match` with an arm for 2 or 3: it tells numbers apart.
fn one_and_others(m: &syn::ExprMatch) -> bool {
    fn numbers(p: &Pat, found: &mut Vec<u64>, others: &mut bool) {
        match p {
            Pat::Lit(l) => match number(&l.lit) {
                Some(n) => found.push(n),
                None => *others = true,
            },
            Pat::Or(o) => o.cases.iter().for_each(|p| numbers(p, found, others)),
            Pat::Paren(p) => numbers(&p.pat, found, others),
            _ => *others = true,
        }
    }
    let (mut found, mut others) = (Vec::new(), false);
    m.arms.iter().for_each(|a| numbers(&a.pat, &mut found, &mut others));
    others && found.contains(&1) && found.iter().all(|n| *n < 2)
}

/// Whether what `walk` visits has a string literal, a key or a message in it.
fn has_text(walk: impl FnOnce(&mut HasText)) -> bool {
    let mut has = HasText(false);
    walk(&mut has);
    has.0
}

struct HasText(bool);

impl<'ast> Visit<'ast> for HasText {
    /// The branches alone: a literal in the condition isn't text.
    fn visit_expr_if(&mut self, i: &'ast syn::ExprIf) {
        visit_branches(self, i);
    }

    fn visit_lit_str(&mut self, _: &'ast syn::LitStr) {
        self.0 = true;
    }

    fn visit_expr_method_call(&mut self, m: &'ast syn::ExprMethodCall) {
        self.0 |= message(m);
        visit::visit_expr_method_call(self, m);
    }

    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        self.0 |= string_in(m.tokens.clone());
    }
}

fn visit_branches(v: &mut HasText, i: &syn::ExprIf) {
    v.visit_block(&i.then_branch);
    if let Some((_, e)) = &i.else_branch {
        v.visit_expr(e);
    }
}

fn string_in(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|t| match t {
        TokenTree::Group(g) => string_in(g.stream()),
        TokenTree::Literal(l) => syn::parse_str::<syn::LitStr>(&l.to_string()).is_ok(),
        _ => false,
    })
}

// Sentences.

/// A part of a joined text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Piece {
    /// From the catalog.
    Translated,
    /// A literal with a letter in it, or a value.
    Other,
    /// What is before it and what is after it are read apart.
    Apart,
}

/// What joins the pieces of `e`, when something does.
fn joins(e: &Expr) -> Option<String> {
    match e {
        Expr::Binary(b) if matches!(b.op, BinOp::Add(_)) => Some("`+`".to_string()),
        Expr::Macro(m) => followed(&m.mac).and_then(|_| Some(format!("`{}!`", m.mac.path.segments.last()?.ident))),
        _ => None,
    }
}

/// Whether translated text and something else are read as one.
fn glued(e: &Expr) -> bool {
    let mut all = Vec::new();
    pieces(e, &mut all);
    all.split(|p| *p == Piece::Apart).any(|together| together.len() > 1 && together.contains(&Piece::Translated))
}

/// The pieces that `e`, a text, is joined from.
fn pieces(e: &Expr, out: &mut Vec<Piece>) {
    match e {
        Expr::Lit(l) => match &l.lit {
            Lit::Str(s) => words(&s.value(), out),
            _ => out.push(Piece::Other),
        },
        Expr::Paren(p) => pieces(&p.expr, out),
        Expr::Group(g) => pieces(&g.expr, out),
        Expr::Reference(r) => pieces(&r.expr, out),
        Expr::Block(b) => match b.block.stmts.last() {
            Some(Stmt::Expr(e, None)) => pieces(e, out),
            _ => out.push(Piece::Other),
        },
        Expr::Binary(b) if matches!(b.op, BinOp::Add(_)) => {
            pieces(&b.left, out);
            pieces(&b.right, out);
        }
        Expr::If(i) => {
            let mut then = Vec::new();
            if let Some(Stmt::Expr(e, None)) = i.then_branch.stmts.last() {
                pieces(e, &mut then);
            }
            let mut other = Vec::new();
            if let Some((_, e)) = &i.else_branch {
                pieces(e, &mut other);
            }
            one_of(&[then, other], out);
        }
        Expr::Match(m) => {
            let arm = |a: &syn::Arm| {
                let mut arm = Vec::new();
                pieces(&a.body, &mut arm);
                arm
            };
            one_of(&m.arms.iter().map(arm).collect::<Vec<_>>(), out);
        }
        Expr::MethodCall(m) if message(m) => out.push(Piece::Translated),
        Expr::MethodCall(m) if m.args.is_empty() && KEEP_RECEIVER.iter().any(|k| m.method == k) => pieces(&m.receiver, out),
        // `i18n.text(key).to_uppercase()`
        Expr::MethodCall(m) => {
            let mut on = Vec::new();
            pieces(&m.receiver, &mut on);
            out.push(if on.contains(&Piece::Translated) { Piece::Translated } else { Piece::Other });
        }
        Expr::Call(c) => match c.args.first() {
            None if ends_with(&path(c), &["String", "new"]) => {}
            Some(a) if c.args.len() == 1 && KEEP.iter().any(|k| ends_with(&path(c), k)) => pieces(a, out),
            _ => out.push(if c.args.iter().any(names_message) { Piece::Translated } else { Piece::Other }),
        },
        Expr::Macro(m) => match followed(&m.mac) {
            Some((true, args)) => format_pieces(&args, out),
            Some((false, args)) => args.iter().for_each(|a| pieces(a, out)),
            None => out.push(Piece::Other),
        },
        _ => out.push(Piece::Other),
    }
}

/// The pieces of a choice: one, or none when each branch is only a sign. It is kept apart from what is before or after it
/// when each branch with something in it is.
fn one_of(branches: &[Vec<Piece>], out: &mut Vec<Piece>) {
    let apart = |end: fn(&[Piece]) -> Option<&Piece>| {
        let mut ends = branches.iter().filter_map(|b| end(b)).peekable();
        ends.peek().is_some() && ends.all(|p| *p == Piece::Apart)
    };
    if apart(<[Piece]>::first) {
        out.push(Piece::Apart);
    }
    out.extend([Piece::Translated, Piece::Other].into_iter().find(|p| branches.iter().any(|b| b.contains(p))));
    if apart(<[Piece]>::last) {
        out.push(Piece::Apart);
    }
}

/// The pieces of a literal: one for the words between two signs that keep texts apart.
fn words(text: &str, out: &mut Vec<Piece>) {
    for (i, part) in text.split(APART).enumerate() {
        if i > 0 {
            out.push(Piece::Apart);
        }
        if part.contains(char::is_alphabetic) {
            out.push(Piece::Other);
        }
    }
}

/// The pieces of `format!`: its template's words, and what is put into it, in the template's order.
fn format_pieces(args: &[Expr], out: &mut Vec<Piece>) {
    let Some((template, given)) = args.split_first() else { return };
    let Some(template) = literal(template) else { return out.push(Piece::Other) };
    let mut in_order = 0;
    let mut end = 0;
    for p in placeholders(&template) {
        words(&template[end..p.start], out);
        end = p.end;
        // `{:.*}` takes the precision first.
        in_order += usize::from(p.spec.contains(".*"));
        let value = if p.name.is_empty() {
            in_order += 1;
            given.get(in_order - 1)
        } else if let Ok(at) = p.name.parse::<usize>() {
            given.get(at)
        } else {
            given.iter().find_map(|a| match a {
                Expr::Assign(a) if matches!(&*a.left, Expr::Path(n) if n.path.is_ident(&p.name)) => Some(&*a.right),
                _ => None,
            })
        };
        match value {
            Some(Expr::Assign(a)) => pieces(&a.right, out),
            Some(e) => pieces(e, out),
            // A variable, named in the template.
            None => out.push(Piece::Other),
        }
    }
    words(&template[end..], out);
}

/// Whether a call gives a message of the catalog: `I18N.text(key)`, or anything given a key by its name.
fn message(m: &syn::ExprMethodCall) -> bool {
    MESSAGE.iter().any(|(name, args)| m.method == name && m.args.len() == *args) || m.args.iter().any(names_message)
}

/// `Key::named(KEYS, "save")`
fn names_message(e: &Expr) -> bool {
    match e {
        Expr::Call(c) => NAMED.iter().any(|n| ends_with(&path(c), n)),
        Expr::Reference(r) => names_message(&r.expr),
        _ => false,
    }
}

// Templates.

/// A `{name:spec}` in the template of `format!`.
#[derive(Debug, PartialEq, Eq)]
struct Placeholder {
    /// The byte of its `{`, and the one after its `}`.
    start: usize,
    end: usize,
    name: String,
    spec: String,
}

impl Placeholder {
    /// Whether it gives a number a form: decimals (`.2`), or zeros in front (`02`). Not hexadecimal and the like.
    fn formats_number(&self) -> bool {
        let spec = self.spec.trim_end();
        let mut chars = spec.chars();
        // `*>8`: a fill and an alignment, or an alignment alone.
        let rest = match (chars.next(), chars.next()) {
            (Some(_), Some('<' | '^' | '>')) => chars.as_str(),
            (Some('<' | '^' | '>'), _) => &spec[1..],
            _ => spec,
        };
        let rest = rest.trim_start_matches(['+', '-']).trim_start_matches('#');
        let zeros = rest.starts_with('0') && !rest.starts_with("0$") && !rest.ends_with(['x', 'X', 'b', 'o', 'p']);
        zeros || rest.contains('.')
    }
}

/// Each placeholder of `template`, in order. `{{` is a brace.
fn placeholders(template: &str) -> Vec<Placeholder> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = template[at..].find('{').map(|n| at + n) {
        if template[start + 1..].starts_with('{') {
            at = start + 2;
            continue;
        }
        let Some(end) = template[start..].find('}').map(|n| start + n) else { break };
        let (name, spec) = template[start + 1..end].split_once(':').unwrap_or((&template[start + 1..end], ""));
        at = end + 1;
        found.push(Placeholder { start, end: at, name: name.trim().to_string(), spec: spec.to_string() });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rule and the source from where each mistake begins, up to 12 characters.
    fn found(source: &str) -> Vec<(&'static str, String)> {
        let e = syn::parse_str(source).expect("it parses");
        of(&e).into_iter().map(|s| (s.rule, source[s.at..].chars().take(12).collect())).collect()
    }

    fn rules(source: &str) -> Vec<&'static str> {
        found(source).into_iter().map(|(rule, _)| rule).collect()
    }

    #[test]
    fn translated_text_joined_with_something_is_glued() {
        for glued in [
            r#"format!("{} {}", I18N.text(SAVE), s.name)"#,
            r#"format!("{}: {n}", I18N.text(SAVE))"#,
            r#"format!("Now {}", t(Key::named(KEYS, "save")))"#,
            r#"format!("{name} {what}", what = I18N.text(SAVE))"#,
            r#"format!("{1} {0}", I18N.text(SAVE), I18N.text(ALL))"#,
            r#"format!(concat!("{}", " of {}"), I18N.plural(ITEMS, n), n)"#,
            r#"I18N.text(SAVE).to_string() + " " + &s.name"#,
            "I18N.text(SAVE).to_uppercase() + s.name",
            r#"format!("{}{}", I18N.text(SAVE), if s.on { " now" } else { "" })"#,
            r#"format!("{} · {} {}", s.n, I18N.text(SAVE), s.name)"#,
            r#"format!("{}{}", I18N.text(SAVE), if s.late { " · 2h" } else { " now" })"#,
            r#"String::from(I18N.text(SAVE)) + match s.k { K::A => I18N.text(A), _ => "" }"#,
        ] {
            assert_eq!(rules(glued), [GLUED_SENTENCE], "{glued}");
        }
    }

    #[test]
    fn a_whole_message_with_signs_or_apart_is_not_glued() {
        for passes in [
            "I18N.text(SAVE)",
            r#"format!("{} →", I18N.text(SAVE))"#,
            r#"format!("{}{}", I18N.text(SAVE), if s.open { "▾" } else { "▸" })"#,
            r#"format!("{} · {}", I18N.text(SAVE), s.name)"#,
            r#"format!("{}\n{}", I18N.text(SAVE), I18N.text(ALL))"#,
            r#"format!("{}{}", I18N.text(SAVE), if s.open { " ▾".to_string() } else { String::new() })"#,
            r#"format!("{}{}", I18N.text(SAVE), if s.late { " · 2h" } else { "" })"#,
            r#"format!("{}{}", match s.k { K::A => "New · ", _ => "" }, I18N.text(SAVE))"#,
            r#"I18N.format(BY, &[("name", &s.name)])"#,
            r#"format!("{} unread", s.n)"#,
            "s.a + s.b",
            r#"tr!("save", format!("{} {}", I18N.text(A), 1))"#,
        ] {
            assert_eq!(rules(passes), Vec::<&str>::new(), "{passes}");
        }
    }

    #[test]
    fn a_glued_sentence_is_found_once_where_it_begins() {
        assert_eq!(
            found(r#"if s.on { format!("{} {}", I18N.text(A), I18N.text(B) + s.c) } else { I18N.text(C) + "x" }"#),
            [(GLUED_SENTENCE, r#"format!("{} "#.into()), (GLUED_SENTENCE, "I18N.text(C)".into())]
        );
    }

    #[test]
    fn text_chosen_by_comparing_with_one_is_a_hand_plural() {
        for plural in [
            r#"if n == 1 { "item" } else { "items" }"#,
            r#"if 1 != s.items.len() { "items" } else { "item" }"#,
            r#"if s.on && (n > 1) { "items" } else { "item" }"#,
            r#"if n < 2usize { "item" } else { "items" }"#,
            r#"if n == 0 { "none" } else if n == 1 { "one" } else if n >= 2 { "many" } else { "" }"#,
            r#"format!("{n} item{}", if n == 1 { "" } else { "s" })"#,
            r#"match n { 0 => "none", 1 => "one", _ => "many" }"#,
            "if n == 1 { I18N.text(ONE) } else { I18N.text(MANY) }",
            r#"I18N.text(if n == 1 { Key::named(KEYS, "one") } else { Key::named(KEYS, "many") })"#,
            r#"if n == 1 { format!("{n} item") } else { s.many }"#,
        ] {
            assert_eq!(rules(plural), [HAND_PLURAL], "{plural}");
        }
    }

    #[test]
    fn another_choice_is_no_plural() {
        for passes in [
            r#"if n == 0 { "None" } else { "Some" }"#,
            r#"if s.on { "On" } else { "Off" }"#,
            r#"match level { 1 => "Low", 2 => "Middle", _ => "High" }"#,
            r#"match level { 1 => "Low", 0 => "Off" }"#,
            r#"format!("{}", if n > 1 { n - 1 } else { 0 })"#,
            r#"if s.get("a") == 1 { s.a } else { s.b }"#,
            "I18N.plural(ITEMS, n)",
        ] {
            assert_eq!(rules(passes), Vec::<&str>::new(), "{passes}");
        }
    }

    #[test]
    fn numbers_dates_and_lists_formatted_by_hand() {
        for by_hand in [
            r#"format!("{:.2}", s.price)"#,
            r#"format!("{price:>8.1}")"#,
            r#"format!("{:.*}", 2, s.price)"#,
            r#"format!("{:02}:{:02}", s.h, s.m)"#,
            r#"I18N.format(COST, &[("price", &format_args!("{:.2}", s.price))])"#,
            r#"s.at.format("%Y-%m-%d").to_string()"#,
            "s.at.format(DAY)",
            r#"s.at.strftime("%H:%M")"#,
            r#"s.names.join(", ")"#,
            r#"s.names.join(" and ")"#,
        ] {
            assert_eq!(rules(by_hand), [HAND_FORMAT], "{by_hand}");
        }
    }

    #[test]
    fn what_rune_i18n_formats_and_what_is_no_number_date_or_list_passes() {
        for passes in [
            "I18N.decimal(s.price, 2)",
            "I18N.list(&s.names)",
            "I18N.date(s.at, DateSkeleton::Long, tz)",
            r#"format!("{:>3} {:?} {:08x} {{:.2}}", s.n, s.k, s.hash)"#,
            r#"s.path.join("a.txt")"#,
            r#"s.parts.join("/")"#,
            r#"s.lines.join(" · ")"#,
            r#"if format!("{:.1}", s.n) == "1.0" { s.a } else { s.b }"#,
        ] {
            assert_eq!(rules(passes), Vec::<&str>::new(), "{passes}");
        }
    }

    #[test]
    fn a_placeholder_has_a_name_and_a_spec() {
        let found: Vec<(String, String)> = placeholders("{{x}} {} {n:>8.2} é{0").into_iter().map(|p| (p.name, p.spec)).collect();
        assert_eq!(found, [(String::new(), String::new()), ("n".into(), ">8.2".into())]);
        for (spec, number) in
            [("", false), (">3", false), ("*^9", false), ("0>2", false), ("é>.1", true), ("+.1", true), ("#010x", false), ("05", true)]
        {
            let p = Placeholder { start: 0, end: 0, name: String::new(), spec: spec.to_string() };
            assert_eq!(p.formats_number(), number, "{spec}");
        }
    }
}
