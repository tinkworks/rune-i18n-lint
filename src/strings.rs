//! The string literals given to text builders, from the chains the reader found.

use std::collections::{BTreeMap, BTreeSet};

use rune_a11y_lint::{Arg, ArgKind, Chain, Kind, Place, Returns, Start, Tree};
use syn::Expr;

use crate::config::Words;
use crate::helpers::Helpers;
use crate::lookups;
use crate::macros::Macros;
use crate::roles::{self, Role};
use crate::shapes::{self, Shape};

/// Rune's text builders that take nothing but text. Of any other, only the first argument is: `.placeholder("Find", color)`.
const ONLY_TEXT: &[&str] = &["text", "label", "help", "description"];

/// A string literal given to a text builder.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Literal {
    pub(crate) place: Place,
    /// `text`, the method (`label`), or the app's function that passes it to one (`t`).
    pub(crate) builder: String,
    /// Whether the builder is a method.
    pub(crate) method: bool,
    pub(crate) value: String,
    /// The macro it is an argument of: `format`.
    pub(crate) in_macro: Option<String>,
    pub(crate) role: Role,
}

/// An argument of a text builder that isn't only string literals.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NotRead {
    pub(crate) place: Place,
    pub(crate) builder: String,
    pub(crate) why: Why,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    /// A variable or a constant: its value isn't followed.
    Name,
    /// Something else with no string literal in it: a call, a field.
    NoLiteral,
    /// String literals and other code: an `if`, a `match`, `format!`. Its literals are listed.
    Partly,
}

impl Why {
    pub(crate) fn says(self) -> &'static str {
        match self {
            Why::Name => "a variable or constant, whose value isn't followed",
            Why::NoLiteral => "no string literal in it",
            Why::Partly => "its literals are listed, the rest of it isn't followed",
        }
    }
}

/// Text put together or formatted by hand in an argument of a text builder.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ByHand {
    pub(crate) file: usize,
    pub(crate) line: usize,
    /// In characters, from 1.
    pub(crate) column: usize,
    pub(crate) builder: String,
    /// Whether the builder is a method.
    pub(crate) method: bool,
    /// Its source on one line, cut short. `--base` tells one finding from another by what it says.
    pub(crate) written: String,
    pub(crate) shape: Shape,
}

/// What [`list`] found.
#[derive(Debug, Default)]
pub(crate) struct Listing {
    /// Each once, by file and then as they are written.
    pub(crate) literals: Vec<Literal>,
    /// By file and then as they are written.
    pub(crate) not_read: Vec<NotRead>,
    /// By file and then as they are written.
    pub(crate) by_hand: Vec<ByHand>,
    /// Calls of a text builder outside test code, and of a function of the app that passes a parameter to one.
    pub(crate) calls: usize,
    /// String literals given to a text builder in code only compiled for tests, which aren't listed.
    pub(crate) in_tests: usize,
    /// String literals in an argument that decide which text it is. The reader leaves them out, so `literals` has none.
    pub(crate) deciding: usize,
    /// Arguments that are nothing but lookups in the app's own catalog, each with its key in sight. `not_read` has none.
    pub(crate) from_catalog: usize,
}

/// Every string literal given to one of the text builders `words` in `tree`, there or through a function's parameter, and
/// every argument of one that isn't a literal. `whole` is false when `tree` is only the files a change touches: others may
/// call its functions.
pub(crate) fn list(tree: &Tree, words: &Words, whole: bool) -> Listing {
    let mut literals = BTreeMap::new();
    let mut not_read = BTreeMap::new();
    let mut by_hand = BTreeMap::new();
    let mut deciding = BTreeSet::new();
    let mut from_catalog = BTreeSet::new();
    let mut listing = Listing::default();
    let given = tree.chains.iter().flat_map(|c| text_calls(tree, words, c).flat_map(move |(_, _, args)| args.iter().map(move |a| (c, a))));
    let helpers = Helpers::of(tree, whole, given);
    let macros = Macros::of(tree);
    for chain in &tree.chains {
        let direct = text_calls(tree, words, chain).map(|(builder, method, args)| (builder, method, args.iter().collect()));
        for (builder, method, args) in helper_call(tree, words, &helpers, chain).into_iter().chain(direct) {
            if chain.test {
                listing.in_tests += args.iter().map(|a| a.strings.len()).sum::<usize>();
                continue;
            }
            listing.calls += 1;
            for arg in args {
                let source = tree.text(&arg.place);
                let parsed: Option<Expr> = if let ArgKind::Text(_) = arg.kind { None } else { syn::parse_str(source).ok() };
                let found = parsed.as_ref().map(|e| roles::of(e, &macros, &words.lookups));
                for shape in parsed.iter().flat_map(shapes::of) {
                    let (line, column) = position(&arg.place, source, shape.at);
                    let written = on_one_line(source.get(shape.source.clone()).unwrap_or_default());
                    let found = ByHand { file: arg.place.file, line, column, builder: builder.to_string(), method, written, shape };
                    by_hand.entry((arg.place.file, arg.place.bytes.start + found.shape.at, found.shape.rule)).or_insert(found);
                }
                for (at, _) in found.iter().flatten().filter(|(_, r)| *r == Role::Decides) {
                    deciding.insert((arg.place.file, arg.place.bytes.start + at));
                }
                for s in &arg.strings {
                    let role = match (&arg.kind, &found) {
                        (ArgKind::Text(_), _) => Role::Text { template: false },
                        (_, None) => Role::not_followed("in an argument that doesn't parse alone"),
                        (_, Some(found)) => {
                            let at = s.place.bytes.start.checked_sub(arg.place.bytes.start);
                            let role = found.iter().find(|(start, _)| Some(*start) == at).map(|(_, r)| r.clone());
                            role.unwrap_or_else(|| Role::not_followed("not found when its argument was read again"))
                        }
                    };
                    let literal = Literal {
                        place: s.place.clone(),
                        builder: builder.to_string(),
                        method,
                        value: s.value.clone(),
                        in_macro: s.in_macro.clone(),
                        role,
                    };
                    literals.entry(key(&s.place)).or_insert(literal);
                }
                if parsed.as_ref().is_some_and(|e| lookups::gives(e, &words.lookups)) {
                    from_catalog.insert(key(&arg.place));
                    continue;
                }
                let why = match (&arg.kind, arg.strings.is_empty()) {
                    (ArgKind::Text(_), _) => continue,
                    (_, true) if helpers.read_at_calls(tree, chain, arg) => continue,
                    (ArgKind::Name(_), true) => Why::Name,
                    (_, true) => Why::NoLiteral,
                    (_, false) => Why::Partly,
                };
                not_read.entry(key(&arg.place)).or_insert(NotRead { place: arg.place.clone(), builder: builder.to_string(), why });
            }
        }
    }
    listing.literals = literals.into_values().collect();
    listing.by_hand = by_hand.into_values().collect();
    listing.deciding = deciding.len();
    listing.from_catalog = from_catalog.len();
    listing.not_read = not_read.into_values().collect();
    listing
}

/// `source` with each run of white space as one space, and at most 60 characters of it.
pub(crate) fn on_one_line(source: &str) -> String {
    let line = source.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(60) {
        Some((at, _)) => format!("{}...", &line[..at]),
        None => line,
    }
}

/// The line and column of the byte `at` of `source`, which begins at `place`.
fn position(place: &Place, source: &str, at: usize) -> (usize, usize) {
    let before = source.get(..at).unwrap_or(source);
    match before.rsplit_once('\n') {
        Some((lines, last)) => (place.line + lines.matches('\n').count() + 1, last.chars().count() + 1),
        None => (place.line, place.column + before.chars().count()),
    }
}

/// The calls of `chain` that are text builders, each with whether it is a method and the arguments that may be text.
fn text_calls<'t>(tree: &Tree, words: &Words, chain: &'t Chain) -> impl Iterator<Item = (&'t str, bool, &'t [Arg])> {
    let start = match &chain.start {
        Start::Builder { name, args } if words.is_builder(name) => Some((name.as_str(), false, args.as_slice())),
        // The reader knows a method by its name alone. When the app has a method `label` that returns an element, a chain
        // on something out of sight begins with that call: `Button::new("id").label("Save")`.
        Start::Function { name, function, args } if words.is_method(name) && starts_with_method(tree, name, *function) => {
            Some((name.as_str(), true, args.as_slice()))
        }
        _ => None,
    };
    let calls = chain.calls.iter().filter(|c| words.is_method(&c.name)).map(|c| (c.name.as_str(), true, c.args.as_slice()));
    let text = |name: &str, args: &'t [Arg]| if ONLY_TEXT.contains(&name) { args } else { args.get(..1).unwrap_or(args) };
    let calls: Vec<_> = calls.collect();
    start.into_iter().chain(calls).map(move |(name, method, args)| (name, method, text(name, args)))
}

/// The call that `chain` starts with, when it is to a function of the app that passes a parameter to a text builder: as
/// [`text_calls`] gives one, with the arguments for such parameters. Not one that `text_calls` gives already.
fn helper_call<'t>(tree: &'t Tree, words: &Words, helpers: &Helpers, chain: &'t Chain) -> Option<(&'t str, bool, Vec<&'t Arg>)> {
    let Start::Function { name, function: Some(f), args } = &chain.start else { return None };
    if words.is_method(name) && starts_with_method(tree, name, Some(*f)) {
        return None;
    }
    let text = helpers.text(*f, args);
    let method = tree.functions.get(*f)?.kind == Kind::Method;
    (!text.is_empty()).then_some((name.as_str(), method, text))
}

/// Whether a chain that starts with a call to `name` starts with a method, not with a function of the app of that name.
fn starts_with_method(tree: &Tree, name: &str, function: Option<usize>) -> bool {
    if let Some(f) = function.and_then(|f| tree.functions.get(f)) {
        return f.kind == Kind::Method;
    }
    // Several have the name. The reader starts a chain with a method only when each of that name returns an element.
    let mut methods = tree.functions.iter().filter(|f| f.kind == Kind::Method && f.name == name).peekable();
    methods.peek().is_some() && methods.all(|f| f.returns == Returns::Element)
}

/// Files are in the order of their paths, so this is that order and then the order in a file.
fn key(place: &Place) -> (usize, usize) {
    (place.file, place.bytes.start)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use rune_a11y_lint::{Names, read_files};

    use super::*;

    fn listing(text: &str) -> (Tree, Listing) {
        let tree = read_files(vec![(PathBuf::from("src/lib.rs"), text.to_string())], &Names::default()).expect("it parses");
        let listing = list(&tree, &Words::default(), true);
        (tree, listing)
    }

    /// `line:column builder value`, one for each literal.
    fn literals(text: &str) -> Vec<String> {
        let (_, l) = listing(text);
        l.literals.iter().map(|l| format!("{}:{} {} {}", l.place.line, l.place.column, l.builder, l.value)).collect()
    }

    fn view(body: &str) -> String {
        format!("use rune::{{El, row, text}};\nfn view(s: &S) -> El {{\n{body}\n}}")
    }

    #[test]
    fn lists_each_builder_once_in_the_order_written() {
        let text = view(
            "row().label(\"Save\").child(text(\"Saved\").help(\"Help\"))\n.placeholder(\"Find\").description(\"Describes\").key(\"not-text\")",
        );
        assert_eq!(
            literals(&text),
            ["3:13 label Save", "3:32 text Saved", "3:46 help Help", "4:14 placeholder Find", "4:34 description Describes"]
        );
    }

    #[test]
    fn lists_the_literals_in_branches_and_raw_strings() {
        let text = view(
            "row().label(if s.on { \"On\" } else { \"Off\" })\n.child(text(match s.k { K::A => \"Alpha\", _ => \"Other\" }))\n.help(r#\"Raw \"q\"\"#)",
        );
        assert_eq!(literals(&text), ["3:23 label On", "3:37 label Off", "4:33 text Alpha", "4:47 text Other", "5:7 help Raw \"q\""]);
        let (_, l) = listing(&text);
        let partly: Vec<&str> = l.not_read.iter().map(|n| n.builder.as_str()).collect();
        assert_eq!(partly, ["label", "text"], "{l:?}");
        assert!(l.not_read.iter().all(|n| n.why == Why::Partly));
    }

    #[test]
    fn what_is_done_by_hand_has_its_place() {
        let (_, l) = listing(&view("row().label(format!(\"é{:.1}\", s.n))\n.help(s.é(\n  s.names.join(\", \")))"));
        let found: Vec<(usize, usize, &str)> = l.by_hand.iter().map(|b| (b.line, b.column, b.builder.as_str())).collect();
        assert_eq!(found, [(3, 21, "label"), (5, 11, "help")], "{l:?}");
    }

    #[test]
    fn a_literal_in_a_macro_is_listed_with_the_macro() {
        let (_, l) = listing(&view("text(format!(\"{} items\", s.n)).label(tr!(\"save\"))"));
        let found: Vec<(&str, Option<&str>)> = l.literals.iter().map(|l| (l.value.as_str(), l.in_macro.as_deref())).collect();
        assert_eq!(found, [("{} items", Some("format")), ("save", Some("tr"))]);
    }

    #[test]
    fn what_isnt_a_literal_is_counted_as_not_read() {
        let text =
            format!("const SAVE: &str = \"Save\";\n{}", view("let l = \"Held\";\nrow().child(text(SAVE)).child(text(l)).label(s.name())"));
        let (tree, l) = listing(&text);
        assert!(l.literals.is_empty(), "{:?}", l.literals);
        let found: Vec<(String, &str, Why)> = l.not_read.iter().map(|n| (tree.show(&n.place), n.builder.as_str(), n.why)).collect();
        assert_eq!(
            found,
            [
                ("src/lib.rs:5:18".into(), "text", Why::Name),
                ("src/lib.rs:5:36".into(), "text", Why::Name),
                ("src/lib.rs:5:46".into(), "label", Why::NoLiteral)
            ]
        );
        assert_eq!(l.calls, 3);
    }

    #[test]
    fn a_label_on_something_out_of_sight_is_listed() {
        let (_, l) = listing("fn w(b: Button) -> El { Widget::new().label(\"W\").child(b.help(\"H\")) }");
        let found: Vec<&str> = l.literals.iter().map(|l| l.value.as_str()).collect();
        assert_eq!(found, ["W", "H"]);
    }

    /// The app has a method `label` of its own, and the reader knows methods by name: a widget's label is still listed.
    #[test]
    fn a_label_is_listed_when_the_app_has_a_method_of_that_name() {
        let (_, l) = listing(concat!(
            "use rune::{El, row};\nimpl Badge { fn label(self, s: &'static str) -> El { row() } }\n",
            "fn v(b: Badge) -> El { row().child(Button::new(\"id\").label(\"Save\")).child(b.label(\"New\")) }",
        ));
        assert_eq!(l.literals.iter().map(|l| l.value.as_str()).collect::<Vec<_>>(), ["Save", "New"]);
        assert_eq!(l.calls, 2);
    }

    /// A function named as a method is no method: what it is given is text only because it passes it to `text`.
    #[test]
    fn a_label_function_of_the_app_is_followed_as_any_other() {
        let (_, l) = listing(concat!(
            "use rune::{El, text};\nimpl Badge { fn label(self) -> &'static str { \"b\" } }\n",
            "fn label(s: &str) -> El { text(s) }\nfn v() -> El { label(\"Mine\") }",
        ));
        let found: Vec<(&str, bool, &str)> = l.literals.iter().map(|l| (l.builder.as_str(), l.method, l.value.as_str())).collect();
        assert_eq!(found, [("label", false, "Mine")]);
        assert_eq!(l.not_read, []);
    }

    /// The literals of `text`, and how many arguments weren't read.
    fn through(text: &str) -> (Vec<String>, usize) {
        let text = format!("use rune::{{El, col, row, text}};\n{text}");
        (literals(&text), listing(&text).1.not_read.len())
    }

    #[test]
    fn a_literal_given_to_a_helpers_text_parameter_is_listed() {
        let helper = "fn t(id: &str, s: &str) -> El { row().key(id).child(text(s).font(body())) }\n";
        assert_eq!(through(&format!("{helper}fn v() -> El {{ row().child(t(\"id\", \"Save\")) }}")), (vec!["3:36 t Save".into()], 0));
        // Each argument is read as a builder's is: the branches of an `if` are text, and a variable isn't followed.
        let (found, not_read) = through(&format!("{helper}fn v(o: bool) -> El {{ t(\"id\", if o {{ \"On\" }} else {{ \"Off\" }}) }}"));
        assert_eq!((found, not_read), (vec!["3:38 t On".into(), "3:52 t Off".into()], 1));
        assert_eq!(through(&format!("{helper}fn v() -> El {{ t(\"id\", NAME) }}")), (vec![], 1));
    }

    #[test]
    fn a_helper_may_be_a_closure_a_method_or_call_another_helper() {
        assert_eq!(through("fn v() -> El { let t = |s| text(s); row().child(t(\"Save\")) }"), (vec!["2:51 t Save".into()], 0));
        let chained = "fn t(s: &str) -> El { text(&s) }\nfn h(s: &str) -> El { t(s).label(s) }\nfn v() -> El { h(\"Save\") }";
        assert_eq!(through(chained), (vec!["4:18 h Save".into()], 0));
        // `row().badge("New")` isn't seen, so what the method is given isn't all known.
        let method = "impl App { fn badge(&self, s: &str) -> El { text(s) } }\nfn v(a: &App) -> El { row().child(a.badge(\"New\")) }";
        assert_eq!(through(method), (vec!["3:43 badge New".into()], 1));
    }

    #[test]
    fn a_parameter_in_another_type_is_the_same_text() {
        for body in ["text(s.into())", "text(String::from(s))", "let s = s.into(); let n = s.len(); text(s).key(n)"] {
            let text = format!(
                "fn t(s: impl Into<String>) -> El {{ {body} }}\nfn h(s: &str) -> El {{ t(s.to_string()) }}\nfn v() -> El {{ h(\"Save\") }}"
            );
            assert_eq!(through(&text), (vec!["4:18 h Save".into()], 0), "{body}");
        }
    }

    #[test]
    fn a_helper_that_calls_itself_ends() {
        assert_eq!(through("fn t(s: &str) -> El { if x() { t(s) } else { text(s) } }\nfn v() -> El { t(\"A\") }").0, ["3:18 t A"]);
    }

    /// Each has `"Save"` given to a parameter that isn't known to reach `text` as it is.
    #[test]
    fn a_parameter_that_is_changed_or_a_helper_passed_by_name_is_not_followed() {
        for helper in [
            "fn t(s: &str) -> El { let s = s.trim(); text(s) }",
            "fn t(mut s: String) -> El { s.push('x'); text(s) }",
            "fn t(s: &mut String) -> El { s.push('x'); text(s) }",
            "fn t(s: &str) -> El { text(s.trim()) }",
            "fn t(s: &str) -> El { row().children(names().map(|s| text(s))) }",
            "fn t(s: &str) -> El { text(s) }\nfn all() -> El { row().children(names().map(t)) }",
            "fn t(s: &str) -> El { text(s) }\nfn all() -> El { let f = t; f(\"All\") }",
        ] {
            let (found, not_read) = through(&format!("{helper}\nfn v() -> El {{ t(\"Save\") }}"));
            assert_eq!((found, not_read), (vec![], 1), "{helper}");
        }
    }

    /// `text(s)` stays an argument that isn't read while a call of the helper may be out of sight.
    #[test]
    fn a_helper_without_a_known_call_is_not_read() {
        assert_eq!(through("fn t(s: &str) -> El { text(s) }"), (vec![], 1));
        let in_a_test = "fn t(s: &str) -> El { text(s) }\n#[cfg(test)]\nmod tests { use super::*; fn p() -> El { t(\"T\") } }";
        assert_eq!(through(in_a_test), (vec![], 1));
        let two = "mod a { fn t(s: &str) -> El { text(s) }\nfn v() -> El { t(\"A\") } }\nmod b { fn t(s: &str) -> El { row() } }";
        assert_eq!(through(two), (vec!["3:18 t A".into()], 1));
    }

    /// How many arguments aren't read in `files`, where `src/ui/text.rs` has the helper `t` and calls it once.
    fn not_read_with(files: &[(&str, &str)], whole: bool) -> usize {
        let helper = "use rune::{El, text};\npub fn t(s: &str) -> El { text(s) }\nfn v() -> El { t(\"Here\") }";
        let own = [("src/ui/text.rs", helper)];
        let all = files.iter().chain(&own).map(|(path, text)| (PathBuf::from(path), (*text).to_string())).collect();
        let tree = read_files(all, &Names::default()).expect("it parses");
        list(&tree, &Words::default(), whole).not_read.len()
    }

    /// The reader leaves out a call that it can't resolve: `text(s)` then isn't read at every call.
    #[test]
    fn a_helper_with_a_call_out_of_sight_is_not_read() {
        for (path, text) in [
            ("src/main.rs", "use myapp::t;\nfn w() -> El { row().child(t(\"Save\")) }"),
            ("src/main.rs", "fn w() -> El { row().child(myapp::t(\"Save\")) }"),
            ("src/main.rs", "use myapp::t;\nfn w() -> El { row().children(names().map(t)) }"),
            ("src/main.rs", "use myapp::*;\nfn w() -> El { row().children(names().map(t)) }"),
            ("src/main.rs", "fn w() -> El { row().children(names().map(myapp::t)) }"),
            ("src/main.rs", "use myapp::t as tr;\nfn w() -> El { tr(\"Save\") }"),
            ("src/main.rs", "macro_rules! save { () => { t(\"Save\") } }"),
            ("src/lib.rs", "mod ui;\nfn w() -> El { row().child(ui::t(\"Save\")) }"),
            // The method is found, and what it is called on isn't.
            (
                "src/lib.rs",
                "mod ui;\nfn w() -> El { row().child(ui::t(\"Save\").card()) }\nimpl Card for El { fn card(self) -> El { row().child(self) } }",
            ),
        ] {
            assert_eq!(not_read_with(&[("src/ui/mod.rs", "mod text;\npub use text::t;"), (path, text)], true), 1, "{text}");
        }
    }

    /// A package's `main.rs` calls what its `lib.rs` has: one call there is found, the one in `main.rs` isn't.
    #[test]
    fn a_helper_of_the_library_called_from_main_is_not_read() {
        let lib = "use rune::{El, text};\npub fn t(s: &str) -> El { text(s) }\nfn v() -> El { t(\"Here\") }";
        let main = "use myapp::t;\nfn w() -> El { rune::row().child(t(\"Save\")) }";
        let not_read = |all: &[(&str, &str)]| {
            let files = all.iter().map(|(p, t)| (PathBuf::from(p), (*t).to_string())).collect();
            let tree = read_files(files, &Names::default()).expect("it parses");
            list(&tree, &Words::default(), true).not_read.iter().map(|n| tree.show(&n.place)).collect::<Vec<_>>()
        };
        assert_eq!(not_read(&[("src/lib.rs", lib)]), Vec::<String>::new());
        assert_eq!(not_read(&[("src/lib.rs", lib), ("src/main.rs", main)]), ["src/lib.rs:2:32"]);
    }

    #[test]
    fn a_helper_of_the_library_called_from_main_under_a_method_is_not_read() {
        let lib = concat!(
            "use rune::{El, text};\npub fn t(s: &str) -> El { text(s) }\nfn v() -> El { t(\"Here\") }\n",
            "pub trait Card: Into<El> { fn card(self) -> El { rune::row().child(self.into()) } }\nimpl Card for El {}",
        );
        let main = "use myapp::{Card, t};\nfn w() -> El { rune::row().child(t(\"Save\").card()) }";
        let files = [("src/lib.rs", lib), ("src/main.rs", main)].map(|(p, t)| (PathBuf::from(p), t.to_string())).to_vec();
        let tree = read_files(files, &Names::default()).expect("it parses");
        assert_eq!(list(&tree, &Words::default(), true).not_read.len(), 1);
    }

    #[test]
    fn a_helper_with_a_raw_name_is_found_out_of_sight() {
        let lib = "use rune::{El, text};\npub fn r#match(s: &str) -> El { text(s) }\nfn v() -> El { r#match(\"Here\") }";
        let not_read = |main: &[(&str, &str)]| {
            let files = main.iter().chain(&[("src/lib.rs", lib)]).map(|(p, t)| (PathBuf::from(p), (*t).to_string())).collect();
            let tree = read_files(files, &Names::default()).expect("it parses");
            list(&tree, &Words::default(), true).not_read.len()
        };
        assert_eq!(not_read(&[]), 0);
        assert_eq!(not_read(&[("src/main.rs", "fn w() -> El { rune::row().child(myapp::r#match(\"Save\")) }")]), 1);
    }

    #[test]
    fn a_helper_is_read_at_its_calls_from_other_files() {
        for text in [
            "use crate::ui::text::t;\nfn w() -> El { t(\"Save\") }",
            "fn w() -> El { crate::ui::text::t(\"Save\") }",
            "use crate::ui::list;\nfn w() -> El { let t = now(); row().key(t) }",
            "fn w<'t>(p: &'t P) -> El { row().key(p.t).key(P { t: 1 }) }",
        ] {
            assert_eq!(not_read_with(&[("src/view.rs", text)], true), 0, "{text}");
            // With `--base`, a file that isn't read may call it.
            assert_eq!(not_read_with(&[("src/view.rs", text)], false), 1, "{text}");
        }
    }

    #[test]
    fn the_color_of_a_placeholder_is_no_text() {
        let (_, l) = listing(&view("row().placeholder(\"Find\", rgb(\"#888888\")).placeholder(s.hint, p.faint)"));
        assert_eq!(l.literals.iter().map(|l| l.value.as_str()).collect::<Vec<_>>(), ["Find"]);
        assert_eq!(l.not_read.len(), 1, "{l:?}");
    }

    #[test]
    fn the_names_of_a_config_replace_runes() {
        let words = Words { builders: vec!["headline".into()], methods: vec!["caption".into()], ..Words::default() };
        let text = concat!(
            "use rune::{El, headline, text};\nfn v(b: B) -> El {\n",
            "headline(\"H\", \"id\").caption(\"C\").label(\"L\").child(text(\"T\")).child(Badge::new(\"id\").caption(\"B\")) }",
        );
        let tree = read_files(vec![(PathBuf::from("src/lib.rs"), text.to_string())], &words.names()).expect("it parses");
        let l = list(&tree, &words, true);
        let found: Vec<(&str, bool, &str)> = l.literals.iter().map(|l| (l.builder.as_str(), l.method, l.value.as_str())).collect();
        assert_eq!(found, [("headline", false, "H"), ("caption", true, "C"), ("caption", true, "B")]);
    }

    #[test]
    fn what_a_lookup_gives_a_helper_is_from_the_catalog() {
        let lookup = lookups::Lookup { call: lookups::Call::Method("text".into()), key: 0, from: None };
        let words = Words { lookups: vec![lookup], ..Words::default() };
        let text = view("row().child(hint(c.text(k::SAVE))).child(hint(c.text(\"save\"))).child(hint(\"Save\"))");
        let text = format!("{text}\nfn hint(s: String) -> El {{ text(s) }}");
        let tree = read_files(vec![(PathBuf::from("src/lib.rs"), text)], &words.names()).expect("it parses");
        let l = list(&tree, &words, true);
        let found: Vec<(&str, &Role)> = l.literals.iter().map(|l| (l.value.as_str(), &l.role)).collect();
        assert_eq!(found, [("save", &Role::Key), ("Save", &Role::Text { template: false })]);
        assert_eq!((l.from_catalog, l.not_read.len()), (2, 0));
    }

    #[test]
    fn test_code_is_counted_not_listed() {
        let text = format!("{}\n#[cfg(test)]\nmod tests {{ fn t() -> El {{ text(\"T\").label(\"L\") }} }}", view("text(\"Shown\")"));
        let (_, l) = listing(&text);
        assert_eq!(l.literals.iter().map(|l| l.value.as_str()).collect::<Vec<_>>(), ["Shown"]);
        assert_eq!((l.in_tests, l.calls), (2, 1));
    }

    #[test]
    fn a_text_function_of_the_app_is_no_builder() {
        let (_, l) = listing("use rune::El;\nfn text(s: &str) -> El { todo!() }\nfn v() -> El { text(\"Mine\").label(\"L\") }");
        assert_eq!(l.literals.iter().map(|l| l.value.as_str()).collect::<Vec<_>>(), ["L"]);
    }
}
