//! The old findings an app has accepted, for `--baseline FILE`: how many `untranslated-text` findings each file has, a
//! number that may only go down.

use std::collections::BTreeMap;
use std::path::Path;

use crate::json::{self, Json};
use crate::rules::{Finding, UNTRANSLATED_TEXT};

/// Each file's path under the root, with `/`, and its count. One without a finding isn't in it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Baseline(BTreeMap<String, usize>);

/// A file whose count isn't its entry's.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Differs {
    pub(crate) file: String,
    pub(crate) count: usize,
    pub(crate) entry: usize,
}

/// The findings of now beside a baseline.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Compared {
    /// By path, as `under`.
    pub(crate) over: Vec<Differs>,
    pub(crate) under: Vec<Differs>,
    /// How many findings the entries allow.
    pub(crate) within: usize,
}

impl Baseline {
    pub(crate) fn read(path: &Path) -> Result<Baseline, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Baseline::parse(&text).map_err(|why| format!("{}:{why}", path.display()))
    }

    /// The error begins with `line:column: `.
    fn parse(text: &str) -> Result<Baseline, String> {
        let Json::Object(members) = json::parse(text)? else {
            return Err("1:1: isn't a JSON object from files to counts: `{ \"src/ui.rs\": 2 }`".into());
        };
        let mut counts = BTreeMap::new();
        for (name, value) in members {
            let at = |why: &str| format!("{}:{}: {:?} {why}", name.line, name.column, name.text);
            let count = if let Json::Number(n) = &value { n.parse().ok() } else { None };
            let count = count.ok_or_else(|| at("needs a count, a whole number from 0"))?;
            // Two changes merged side by side: neither count is known to be right.
            if counts.insert(name.text.clone(), count).is_some() {
                return Err(at("is there twice"));
            }
        }
        Ok(Baseline(counts))
    }

    /// What `findings` under `root` would be accepted by.
    pub(crate) fn of(root: &Path, findings: &[Finding]) -> Baseline {
        let mut counts = BTreeMap::new();
        for f in findings.iter().filter(|f| f.rule == UNTRANSLATED_TEXT) {
            *counts.entry(under(root, &f.file)).or_default() += 1;
        }
        Baseline(counts)
    }

    pub(crate) fn files(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn findings(&self) -> usize {
        self.0.values().sum()
    }

    /// One file a line, sorted, so that a change of one file is a change of one line.
    pub(crate) fn json(&self) -> String {
        if self.0.is_empty() {
            return "{}\n".into();
        }
        let lines: Vec<String> = self.0.iter().map(|(file, count)| format!("  {}: {count}", json::quoted(file))).collect();
        format!("{{\n{}\n}}\n", lines.join(",\n"))
    }

    /// `now` beside this one, which was stored. A file that one of them lacks has 0 there.
    pub(crate) fn compare(&self, now: &Baseline) -> Compared {
        let mut compared = Compared::default();
        let gone = self.0.keys().filter(|file| !now.0.contains_key(*file));
        for file in now.0.keys().chain(gone) {
            let in_file = |b: &Baseline| b.0.get(file).copied().unwrap_or(0);
            let (count, entry) = (in_file(now), in_file(self));
            compared.within += count.min(entry);
            let differs = Differs { file: file.clone(), count, entry };
            match count.cmp(&entry) {
                std::cmp::Ordering::Greater => compared.over.push(differs),
                std::cmp::Ordering::Less => compared.under.push(differs),
                std::cmp::Ordering::Equal => {}
            }
        }
        compared.under.sort_by(|a, b| a.file.cmp(&b.file));
        compared
    }
}

impl Compared {
    /// Whether `finding` fails the check: which of a file's findings is the new one can't be told from a count, so all in
    /// a file over its entry do. The baseline accepts no other rule's.
    pub(crate) fn fails(&self, root: &Path, finding: &Finding) -> bool {
        let file = under(root, &finding.file);
        finding.rule != UNTRANSLATED_TEXT || self.over.binary_search_by(|d| d.file.cmp(&file)).is_ok()
    }
}

/// `file` from `root`, written alike on every system.
fn under(root: &Path, file: &Path) -> String {
    let path = file.strip_prefix(root).unwrap_or(file);
    path.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn baseline(counts: &[(&str, usize)]) -> Baseline {
        Baseline(counts.iter().map(|(file, count)| ((*file).to_string(), *count)).collect())
    }

    fn finding(rule: &'static str, file: &str) -> Finding {
        Finding { rule, file: file.into(), line: 1, column: 1, message: String::new() }
    }

    #[test]
    fn what_is_written_is_read_again() {
        let b = baseline(&[("src/b.rs", 2), ("src/a \"quoted\"\\\n.rs", 1)]);
        assert_eq!(b.json(), "{\n  \"src/a \\\"quoted\\\"\\\\\\u000a.rs\": 1,\n  \"src/b.rs\": 2\n}\n");
        assert_eq!(Baseline::parse(&b.json()), Ok(b));
        assert_eq!(Baseline::parse(&Baseline::default().json()), Ok(Baseline::default()));
    }

    #[test]
    fn only_untranslated_text_is_counted_by_its_path_under_the_root() {
        let found = [
            finding(UNTRANSLATED_TEXT, "./app/src/a.rs"),
            finding(crate::shapes::HAND_PLURAL, "./app/src/a.rs"),
            finding(UNTRANSLATED_TEXT, "./app/src/a.rs"),
        ];
        assert_eq!(Baseline::of(Path::new("./app/"), &found), baseline(&[("src/a.rs", 2)]));
    }

    #[test]
    fn a_file_is_over_under_or_as_its_entry() {
        let stored = baseline(&[("a", 1), ("b", 2), ("gone", 3), ("same", 4)]);
        let compared = stored.compare(&baseline(&[("a", 2), ("b", 1), ("new", 1), ("same", 4)]));
        let differs = |file: &str, count, entry| Differs { file: file.into(), count, entry };
        assert_eq!(compared.over, [differs("a", 2, 1), differs("new", 1, 0)]);
        assert_eq!(compared.under, [differs("b", 1, 2), differs("gone", 0, 3)]);
        assert_eq!(compared.within, 1 + 1 + 4);
        let root = Path::new("app");
        assert!(compared.fails(root, &finding(UNTRANSLATED_TEXT, "app/new")));
        assert!(!compared.fails(root, &finding(UNTRANSLATED_TEXT, "app/same")));
        assert!(compared.fails(root, &finding(crate::shapes::HAND_PLURAL, "app/same")));
    }

    #[test]
    fn a_mistake_is_an_error_at_its_place() {
        for (text, why) in [
            ("[]", "1:1: isn't a JSON object"),
            ("{\"a\": 1,\n}", "2:1: expected"),
            ("{\n \"a\": -1}", "2:2: \"a\" needs a count"),
            ("{\"a\": 1.5}", "1:2: \"a\" needs a count"),
            ("{\"a\": \"1\"}", "1:2: \"a\" needs a count"),
            ("{\"a\": 99999999999999999999999}", "1:2: \"a\" needs a count"),
            ("{\"a\": 1,\n\"a\": 2}", "2:1: \"a\" is there twice"),
        ] {
            assert!(Baseline::parse(text).is_err_and(|e| e.starts_with(why)), "{text}: {:?}", Baseline::parse(text));
        }
    }
}
