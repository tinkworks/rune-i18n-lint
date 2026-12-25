//! Which functions and methods take text a person reads: Rune's, or those a `--config` file names.

use std::path::Path;

use rune_a11y_lint::Names;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

/// Rune's builder whose argument is text a person reads.
const BUILDERS: &[&str] = &["text"];
/// Rune's methods whose argument is text a person reads or hears.
const METHODS: &[&str] = &["label", "help", "placeholder", "description"];

/// The text builders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Words {
    /// Functions of the library: `text("Save")`.
    pub(crate) builders: Vec<String>,
    /// Methods: `.label("Save")`.
    pub(crate) methods: Vec<String>,
}

impl Default for Words {
    fn default() -> Self {
        let list = |names: &[&str]| names.iter().map(|n| (*n).to_string()).collect();
        Words { builders: list(BUILDERS), methods: list(METHODS) }
    }
}

impl Words {
    /// What the file at `path` names. The error says where and why, with the path.
    pub(crate) fn read(path: &Path) -> Result<Words, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Words::parse(&text).map_err(|(at, why)| format!("{}:{}: {why}", path.display(), line(&text, at)))
    }

    /// A list the file has replaces Rune's; one it leaves out stays Rune's. The error has the byte it is at.
    fn parse(text: &str) -> Result<Words, (usize, String)> {
        let file = DeTable::parse(text).map_err(|e| (e.span().map_or(0, |s| s.start), e.message().to_string()))?;
        let mut words = Words::default();
        for (name, value) in file.get_ref() {
            let list = match name.get_ref().as_ref() {
                "builders" => &mut words.builders,
                "methods" => &mut words.methods,
                other => return Err((name.span().start, format!("`{other}` isn't known: the names are `builders` and `methods`"))),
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

/// The line of the byte `at`, from 1.
fn line(text: &str, at: usize) -> usize {
    text.bytes().take(at).filter(|b| *b == b'\n').count() + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_replaces_runes_and_a_missing_one_does_not() {
        let words = Words::parse("# ours\nmethods = [\"caption\", \"label\"]\n").expect("it parses");
        assert_eq!(words.methods, ["caption", "label"]);
        assert_eq!(words.builders, ["text"]);
        assert_eq!(Words::parse(""), Ok(Words::default()));
        assert!(Words::parse("builders = []").is_ok_and(|w| w.builders.is_empty() && w.is_method("help")));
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
        ] {
            let (byte, said) = Words::parse(text).expect_err(text);
            assert!(line(text, byte) == at && said.contains(why), "{text:?}: {byte} {said}");
        }
    }
}
