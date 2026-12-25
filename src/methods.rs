//! The app's own methods that share a name with one of Rune's text builders and take more: `form.label("dark-mode", TITLE)`,
//! where Rune's `.label()` takes one argument. Which of their parameters are text is what the method does with them.

use std::collections::{BTreeSet, HashMap};

use rune_a11y_lint::{Arg, ArgKind, Function, Kind, Tree};
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Block, Expr, ItemFn, Pat, Token};

use crate::config::Words;
use crate::roles;
use crate::strings::{text_args, text_calls};

/// How many arguments Rune's method `name` takes. `None` for a name that isn't Rune's: a `--config` file doesn't say.
fn takes(name: &str) -> Option<usize> {
    match name {
        "label" | "help" | "description" => Some(1),
        // The text and its color.
        "placeholder" => Some(2),
        _ => None,
    }
}

/// The app's own methods, by name and number of parameters, each with the parameters that reach a text builder.
#[derive(Debug, Default)]
pub(crate) struct OwnMethods<'t>(HashMap<&'t str, HashMap<usize, BTreeSet<usize>>>);

impl<'t> OwnMethods<'t> {
    /// Those in `tree`. Methods with one name and as many parameters are told apart by nothing at a call: a parameter is text
    /// when it is in any of them. One given to another of these methods isn't followed there.
    pub(crate) fn of(tree: &'t Tree, words: &Words) -> OwnMethods<'t> {
        let own = |f: &Function| {
            let more = takes(&f.name).is_some_and(|n| f.params.len() > n);
            more && f.kind == Kind::Method && !f.test && words.is_method(&f.name)
        };
        let mut methods = OwnMethods::default();
        for f in tree.functions.iter().filter(|f| own(f)) {
            methods.0.entry(&f.name).or_default().entry(f.params.len()).or_default();
        }
        if methods.0.is_empty() {
            return methods;
        }
        for chain in &tree.chains {
            let Some(f) = chain.function.and_then(|f| tree.functions.get(f)).filter(|f| own(f)) else { continue };
            let runes = text_calls(tree, words, chain).filter(|(name, method, args)| !method || methods.text(name, args.len()).is_none());
            let params: Vec<usize> =
                runes.flat_map(|(name, _, args)| text_args(name, args)).filter_map(|arg| parameter(tree, f, arg)).collect();
            for param in params {
                methods.0.entry(&f.name).or_default().entry(f.params.len()).or_default().insert(param);
            }
        }
        methods
    }

    /// The parameters that are text of the app's method that a call of `.name()` with `args` arguments is to. `None` when it is
    /// Rune's, or may be.
    pub(crate) fn text(&self, name: &str, args: usize) -> Option<&BTreeSet<usize>> {
        self.0.get(name)?.get(&args)
    }
}

/// The index of the parameter of `f` whose text `arg`, written in its body, is.
fn parameter(tree: &Tree, f: &Function, arg: &Arg) -> Option<usize> {
    let name = match &arg.kind {
        ArgKind::Name(name) => name.clone(),
        ArgKind::Other if arg.strings.is_empty() => {
            let e: Expr = syn::parse_str(tree.text(&arg.place)).ok()?;
            roles::variable(&e)?.to_string()
        }
        _ => return None,
    };
    // One written `mut s` has another name than `s`: it may be changed.
    let at = f.params.iter().position(|p| p.name == name)?;
    (!rebinds(tree.text(&f.place), &name)).then_some(at)
}

/// Whether the body of the method `source` gives `name` to something else: `let s = s.trim()`, `|s| ..`, and not
/// `let s = s.into()`. When it doesn't parse alone, it may.
fn rebinds(source: &str, name: &str) -> bool {
    let Ok(f) = syn::parse_str::<ItemFn>(source) else { return true };
    let mut names = Rebinds { name, found: false };
    names.visit_block(&f.block);
    names.found
}

struct Rebinds<'n> {
    name: &'n str,
    found: bool,
}

impl<'ast> Visit<'ast> for Rebinds<'_> {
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
    fn a_name_given_to_something_else_is_seen() {
        for body in [
            "let s = s.trim(); text(s)",
            "let mut s = s.to_string(); text(s)",
            "list(|s| text(s))",
            "match k { Some(s) => text(s), None => row() }",
            "col().children(vec![k.map(|s| text(s))])",
        ] {
            assert!(rebinds(&format!("fn label(&mut self, id: &str, s: &str) {{ {body} }}"), "s"), "{body}");
        }
        assert!(rebinds("not a function", "s"));
        for body in ["text(s).key(id)", "let s = s.into(); text(s)", "fn other(s: &str) {} text(s)"] {
            assert!(!rebinds(&format!("fn label(&mut self, id: &str, s: &str) {{ {body} }}"), "s"), "{body}");
        }
    }
}
