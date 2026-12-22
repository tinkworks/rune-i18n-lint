//! The string literals given to text builders, from the chains the reader found.

use std::collections::BTreeMap;

use rune_a11y_lint::{Arg, ArgKind, Chain, Place, Start, Tree};

/// The builder whose argument is text a person reads.
const BUILDER: &str = "text";
/// The methods whose argument is text a person reads or hears.
const METHODS: &[&str] = &["label", "help", "placeholder", "description"];

/// A string literal given to a text builder.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Literal {
    pub(crate) place: Place,
    /// `text`, or the method: `label`.
    pub(crate) builder: String,
    pub(crate) value: String,
    /// The macro it is an argument of: `format`.
    pub(crate) in_macro: Option<String>,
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

/// What [`list`] found.
#[derive(Debug, Default)]
pub(crate) struct Listing {
    /// Each once, by file and then as they are written.
    pub(crate) literals: Vec<Literal>,
    /// By file and then as they are written.
    pub(crate) not_read: Vec<NotRead>,
    /// Calls of a text builder outside test code.
    pub(crate) calls: usize,
    /// String literals given to a text builder in code only compiled for tests, which aren't listed.
    pub(crate) in_tests: usize,
}

/// Every string literal given to a text builder in `tree`, and every argument of one that isn't a literal.
pub(crate) fn list(tree: &Tree) -> Listing {
    let mut literals = BTreeMap::new();
    let mut not_read = BTreeMap::new();
    let mut listing = Listing::default();
    for chain in &tree.chains {
        for (builder, args) in text_calls(chain) {
            if chain.test {
                listing.in_tests += args.iter().map(|a| a.strings.len()).sum::<usize>();
                continue;
            }
            listing.calls += 1;
            for arg in args {
                for s in &arg.strings {
                    let literal = Literal {
                        place: s.place.clone(),
                        builder: builder.to_string(),
                        value: s.value.clone(),
                        in_macro: s.in_macro.clone(),
                    };
                    literals.entry(key(&s.place)).or_insert(literal);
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
    listing.not_read = not_read.into_values().collect();
    listing
}

/// The calls of `chain` that are text builders, each with its arguments.
fn text_calls(chain: &Chain) -> impl Iterator<Item = (&str, &[Arg])> {
    let start = match &chain.start {
        Start::Builder { name, args } if name == BUILDER => Some((name.as_str(), args.as_slice())),
        _ => None,
    };
    let calls = chain.calls.iter().filter(|c| METHODS.contains(&c.name.as_str())).map(|c| (c.name.as_str(), c.args.as_slice()));
    start.into_iter().chain(calls)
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
        let listing = list(&tree);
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
