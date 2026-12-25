//! The string literals given to text builders, from the chains the reader found.

use std::collections::{BTreeMap, BTreeSet};

use rune_a11y_lint::{Arg, ArgKind, Chain, Kind, Place, Returns, Start, Text, Tree};
use syn::Expr;

use crate::config::Words;
use crate::lookups;
use crate::macros::Macros;
use crate::methods::OwnMethods;
use crate::roles::{self, Role};
use crate::shapes::{self, Shape};

/// Rune's text builders that take nothing but text. Of any other, only the first argument is: `.placeholder("Find", color)`.
const ONLY_TEXT: &[&str] = &["text", "label", "help", "description"];

/// A string literal given to a text builder.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Literal {
    pub(crate) place: Place,
    /// `text`, or the method: `label`.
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
    /// Calls of a text builder outside test code.
    pub(crate) calls: usize,
    /// String literals given to a text builder in code only compiled for tests, which aren't listed.
    pub(crate) in_tests: usize,
    /// String literals in an argument that decide which text it is. The reader leaves them out, so `literals` has none.
    pub(crate) deciding: usize,
    /// Arguments that are nothing but lookups in the app's own catalog, each with its key in sight. `not_read` has none.
    pub(crate) from_catalog: usize,
}

/// Every string literal given to one of the text builders `words` in `tree`, and every argument of one that isn't a literal.
pub(crate) fn list(tree: &Tree, words: &Words) -> Listing {
    let mut literals = BTreeMap::new();
    let mut not_read = BTreeMap::new();
    let mut by_hand = BTreeMap::new();
    let mut deciding = BTreeSet::new();
    let mut from_catalog = BTreeSet::new();
    let mut listing = Listing::default();
    let macros = Macros::of(tree);
    let own = OwnMethods::of(tree, words);
    for chain in &tree.chains {
        for (builder, method, all) in text_calls(tree, words, chain) {
            let own = if method { own.text(builder, all.len()) } else { None };
            let args: Vec<&Arg> = match own {
                Some(text) => text.iter().filter_map(|at| all.get(*at)).collect(),
                None => text_args(builder, all).iter().collect(),
            };
            if chain.test {
                listing.in_tests += args.iter().map(|a| a.strings.len()).sum::<usize>();
                continue;
            }
            for (_, arg) in own.iter().flat_map(|text| all.iter().enumerate().filter(|(at, _)| !text.contains(at))) {
                for l in not_shown(tree, &macros, words, builder, arg) {
                    literals.entry(key(&l.place)).or_insert(l);
                }
            }
            if own.is_some_and(BTreeSet::is_empty) {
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
                    literals.entry(key(&s.place)).or_insert(literal(builder, method, s, role(arg, found.as_deref(), s)));
                }
                if parsed.as_ref().is_some_and(|e| lookups::gives(e, &words.lookups)) {
                    from_catalog.insert(key(&arg.place));
                    continue;
                }
                let why = match (&arg.kind, arg.strings.is_empty()) {
                    (ArgKind::Text(_), _) => continue,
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

/// What `s`, a literal in `arg`, is, when `found` has the roles of all in it, or is `None` for one that doesn't parse alone.
fn role(arg: &Arg, found: Option<&[(usize, Role)]>, s: &Text) -> Role {
    match (&arg.kind, found) {
        (ArgKind::Text(_), _) => Role::Text { template: false },
        (_, None) => Role::not_followed("in an argument that doesn't parse alone"),
        (_, Some(found)) => {
            let at = s.place.bytes.start.checked_sub(arg.place.bytes.start);
            let role = found.iter().find(|(start, _)| Some(*start) == at).map(|(_, r)| r.clone());
            role.unwrap_or_else(|| Role::not_followed("not found when its argument was read again"))
        }
    }
}

fn literal(builder: &str, method: bool, s: &Text, role: Role) -> Literal {
    Literal { place: s.place.clone(), builder: builder.to_string(), method, value: s.value.clone(), in_macro: s.in_macro.clone(), role }
}

/// The literals in `arg`, given to a parameter of the app's own method `.name()` that isn't seen to reach a text builder. What
/// would be text isn't followed; a key stays one.
fn not_shown<'t>(tree: &Tree, macros: &Macros, words: &Words, name: &'t str, arg: &'t Arg) -> impl Iterator<Item = Literal> + use<'t> {
    let parsed: Option<Expr> = if arg.strings.is_empty() { None } else { syn::parse_str(tree.text(&arg.place)).ok() };
    let found = parsed.as_ref().map(|e| roles::of(e, macros, &words.lookups));
    arg.strings.iter().map(move |s| {
        let role = match role(arg, found.as_deref(), s) {
            Role::Text { .. } => Role::not_followed(format!("given to the app's own `.{name}()`, not seen to reach a text builder there")),
            other => other,
        };
        literal(name, true, s, role)
    })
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

/// The calls of `chain` named as text builders, each with whether it is a method and all its arguments.
pub(crate) fn text_calls<'t>(tree: &Tree, words: &Words, chain: &'t Chain) -> impl Iterator<Item = (&'t str, bool, &'t [Arg])> {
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
    let calls: Vec<_> = calls.collect();
    start.into_iter().chain(calls)
}

/// Those of `args`, given to Rune's text builder `name`, that may be text.
pub(crate) fn text_args<'t>(name: &str, args: &'t [Arg]) -> &'t [Arg] {
    if ONLY_TEXT.contains(&name) { args } else { args.get(..1).unwrap_or(args) }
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
        let listing = list(&tree, &Words::default());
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

    /// Each literal of `calls`, on an app's form with `method`, with whether it is text.
    fn given_to_own(method: &str, calls: &str) -> Vec<(String, bool)> {
        let text = format!("use rune::{{El, row, text}};\nimpl Form {{ {method} }}\nfn v(f: &mut Form) {{ {calls} }}");
        let (_, l) = listing(&text);
        l.literals.iter().map(|l| (l.value.clone(), matches!(l.role, Role::Text { .. }))).collect()
    }

    #[test]
    fn a_method_of_the_app_with_more_parameters_is_followed_to_a_text_builder() {
        let call = "f.label(\"dark-mode\", \"Dark mode\");";
        let is = |id: bool, title: bool| vec![("dark-mode".to_string(), id), ("Dark mode".to_string(), title)];
        for body in ["self.add(text(title).key(id));", "let title = title.into(); self.add(row().label(title));", "self.add(text(&title));"]
        {
            let method = format!("fn label(&mut self, id: &str, title: &str) {{ {body} }}");
            assert_eq!(given_to_own(&method, call), is(false, true), "{body}");
        }
        // Kept for later, or changed: not followed.
        for body in ["self.title = title;", "self.add(text(title.trim()));", "let title = title.trim(); self.add(text(title));"] {
            let method = format!("fn label(&mut self, id: &str, title: &str) {{ {body} }}");
            assert_eq!(given_to_own(&method, call), is(false, false), "{body}");
        }
        // The method may return an element, and then a chain begins with it.
        let element = "fn label(&self, id: &str, title: &str) -> El { row().key(id).child(text(title)) }";
        assert_eq!(given_to_own(element, call), is(false, true));
    }

    /// A call inside a method is read as any other: `.label(id, title)` there is to the app's method, not to Rune's.
    #[test]
    fn a_method_that_forwards_to_one_of_the_app_shows_nothing_by_it() {
        let label = "fn label(&mut self, id: &str, title: Key) { self.form.label(id, title); }";
        assert_eq!(given_to_own(label, "f.label(\"dark\", DARK);"), [("dark".into(), false)]);
        let both =
            "fn label(&mut self, id: &str, title: Key) {}\nfn description(&mut self, id: &str, title: Key) { self.label(id, title); }";
        assert_eq!(given_to_own(both, "f.description(\"dark\", DARK);"), [("dark".into(), false)]);
        // What it also gives to a text builder is text, and so is what it gives to Rune's own `.label()`.
        let shows = "fn label(&mut self, id: &str, title: &str) { self.form.label(id, title); self.add(row().label(title)); }";
        assert_eq!(given_to_own(shows, "f.label(\"dark\", \"Dark\");"), [("dark".into(), false), ("Dark".into(), true)]);
    }

    /// Rune's own `.label()` takes one argument and `.placeholder()` two, and a method with another number isn't the one called.
    #[test]
    fn only_a_call_with_the_methods_own_number_of_arguments_is_to_it() {
        let label = "fn label(&mut self, id: &str, title: Key) {}";
        assert_eq!(given_to_own(label, "f.label(\"Save\");"), [("Save".into(), true)]);
        assert_eq!(given_to_own(label, "f.label(\"a\", \"b\", \"c\");"), ["a", "b", "c"].map(|s| (s.to_string(), true)));
        let two = "fn placeholder(&mut self, id: &str, color: Color) {}";
        assert_eq!(given_to_own(two, "f.placeholder(\"Find\", FAINT);"), [("Find".into(), true)]);
        let three = "fn placeholder(&mut self, id: &str, title: Key, color: Color) {}";
        assert_eq!(given_to_own(three, "f.placeholder(\"find\", FIND, FAINT);"), [("find".into(), false)]);
        // A function isn't called with a `.`, and one only in tests isn't called here.
        assert_eq!(given_to_own("fn label(id: &str, title: Key) {}", "f.label(\"a\", K);"), [("a".into(), true)]);
        assert_eq!(given_to_own("#[cfg(test)] fn label(&self, id: &str, title: Key) {}", "f.label(\"a\", K);"), [("a".into(), true)]);
    }

    /// A key stays a key, what is done by hand isn't known to be text, and a call that shows nothing is no text builder's.
    #[test]
    fn what_an_own_method_is_given_and_does_not_show_is_only_counted() {
        let (_, l) = listing(concat!(
            "impl Form { fn label(&mut self, id: String, title: Key) {} }\n",
            "fn v(f: &mut Form) { f.label(format!(\"row-{:02}\", n), Key::named(KEYS, \"dark\")); }",
        ));
        let roles: Vec<(&str, &Role)> = l.literals.iter().map(|l| (l.value.as_str(), &l.role)).collect();
        assert!(matches!(roles[..], [("row-{:02}", Role::NotFollowed(_)), ("dark", Role::Key)]), "{roles:?}");
        assert_eq!((l.by_hand.len(), l.not_read.len(), l.calls), (0, 0, 0));
        // Also one given through the app's own macro.
        let (_, l) = listing(concat!(
            "macro_rules! tr { ($key:literal) => { I18N.text(Key::named(KEYS, $key)) }; }\n",
            "impl Form { fn label(&mut self, id: &str, title: String) {} }\nfn v(f: &mut Form) { f.label(ID, tr!(\"dark\")); }",
        ));
        assert_eq!(l.literals.iter().map(|l| &l.role).collect::<Vec<_>>(), [&Role::Key]);
        // And one given to a lookup of the app's own catalog.
        let lookup = lookups::Lookup { call: lookups::Call::Method("msg".into()), key: 0, from: None };
        let words = Words { lookups: vec![lookup], ..Words::default() };
        let source = "impl Form { fn label(&mut self, id: &str, title: String) {} }\nfn v(f: &mut Form) { f.label(ID, c.msg(\"dark\")); }";
        let tree = read_files(vec![(PathBuf::from("src/lib.rs"), source.to_string())], &Names::default()).expect("it parses");
        let l = list(&tree, &words);
        assert_eq!(l.literals.iter().map(|l| &l.role).collect::<Vec<_>>(), [&Role::Key]);
    }

    /// A helper that is named as a builder is one all the same: what it is given isn't followed yet (#19).
    #[test]
    fn a_label_function_of_the_app_is_no_builder() {
        let (_, l) = listing(concat!(
            "use rune::{El, text};\nimpl Badge { fn label(self) -> &'static str { \"b\" } }\n",
            "fn label(s: &str) -> El { text(s) }\nfn v() -> El { label(\"Mine\") }",
        ));
        assert!(l.literals.is_empty(), "{:?}", l.literals);
        assert_eq!(l.not_read.len(), 1);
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
        let l = list(&tree, &words);
        let found: Vec<(&str, bool, &str)> = l.literals.iter().map(|l| (l.builder.as_str(), l.method, l.value.as_str())).collect();
        assert_eq!(found, [("headline", false, "H"), ("caption", true, "C"), ("caption", true, "B")]);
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
