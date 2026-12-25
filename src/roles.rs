//! What each string literal in an argument of a text builder is: the text, a catalog key, something that decides, or
//! something given to code that isn't followed. The reader gives an argument's place; this parses its source again.

use proc_macro2::{TokenStream, TokenTree};
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Block, Expr, Lit, Stmt, Token};

use crate::lookups::{self, Lookup};
use crate::macros::Macros;

/// What a string literal is to the text it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// The text a person reads, or a part of it. `template` when it is the first argument of `format!`, whose `{name}`
    /// isn't text.
    Text { template: bool },
    /// A message's name in the catalog: `Key::named(KEYS, "save")`, or `t!("save")` when the app's `t!` does that, or
    /// `c.text("save")` when the `--config` file names that lookup.
    Key,
    /// It decides which text: a pattern, a condition.
    Decides,
    /// Given to code that isn't followed, so what it becomes isn't known: `tr!("save")`, `names.get("save")`.
    NotFollowed(String),
}

impl Role {
    pub(crate) fn not_followed(why: impl Into<String>) -> Role {
        Role::NotFollowed(why.into())
    }
}

/// Calls that give back what they are called on.
pub(crate) const KEEP_RECEIVER: &[&str] = &["clone", "into", "into_owned", "to_owned", "to_string"];
/// Calls whose result may be their argument: `name.unwrap_or("stage")`. What they are called on is read too.
const KEEP_ARGUMENT: &[&str] = &["unwrap_or"];
/// Functions that give back their only argument.
pub(crate) const KEEP: &[&[&str]] = &[&["String", "from"], &["Cow", "from"], &["Cow", "Borrowed"]];
/// Rune-i18n's way to name a message: its second argument is the key (`Key::named(KEYS, "save")`).
pub(crate) const NAMED: &[&[&str]] = &[&["Key", "named"], &["PluralKey", "named"]];
/// Macros whose first argument is a template and whose others are put into it.
pub(crate) const FORMAT: &[&str] = &["format", "format_args"];
/// Macros that join their arguments.
pub(crate) const CONCAT: &[&str] = &["concat"];

/// The role of every string literal in `argument`, by its first byte in the source it was parsed from. `macros` are the
/// app's, `lookups` those of its own catalog.
pub(crate) fn of(argument: &Expr, macros: &Macros, lookups: &[Lookup]) -> Vec<(usize, Role)> {
    let mut roles = Roles(Vec::new(), macros, lookups);
    roles.value(argument);
    roles.0
}

/// The variable whose text `e` is, as it is or in another type: `s`, `&s`, `s.into()`, `String::from(s)`.
pub(crate) fn variable(e: &Expr) -> Option<&syn::Ident> {
    match e {
        Expr::Path(p) => p.path.get_ident(),
        Expr::Paren(p) => variable(&p.expr),
        Expr::Group(g) => variable(&g.expr),
        Expr::Reference(r) if r.mutability.is_none() => variable(&r.expr),
        Expr::MethodCall(m) if m.args.is_empty() && KEEP_RECEIVER.iter().any(|k| m.method == k) => variable(&m.receiver),
        Expr::Call(c) if c.args.len() == 1 && KEEP.iter().any(|k| ends_with(&path(c), k)) => variable(c.args.first()?),
        _ => None,
    }
}

struct Roles<'m>(Vec<(usize, Role)>, &'m Macros, &'m [Lookup]);

impl Roles<'_> {
    /// `e` is the text, or a part of it.
    fn value(&mut self, e: &Expr) {
        match e {
            Expr::Lit(l) => {
                if let Lit::Str(s) = &l.lit {
                    self.0.push((s.span().byte_range().start, Role::Text { template: false }));
                }
            }
            Expr::Paren(p) => self.value(&p.expr),
            Expr::Group(g) => self.value(&g.expr),
            Expr::Reference(r) => self.value(&r.expr),
            Expr::Block(b) => self.block(&b.block),
            Expr::Unsafe(u) => self.block(&u.block),
            Expr::If(i) => {
                self.all(&i.cond, &Role::Decides);
                self.block(&i.then_branch);
                if let Some((_, e)) = &i.else_branch {
                    self.value(e);
                }
            }
            Expr::Match(m) => {
                self.all(&m.expr, &Role::Decides);
                for arm in &m.arms {
                    All { roles: self, role: &Role::Decides }.visit_pat(&arm.pat);
                    self.value(&arm.body);
                }
            }
            Expr::Binary(b) if matches!(b.op, syn::BinOp::Add(_)) => {
                self.value(&b.left);
                self.value(&b.right);
            }
            Expr::Binary(_) => self.all(e, &Role::Decides),
            Expr::MethodCall(m) => {
                let name = m.method.to_string();
                if KEEP_RECEIVER.contains(&name.as_str()) && m.args.is_empty() {
                    self.value(&m.receiver);
                } else if KEEP_ARGUMENT.contains(&name.as_str()) {
                    self.value(&m.receiver);
                    m.args.iter().for_each(|a| self.value(a));
                } else {
                    let role = Role::not_followed(format!("given to `.{name}()`"));
                    self.all(&m.receiver, &role);
                    m.args.iter().for_each(|a| self.all(a, &role));
                    self.lookup(e);
                }
            }
            Expr::Call(c) => {
                self.call(c);
                self.lookup(e);
            }
            Expr::Macro(m) => self.mac(&m.mac),
            _ => self.all(e, &Role::not_followed("in code that isn't followed")),
        }
    }

    fn call(&mut self, c: &syn::ExprCall) {
        let path = path(c);
        let ends = |with: &[&str]| ends_with(&path, with);
        if NAMED.iter().any(|n| ends(n)) {
            self.named(c, &Role::not_followed(format!("given to `{}`", path.join("::"))));
        } else if KEEP.iter().any(|k| ends(k)) && c.args.len() == 1 {
            c.args.iter().for_each(|a| self.value(a));
        } else {
            let name = if path.is_empty() { "a call".to_string() } else { format!("`{}()`", path.join("::")) };
            let role = Role::not_followed(format!("given to {name}"));
            self.all(&c.func, &role);
            c.args.iter().for_each(|a| self.all(a, &role));
        }
    }

    fn mac(&mut self, m: &syn::Macro) {
        let name = m.path.segments.last().map_or_default(|s| s.ident.to_string());
        let format = FORMAT.contains(&name.as_str());
        let args = if format || CONCAT.contains(&name.as_str()) {
            m.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated).ok()
        } else {
            None
        };
        let Some(args) = args else {
            self.other_macro(m, &Role::not_followed(format!("given to `{name}!`")));
            return;
        };
        for (i, a) in args.iter().enumerate() {
            match a {
                // `"{n} items"`, or `concat!("{n}", " items")`: each part is a template.
                _ if format && i == 0 => {
                    let before = self.0.len();
                    self.value(a);
                    for (_, role) in self.0.iter_mut().skip(before) {
                        if let Role::Text { template } = role {
                            *template = true;
                        }
                    }
                }
                // `format!("{n} items", n = count)`
                Expr::Assign(a) if format => self.value(&a.right),
                _ => self.value(a),
            }
        }
    }

    /// Every literal given to `m` has `role`, but the keys: `t!("save")`.
    fn other_macro(&mut self, m: &syn::Macro, role: &Role) {
        let before = self.0.len();
        self.tokens(m.tokens.clone(), role);
        let keys = self.1.keys(m);
        for (_, role) in self.0.iter_mut().skip(before).filter(|(at, _)| keys.contains(at)) {
            *role = Role::Key;
        }
    }

    /// The literal that `e`, whose literals have their roles, looks up in the app's own catalog is a key.
    fn lookup(&mut self, e: &Expr) {
        if let Some(key) = lookups::literal_key(e, self.2) {
            self.0.iter_mut().filter(|(at, _)| *at == key).for_each(|(_, role)| *role = Role::Key);
        }
    }

    /// `Key::named(KEYS, "save")`: the second argument is a key, the others have `role`.
    fn named(&mut self, c: &syn::ExprCall, role: &Role) {
        for (i, a) in c.args.iter().enumerate() {
            self.all(a, if i == 1 { &Role::Key } else { role });
        }
    }

    /// The value of a block is its last expression; a literal in a statement before it isn't followed.
    fn block(&mut self, b: &Block) {
        let Some((last, before)) = b.stmts.split_last() else { return };
        let role = Role::not_followed("in a statement of a block");
        for s in before {
            All { roles: self, role: &role }.visit_stmt(s);
        }
        match last {
            Stmt::Expr(e, None) => self.value(e),
            Stmt::Macro(m) if m.semi_token.is_none() => self.mac(&m.mac),
            s => All { roles: self, role: &role }.visit_stmt(s),
        }
    }

    /// Every literal in `e` has `role`.
    fn all(&mut self, e: &Expr, role: &Role) {
        All { roles: self, role }.visit_expr(e);
    }

    /// Every string literal among `tokens` has `role`.
    fn tokens(&mut self, tokens: TokenStream, role: &Role) {
        for t in tokens {
            match t {
                TokenTree::Group(g) => self.tokens(g.stream(), role),
                TokenTree::Literal(l) if syn::parse_str::<syn::LitStr>(&l.to_string()).is_ok() => {
                    self.0.push((l.span().byte_range().start, role.clone()));
                }
                _ => {}
            }
        }
    }
}

/// The names of the path a call calls: `["Key", "named"]`, or none when it calls something else.
pub(crate) fn path(c: &syn::ExprCall) -> Vec<String> {
    match &*c.func {
        Expr::Path(p) => p.path.segments.iter().map(|s| s.ident.to_string()).collect(),
        _ => Vec::new(),
    }
}

pub(crate) fn ends_with(path: &[String], with: &[&str]) -> bool {
    path.len() >= with.len() && path[path.len() - with.len()..].iter().zip(with).all(|(a, b)| a == b)
}

/// Gives every literal it visits one role. A key stays a key: `i18n.text(Key::named(KEYS, "save"))`.
struct All<'r, 'm> {
    roles: &'r mut Roles<'m>,
    role: &'r Role,
}

impl<'ast> Visit<'ast> for All<'_, '_> {
    fn visit_lit_str(&mut self, s: &'ast syn::LitStr) {
        self.roles.0.push((s.span().byte_range().start, self.role.clone()));
    }

    fn visit_expr(&mut self, e: &'ast Expr) {
        visit::visit_expr(self, e);
        self.roles.lookup(e);
    }

    fn visit_expr_call(&mut self, c: &'ast syn::ExprCall) {
        let path = path(c);
        if NAMED.iter().any(|n| ends_with(&path, n)) {
            self.roles.named(c, self.role);
        } else {
            visit::visit_expr_call(self, c);
        }
    }

    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        self.roles.other_macro(m, self.role);
        visit::visit_macro(self, m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each literal of `source`, which has no `\"` in one, with its role.
    fn roles(source: &str) -> Vec<(String, Role)> {
        roles_with(source, &[])
    }

    fn roles_with(source: &str, lookups: &[Lookup]) -> Vec<(String, Role)> {
        let found = of(&syn::parse_str(source).expect("it parses"), &Macros::default(), lookups);
        found.into_iter().map(|(at, role)| (source[at + 1..].split('"').next().unwrap_or_default().to_string(), role)).collect()
    }

    const TEXT: Role = Role::Text { template: false };

    #[test]
    fn the_value_and_its_branches_are_text() {
        assert_eq!(roles(r#""Save""#), [("Save".into(), TEXT)]);
        assert_eq!(roles(r#"if s.on { "On" } else { "Off" }"#), [("On".into(), TEXT), ("Off".into(), TEXT)]);
        assert_eq!(roles(r#"&("Save".to_string())"#), [("Save".into(), TEXT)]);
        assert_eq!(
            roles(r#"{ let x = "Held"; "Shown" }"#),
            [("Held".into(), Role::not_followed("in a statement of a block")), ("Shown".into(), TEXT)]
        );
    }

    #[test]
    fn a_variable_in_another_type_is_the_same_text() {
        let named = |source: &str| variable(&syn::parse_str(source).expect("it parses")).map(ToString::to_string);
        for source in ["s", "&s", "(s)", "s.into()", "s.clone().to_string()", "String::from(s)", "std::borrow::Cow::Borrowed(&s)"] {
            assert_eq!(named(source).as_deref(), Some("s"), "{source}");
        }
        for source in ["s.trim()", "&mut s", "a.s", "a::s", "t(s)", "s.into().trim()", "s + x", "\"s\"", "s.unwrap_or(x)"] {
            assert_eq!(named(source), None, "{source}");
        }
    }

    #[test]
    fn a_pattern_and_a_condition_decide() {
        assert_eq!(
            roles(r#"match s.k { "a" => "Alpha", _ if s.m == "b" => "Beta", _ => "Other" }"#),
            [
                ("a".into(), Role::Decides),
                ("Alpha".into(), TEXT),
                ("b".into(), Role::Decides),
                ("Beta".into(), TEXT),
                ("Other".into(), TEXT)
            ]
        );
    }

    #[test]
    fn a_format_template_and_what_it_is_given_are_text() {
        assert_eq!(
            roles(r#"format!("{} of {n}", if a { "All" } else { "Some" }, n = "many")"#),
            [("{} of {n}".into(), Role::Text { template: true }), ("All".into(), TEXT), ("Some".into(), TEXT), ("many".into(), TEXT)]
        );
        assert_eq!(
            roles(r#"format!(concat!("{n}", " new"), n = "two")"#),
            [("{n}".into(), Role::Text { template: true }), (" new".into(), Role::Text { template: true }), ("two".into(), TEXT)]
        );
        assert_eq!(roles(r#"concat!("Sa", "ve")"#), [("Sa".into(), TEXT), ("ve".into(), TEXT)]);
        assert_eq!(roles(r#"String::from("Save") + "d""#), [("Save".into(), TEXT), ("d".into(), TEXT)]);
        assert_eq!(roles(r#"STAGES.get(i).copied().unwrap_or("stage")"#), [("stage".into(), TEXT)]);
    }

    #[test]
    fn a_key_is_what_rune_i18n_names_a_message_with() {
        assert_eq!(roles(r#"i18n.text(Key::named(KEYS, "inbox.title"))"#), [("inbox.title".into(), Role::Key)]);
        assert_eq!(roles(r#"i.plural(rune_i18n::PluralKey::named(PLURALS, "items"), n)"#), [("items".into(), Role::Key)]);
    }

    #[test]
    fn a_literal_given_to_a_lookup_is_a_key_wherever_the_call_stands() {
        let lookups = [Lookup { call: lookups::Call::Method("msg".into()), key: 0, from: None }];
        let given = || Role::not_followed("given to `.msg()`");
        assert_eq!(roles_with(r#"c.msg("a.b", "Bob")"#, &lookups), [("a.b".into(), Role::Key), ("Bob".into(), given())]);
        assert_eq!(
            roles_with(r#"format!("{} {}", c.msg("a.b"), c.msg("c.d").unwrap_or("Else"))"#, &lookups),
            [("{} {}".into(), Role::Text { template: true }), ("a.b".into(), Role::Key), ("c.d".into(), Role::Key), ("Else".into(), TEXT)]
        );
        assert_eq!(roles_with(r#"t(&c.msg("a.b".into()))"#, &lookups), [("a.b".into(), Role::Key)]);
        assert_eq!(roles(r#"c.msg("a.b")"#), [("a.b".into(), given())]);
    }

    #[test]
    fn what_is_given_to_other_code_is_not_followed() {
        assert_eq!(roles(r#"names.get("save")"#), [("save".into(), Role::not_followed("given to `.get()`"))]);
        assert_eq!(roles(r#"t("Save")"#), [("Save".into(), Role::not_followed("given to `t()`"))]);
        assert_eq!(
            roles(r#"tr!("save", n = "x")"#),
            [("save".into(), Role::not_followed("given to `tr!`")), ("x".into(), Role::not_followed("given to `tr!`"))]
        );
        assert_eq!(roles(r#"|| "Late""#), [("Late".into(), Role::not_followed("in code that isn't followed"))]);
        assert_eq!(
            roles(r#"t(&format!("{}", "x"))"#),
            [("{}".into(), Role::not_followed("given to `t()`")), ("x".into(), Role::not_followed("given to `t()`"))]
        );
    }
}
