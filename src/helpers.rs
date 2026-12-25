//! The app's own functions that pass a parameter as it is, or only in another type, to a text builder:
//! `fn t(s: impl Into<String>) -> El { text(s.into()) }`. What a call gives that parameter is text too.

use std::collections::{HashMap, HashSet};

use rune_a11y_lint::{Arg, ArgKind, Chain, Function, Kind, Start, Tree};
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Block, Expr, ItemFn, Pat, Token};

use crate::roles;

/// Which parameters of the tree's functions are text.
#[derive(Debug, Default)]
pub(crate) struct Helpers {
    /// A function's index in [`Tree::functions`] and a parameter's in [`Function::params`].
    text: HashSet<(usize, usize)>,
    /// The functions of which every call is known, with at least one outside tests.
    all_calls_known: HashSet<usize>,
}

impl Helpers {
    /// Those whose parameter is one of `given`, the arguments of text builders with the chain each is in, and those that
    /// pass one to such a helper.
    pub(crate) fn of<'t>(tree: &'t Tree, given: impl Iterator<Item = (&'t Chain, &'t Arg)>) -> Helpers {
        let mut calls: HashMap<usize, Vec<(&Chain, &[Arg])>> = HashMap::new();
        for chain in &tree.chains {
            if let Start::Function { function: Some(f), args, .. } = &chain.start {
                calls.entry(*f).or_default().push((chain, args));
            }
        }
        let mut helpers = Helpers::default();
        let mut seen = HashSet::new();
        let mut todo: Vec<(usize, usize)> = given.filter_map(|(chain, arg)| parameter(tree, chain, arg)).collect();
        while let Some((f, param)) = todo.pop() {
            if !seen.insert((f, param)) || !tree.functions.get(f).is_some_and(|function| keeps(tree, function, param)) {
                continue;
            }
            helpers.text.insert((f, param));
            for (chain, args) in calls.get(&f).into_iter().flatten() {
                todo.extend(args.get(param).and_then(|arg| parameter(tree, chain, arg)));
            }
        }
        if helpers.text.is_empty() {
            return helpers;
        }
        let mut named: HashMap<&str, usize> = HashMap::new();
        for f in tree.functions.iter().filter(|f| f.kind == Kind::Function) {
            *named.entry(&f.name).or_default() += 1;
        }
        let known = |f: &usize| {
            // The reader gives a call of a method on an element (`row().badge("New")`) without the function, and leaves
            // open which of several with one name is called.
            let alone = tree.functions.get(*f).is_some_and(|function| match function.kind {
                Kind::Closure => true,
                Kind::Function => named.get(function.name.as_str()) == Some(&1),
                _ => false,
            });
            alone && calls.get(f).is_some_and(|calls| calls.iter().any(|(chain, _)| !chain.test))
        };
        helpers.all_calls_known = helpers.text.iter().map(|(f, _)| *f).filter(known).collect();
        helpers
    }

    /// The arguments among `args`, of a call to `function`, that are text. None when it is no helper.
    pub(crate) fn text<'t>(&self, function: usize, args: &'t [Arg]) -> Vec<&'t Arg> {
        args.iter().enumerate().filter(|(i, _)| self.text.contains(&(function, *i))).map(|(_, a)| a).collect()
    }

    /// Whether `arg`, in `chain`, is a parameter whose every value is read where the function around it is called.
    pub(crate) fn read_at_calls(&self, tree: &Tree, chain: &Chain, arg: &Arg) -> bool {
        parameter(tree, chain, arg).is_some_and(|p| self.text.contains(&p) && self.all_calls_known.contains(&p.0))
    }
}

/// The parameter whose text `arg` is, of the function around `chain`: the function's index and its own. One written `mut s`
/// has another name than `s`, so it is none: it may be changed.
fn parameter(tree: &Tree, chain: &Chain, arg: &Arg) -> Option<(usize, usize)> {
    let f = chain.function?;
    let params = &tree.functions.get(f)?.params;
    let named = |name: &str| params.iter().position(|p| p.name == name);
    let param = match &arg.kind {
        ArgKind::Name(name) => named(name),
        ArgKind::Other if arg.strings.is_empty() && !params.is_empty() => {
            let e: Expr = syn::parse_str(tree.text(&arg.place)).ok()?;
            named(&roles::variable(&e)?.to_string())
        }
        _ => None,
    };
    Some((f, param?))
}

/// Whether every use of the name of `function`'s parameter in its body is what the caller gave, and every caller calls it.
fn keeps(tree: &Tree, function: &Function, param: usize) -> bool {
    let Some(param) = function.params.get(param) else { return false };
    let changes = param.ty.split(|c: char| !c.is_alphanumeric() && c != '_').any(|word| word == "mut");
    !function.passed && !changes && !binds(tree.text(&function.place), &param.name)
}

/// Whether the body of `source`, a function or a closure, gives `name` to something else: `let s = s.trim()`, `|s| ..`, and
/// not `let s = s.into()`. When it doesn't parse alone, it may.
fn binds(source: &str, name: &str) -> bool {
    let mut binds = Binds { name, found: false };
    if let Ok(f) = syn::parse_str::<ItemFn>(source) {
        binds.visit_block(&f.block);
    } else if let Ok(Expr::Closure(c)) = syn::parse_str(source) {
        binds.visit_expr(&c.body);
    } else {
        return true;
    }
    binds.found
}

struct Binds<'n> {
    name: &'n str,
    found: bool,
}

impl<'ast> Visit<'ast> for Binds<'_> {
    fn visit_local(&mut self, l: &'ast syn::Local) {
        let pat = if let Pat::Type(t) = &l.pat { &*t.pat } else { &l.pat };
        let fixed = matches!(pat, Pat::Ident(p) if p.mutability.is_none() && p.ident == self.name);
        let same = l.init.as_ref().is_some_and(|i| roles::variable(&i.expr).is_some_and(|v| v == self.name));
        if !(fixed && same) {
            visit::visit_local(self, l);
        }
    }

    fn visit_pat_ident(&mut self, p: &'ast syn::PatIdent) {
        self.found |= p.ident == self.name;
        visit::visit_pat_ident(self, p);
    }

    // A function inside this one doesn't see its parameters.
    fn visit_item(&mut self, _: &'ast syn::Item) {}

    // As the reader reads it: expressions, or statements. It finds no chain in any other.
    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        if let Ok(args) = m.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated) {
            args.iter().for_each(|a| self.visit_expr(a));
        } else if let Ok(statements) = m.parse_body_with(Block::parse_within) {
            for s in &statements {
                self.visit_stmt(s);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_bound_by_a_let_a_closure_a_pattern_and_in_a_macro() {
        for body in [
            "let s = s.trim(); text(s)",
            "let mut s = s.to_string(); s.push('x'); text(s)",
            "let s = other.into(); text(s)",
            "list(|s| text(s))",
            "match k { Some(s) => text(s), None => row() }",
            "if let Some(s) = k { text(s) } else { row() }",
            "for s in all { row(); }",
            "col().children(vec![k.map(|s| text(s))])",
            "col().children(all![let s = 1; text(s)])",
        ] {
            assert!(binds(&format!("fn t(s: &str) -> El {{ {body} }}"), "s"), "{body}");
        }
        assert!(binds("not a function", "s"));
    }

    #[test]
    fn a_name_that_is_only_used_is_not_bound() {
        for source in [
            "fn t(s: &str) -> El { let n = s.len(); text(s).key(format!(\"{s}\")) }",
            "fn t(self, s: &str) -> El { text(s) }",
            "fn t(s: &str) -> El { fn other(s: &str) {} text(s) }",
            "fn t(s: impl Into<String>) -> El { let s = s.into(); let s: Cow<str> = Cow::from(s); text(s) }",
            "|s| text(s)",
            "move |s: &str| { row().child(text(s)) }",
        ] {
            assert!(!binds(source, "s"), "{source}");
        }
    }
}
