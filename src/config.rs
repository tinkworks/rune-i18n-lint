//! Which functions and methods take text a person reads: Rune's, or those a `--config` file names. And the lookups of the
//! app's own catalog, its baseline and the files to leave out, which only that file names.

use std::path::{Path, PathBuf};

use rune_a11y_lint::Names;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use crate::files::Glob;
use crate::lookups::{Call, Lookup};

/// Rune's builder whose argument is text a person reads.
const BUILDERS: &[&str] = &["text"];
/// Rune's methods whose argument is text a person reads or hears.
const METHODS: &[&str] = &["label", "help", "placeholder", "description"];

/// The text builders, and the lookups that give them text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Words {
    /// Functions of the library: `text("Save")`.
    pub(crate) builders: Vec<String>,
    /// Methods: `.label("Save")`.
    pub(crate) methods: Vec<String>,
    /// Of the app's own catalog: `c.text(k::SAVE)`.
    pub(crate) lookups: Vec<Lookup>,
    /// The file [`crate::baseline`] reads, when `--baseline` names none.
    pub(crate) baseline: Option<PathBuf>,
    /// The files that aren't read, by their paths under the root.
    pub(crate) exclude: Vec<Glob>,
}

impl Default for Words {
    fn default() -> Self {
        let list = |names: &[&str]| names.iter().map(|n| (*n).to_string()).collect();
        Words { builders: list(BUILDERS), methods: list(METHODS), lookups: Vec::new(), baseline: None, exclude: Vec::new() }
    }
}

impl Words {
    /// What the file at `path` names. The error says where and why, with the path.
    pub(crate) fn read(path: &Path) -> Result<Words, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut words = Words::parse(&text).map_err(|(at, why)| format!("{}:{}: {why}", path.display(), line(&text, at)))?;
        // From the file that names it, wherever the command is run.
        words.baseline = words.baseline.map(|b| path.parent().map_or_else(|| b.clone(), |dir| dir.join(&b)));
        Ok(words)
    }

    /// A list the file has replaces Rune's; one it leaves out stays Rune's. The error has the byte it is at.
    fn parse(text: &str) -> Result<Words, (usize, String)> {
        let file = DeTable::parse(text).map_err(|e| (e.span().map_or(0, |s| s.start), e.message().to_string()))?;
        let mut words = Words::default();
        for (name, value) in file.get_ref() {
            let list = match name.get_ref().as_ref() {
                "builders" => &mut words.builders,
                "methods" => &mut words.methods,
                "lookups" => {
                    words.lookups = lookups(value)?;
                    continue;
                }
                "baseline" => {
                    let file = value.get_ref().as_str().filter(|f| !f.is_empty());
                    let why = "isn't the path of a file, such as `\"i18n-baseline.json\"`";
                    words.baseline = Some(file.ok_or_else(|| (value.span().start, why.to_string()))?.into());
                    continue;
                }
                "exclude" => {
                    words.exclude = globs(text, value)?;
                    continue;
                }
                other => {
                    let known = "`builders`, `methods`, `lookups`, `baseline` and `exclude`";
                    let why = format!("`{other}` isn't known: the names are {known}");
                    return Err((name.span().start, why));
                }
            };
            *list = names(value)?;
        }
        if words.builders.is_empty() && words.methods.is_empty() {
            return Err((0, "names no text builder: nothing would be checked".into()));
        }
        Ok(words)
    }

    /// What the reader looks for: Rune's names, and these. One that isn't Rune's method shows a chain whose start is out
    /// of sight, as `label` does.
    pub(crate) fn names(&self) -> Names {
        let mut names = Names::default();
        names.builders.extend(self.builders.iter().cloned());
        names.shared.extend(self.methods.iter().cloned());
        names
    }

    pub(crate) fn is_builder(&self, name: &str) -> bool {
        self.builders.iter().any(|n| n == name)
    }

    pub(crate) fn is_method(&self, name: &str) -> bool {
        self.methods.iter().any(|n| n == name)
    }
}

/// The list of names that `value` is.
fn names(value: &Spanned<DeValue<'_>>) -> Result<Vec<String>, (usize, String)> {
    let at = value.span().start;
    let list = value.get_ref().as_array().ok_or_else(|| (at, "isn't a list of names: `[\"label\"]`".to_string()))?;
    let name = |v: &Spanned<DeValue<'_>>| match v.get_ref().as_str() {
        Some(name) if syn::parse_str::<syn::Ident>(name).is_ok() => Ok(name.to_string()),
        _ => Err((v.span().start, "isn't the name of a function or method, such as `\"label\"`".to_string())),
    };
    list.iter().map(name).collect()
}

/// The globs that `value` lists, in the file `text`.
fn globs(text: &str, value: &Spanned<DeValue<'_>>) -> Result<Vec<Glob>, (usize, String)> {
    let why = "isn't a list of globs: `[\"src/gallery/**\"]`";
    let list = value.get_ref().as_array().ok_or_else(|| (value.span().start, why.to_string()))?;
    let glob = |v: &Spanned<DeValue<'_>>| {
        let at = v.span().start;
        let written = v.get_ref().as_str().ok_or_else(|| (at, "isn't a glob, such as `\"src/gallery/**\"`".to_string()))?;
        Glob::parse(written, (line(text, at), column(text, at))).map_err(|why| (at, format!("{written:?} {why}")))
    };
    list.iter().map(glob).collect()
}

/// The lookups that `value` lists.
fn lookups(value: &Spanned<DeValue<'_>>) -> Result<Vec<Lookup>, (usize, String)> {
    let why = "isn't a list of lookups: `[{ method = \"text\", key = 0 }]`";
    let list = value.get_ref().as_array().ok_or_else(|| (value.span().start, why.to_string()))?;
    list.iter().map(lookup).collect()
}

/// `{ method = "text", key = 0, from = "k::*" }`, or with `function = "Catalog::text"`. Without `key` it is the first
/// argument.
fn lookup(value: &Spanned<DeValue<'_>>) -> Result<Lookup, (usize, String)> {
    let at = value.span().start;
    let table = value.get_ref().as_table().ok_or_else(|| (at, "isn't a lookup: `{ method = \"text\", key = 0 }`".to_string()))?;
    let (mut calls, mut key, mut from) = (Vec::new(), 0, None);
    for (name, value) in table {
        let wrong = |why: &str| (value.span().start, why.to_string());
        let text = value.get_ref().as_str();
        match name.get_ref().as_ref() {
            "method" => {
                let method = text.filter(|m| syn::parse_str::<syn::Ident>(m).is_ok());
                calls.push(Call::Method(method.ok_or_else(|| wrong("isn't the name of a method, such as `\"text\"`"))?.to_string()));
            }
            "function" => {
                calls.push(Call::Function(text.and_then(path).ok_or_else(|| wrong("isn't a function, such as `\"Catalog::text\"`"))?));
            }
            "key" => {
                let number = value.get_ref().as_integer().and_then(|n| usize::from_str_radix(n.as_str(), n.radix()).ok());
                key = number.ok_or_else(|| wrong("isn't the number of an argument, from 0"))?;
            }
            "from" => {
                let before = text.and_then(|t| t.strip_suffix("::*")).and_then(path);
                from = Some(before.ok_or_else(|| wrong("isn't where the keys are, such as `\"k::*\"`"))?);
            }
            other => {
                let why = format!("`{other}` isn't known: a lookup has `method` or `function`, `key` and `from`");
                return Err((name.span().start, why));
            }
        }
    }
    match (calls.pop(), calls.is_empty()) {
        (Some(call), true) => Ok(Lookup { call, key, from }),
        _ => Err((at, "a lookup needs a `method` or a `function`, and not both".to_string())),
    }
}

/// The names in `Catalog::text`.
fn path(written: &str) -> Option<Vec<String>> {
    written.split("::").map(|name| syn::parse_str::<syn::Ident>(name).ok().map(|_| name.to_string())).collect()
}

/// The line of the byte `at`, from 1.
fn line(text: &str, at: usize) -> usize {
    text.bytes().take(at).filter(|b| *b == b'\n').count() + 1
}

/// The column of the byte `at`, in characters from 1.
fn column(text: &str, at: usize) -> usize {
    let before = text.get(..at).unwrap_or(text);
    before.rsplit('\n').next().map_or(0, |line| line.chars().count()) + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glob_knows_where_it_stands() {
        let words = Words::parse("exclude = [\n  \"é/**\", \"examples/**\",\n]").expect("it parses");
        assert_eq!(Ok(words.exclude), ["é/**", "examples/**"].iter().zip([3, 11]).map(|(g, at)| Glob::parse(g, (2, at))).collect());
    }

    #[test]
    fn a_list_replaces_runes_and_a_missing_one_does_not() {
        let words = Words::parse("# ours\nmethods = [\"caption\", \"label\"]\n").expect("it parses");
        assert_eq!(words.methods, ["caption", "label"]);
        assert_eq!(words.builders, ["text"]);
        assert_eq!(Words::parse(""), Ok(Words::default()));
        assert!(Words::parse("builders = []").is_ok_and(|w| w.builders.is_empty() && w.is_method("help")));
    }

    #[test]
    fn a_lookup_has_a_call_a_key_and_where_keys_are() {
        let text = concat!(
            "lookups = [\n  { method = \"text\" },\n  { method = \"text_in\", key = 1, from = \"i18n::k::*\" },\n",
            "  { function = \"Catalog::text\", key = 1 },\n]\n",
        );
        let words = Words::parse(text).expect("it parses");
        assert_eq!(
            words.lookups,
            [
                Lookup { call: Call::Method("text".into()), key: 0, from: None },
                Lookup { call: Call::Method("text_in".into()), key: 1, from: Some(vec!["i18n".into(), "k".into()]) },
                Lookup { call: Call::Function(vec!["Catalog".into(), "text".into()]), key: 1, from: None },
            ]
        );
        assert_eq!(Words { lookups: Vec::new(), ..words }, Words::default());
        assert_eq!(Words::parse("[[lookups]]\nmethod = \"text\"").map(|w| w.lookups.len()), Ok(1));
    }

    #[test]
    fn a_mistake_is_an_error_at_its_line() {
        for (text, at, why) in [
            ("\nmethod = [\"a\"]", 2, "`method` isn't known"),
            ("builders = [\"a\"]\nmethods = \"label\"", 2, "isn't a list"),
            ("methods = [\n\"label\",\n\".help\"]", 3, "isn't the name"),
            ("methods = [1]", 1, "isn't the name"),
            ("methods = []\nbuilders = []", 1, "names no text builder"),
            ("\n\nmethods = [", 3, ""),
            ("\nbaseline = 1", 2, "isn't the path"),
            ("baseline = \"\"", 1, "isn't the path"),
            ("exclude = \"src/**\"", 1, "isn't a list of globs"),
            ("exclude = [\n1]", 2, "isn't a glob"),
            ("exclude = [\n\"examples/\"]", 2, "\"examples/\" names no file"),
            ("lookups = \"text\"", 1, "isn't a list of lookups"),
            ("lookups = [\n\"text\"]", 2, "isn't a lookup"),
            ("[[lookups]]\nkey = 0", 1, "needs a `method`"),
            ("[[lookups]]\nmethod = \"a\"\nfunction = \"b\"", 1, "not both"),
            ("[[lookups]]\nmethod = \"C::text\"", 2, "isn't the name of a method"),
            ("[[lookups]]\nfunction = \"C::\"", 2, "isn't a function"),
            ("[[lookups]]\nmethod = \"a\"\nkey = -1", 3, "isn't the number"),
            ("[[lookups]]\nmethod = \"a\"\nfrom = \"k\"", 3, "isn't where the keys are"),
            ("[[lookups]]\nmethod = \"a\"\narg = 1", 3, "`arg` isn't known"),
        ] {
            let (byte, said) = Words::parse(text).expect_err(text);
            assert!(line(text, byte) == at && said.contains(why), "{text:?}: {byte} {said}");
        }
    }
}
