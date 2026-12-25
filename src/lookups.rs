//! The lookups of an app's own catalog, which a `--config` file names: `c.text(k::ADD_TODO)`. Of a key only its form is
//! known: a path that isn't a variable, or a string literal.

use syn::punctuated::Punctuated;
use syn::{Block, Expr, Lit, Stmt, Token};

use crate::roles::{KEEP, KEEP_RECEIVER, ends_with, path};

/// A method or function that gives a message by its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Lookup {
    pub(crate) call: Call,
    /// Which argument is the key, from 0. What a method is called on is none.
    pub(crate) key: usize,
    /// The path that is before the name of every key, `["k"]` for `k::*`. Without one, any path or literal is a key.
    pub(crate) from: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    Method(String),
    /// What the path of the function ends with: `["Catalog", "text"]`.
    Function(Vec<String>),
}

/// The key of a lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Path,
    /// A string literal, by its first byte.
    Literal(usize),
}

/// The first byte of the string literal that is the key, when `e` is one of `lookups` with such a key.
pub(crate) fn literal_key(e: &Expr, lookups: &[Lookup]) -> Option<usize> {
    match key(e, lookups)? {
        Key::Literal(at) => Some(at),
        Key::Path => None,
    }
}

/// Whether all that `e` can be is what one of `lookups` gives for a key in sight: the call, or one in each branch.
pub(crate) fn gives(e: &Expr, lookups: &[Lookup]) -> bool {
    let block = |b: &Block| matches!(b.stmts.as_slice(), [Stmt::Expr(e, None)] if gives(e, lookups));
    match e {
        Expr::Block(b) => block(&b.block),
        Expr::If(i) => block(&i.then_branch) && i.else_branch.as_ref().is_some_and(|(_, e)| gives(e, lookups)),
        Expr::Match(m) => !m.arms.is_empty() && m.arms.iter().all(|a| gives(&a.body, lookups)),
        _ => key(e, lookups).is_some() || same(e).is_some_and(|e| gives(e, lookups)),
    }
}

/// The key in sight that `e` gives to one of `lookups`.
fn key(e: &Expr, lookups: &[Lookup]) -> Option<Key> {
    let given = |is: &dyn Fn(&Call) -> bool, args: &Punctuated<Expr, Token![,]>| {
        lookups.iter().filter(|l| is(&l.call)).find_map(|l| in_sight(args.get(l.key)?, l.from.as_deref()))
    };
    match e {
        Expr::MethodCall(m) => given(&|call| matches!(call, Call::Method(name) if m.method == name), &m.args),
        Expr::Call(c) => {
            let path = path(c);
            given(&|call| matches!(call, Call::Function(name) if path.ends_with(name)), &c.args)
        }
        _ => None,
    }
}

fn in_sight(e: &Expr, from: Option<&[String]>) -> Option<Key> {
    match e {
        Expr::Path(p) if p.qself.is_none() => {
            let names: Vec<String> = p.path.segments.iter().map(|s| s.ident.to_string()).collect();
            let (name, before) = names.split_last()?;
            let is_key = match from {
                Some(from) => before.ends_with(from),
                // `key` alone is a variable: which message it names isn't in sight.
                None => !before.is_empty() || name.starts_with(char::is_uppercase),
            };
            is_key.then_some(Key::Path)
        }
        Expr::Lit(l) => match &l.lit {
            Lit::Str(s) if from.is_none() => Some(Key::Literal(s.span().byte_range().start)),
            _ => None,
        },
        _ => in_sight(same(e)?, from),
    }
}

/// What `e` is, in another type or in parentheses: `x` for `(x)`, `&x`, `x.into()` and `String::from(x)`.
fn same(e: &Expr) -> Option<&Expr> {
    match e {
        Expr::Paren(p) => Some(&p.expr),
        Expr::Group(g) => Some(&g.expr),
        Expr::Reference(r) => Some(&r.expr),
        Expr::MethodCall(m) if m.args.is_empty() && KEEP_RECEIVER.iter().any(|k| m.method == k) => Some(&m.receiver),
        Expr::Call(c) if c.args.len() == 1 && KEEP.iter().any(|k| ends_with(&path(c), k)) => c.args.first(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn method(name: &str, key: usize, from: Option<&str>) -> Lookup {
        Lookup { call: Call::Method(name.into()), key, from: from.map(|f| vec![f.to_string()]) }
    }

    fn given(source: &str, lookups: &[Lookup]) -> bool {
        gives(&syn::parse_str(source).expect("it parses"), lookups)
    }

    #[test]
    fn a_call_with_a_key_in_sight_is_a_lookup() {
        let lookups = [method("text", 0, None), method("text_in", 1, None)];
        for source in [
            "c.text(k::ADD)",
            "s.catalog().text(&k::ADD.clone())",
            "c.text(ADD)",
            "c.text(k::add)",
            "c.text(\"todo.add\")",
            "c.text(\"todo.add\".into())",
            "&(c.text(k::ADD)).to_string()",
            "String::from(c.text(k::ADD))",
            "c.text_in(lang, k::ADD)",
            "if s.on { c.text(k::ON) } else if s.off { c.text(k::OFF) } else { c.text(\"other\") }",
            "match s.k { K::A => c.text(k::A), _ => { c.text(k::B) } }",
        ] {
            assert!(given(source, &lookups), "{source}");
        }
        for source in [
            "c.text(key)",
            "c.text(s.key)",
            "c.text(key())",
            "c.text(&format!(\"todo.{s}\"))",
            "c.text(1)",
            "c.text()",
            "c.text",
            "text(k::ADD)",
            "c.other(k::ADD)",
            "c.text_in(k::ADD, key)",
            "c.text(k::ADD).trim()",
            "c.text(k::ADD) + s.name",
            "if s.on { c.text(k::ON) } else { s.name }",
            "match s.k { K::A => c.text(k::A), _ => s.name }",
            "{ log(); c.text(k::ADD) }",
        ] {
            assert!(!given(source, &lookups), "{source}");
        }
        assert!(!given("c.text(k::ADD)", &[]));
    }

    #[test]
    fn a_function_is_known_by_the_end_of_its_path() {
        let lookups = [Lookup { call: Call::Function(vec!["Catalog".into(), "text".into()]), key: 1, from: None }];
        assert!(given("Catalog::text(c, k::ADD)", &lookups) && given("crate::i18n::Catalog::text(&c, k::ADD)", &lookups));
        assert!(!given("text(c, k::ADD)", &lookups) && !given("Other::text(c, k::ADD)", &lookups) && !given("c.text(c, k::ADD)", &lookups));
    }

    #[test]
    fn a_key_must_come_from_the_path_that_is_named() {
        let lookups = [method("text", 0, Some("k"))];
        assert!(given("c.text(k::ADD)", &lookups) && given("c.text(crate::k::ADD)", &lookups));
        for source in ["c.text(ADD)", "c.text(other::ADD)", "c.text(k::todo::ADD)", "c.text(\"k::ADD\")", "c.text(k)"] {
            assert!(!given(source, &lookups), "{source}");
        }
        // Another lookup of the same name may take it.
        assert!(given("c.text(m::ADD)", &[method("text", 0, Some("k")), method("text", 0, Some("m"))]));
    }
}
