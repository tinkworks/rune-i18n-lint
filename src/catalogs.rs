//! The catalogs of `rune-i18n` under the root, and the rules on them: `placeholder-mismatch`, `missing-key` and
//! `unused-key`. They are read as Rune's `codegen` reads them: `locales.json` lists the layers and the languages, the
//! first of which is the source; `<layer>/<id>.json` is a flat object of key to message, and a later layer replaces an
//! earlier one's message. Whether a message is valid ICU is `codegen`'s to say, and isn't checked here.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use proc_macro2::{TokenStream, TokenTree};
use rune_a11y_lint::Tree;

use crate::change::Change;
use crate::json::{self, Json};
use crate::rules::{Finding, MISSING_KEY, PLACEHOLDER_MISMATCH, UNUSED_KEY};

/// The file that makes a directory a catalog.
const MANIFEST: &str = "locales.json";
/// The CLDR categories a plural key ends in.
const CATEGORIES: &[&str] = &["zero", "one", "two", "few", "many", "other"];
/// The argument Rune gives every plural.
const COUNT: &str = "count";

/// What stands between the words of a key.
const SEPARATORS: [char; 4] = ['.', '_', '-', '/'];

/// What [`read`] found under a root.
#[derive(Debug, Default)]
pub(crate) struct Found {
    pub(crate) catalogs: Vec<Catalog>,
    /// Files named `locales.json` that aren't Rune's.
    pub(crate) others: Vec<PathBuf>,
}

#[derive(Debug)]
pub(crate) struct Catalog {
    /// Its `locales.json`.
    manifest: PathBuf,
    source: Locale,
    /// Every language but the source.
    rest: Vec<Locale>,
}

#[derive(Debug)]
struct Locale {
    id: String,
    /// Its BCP 47 tag, in lower case with `-`.
    tag: String,
    messages: BTreeMap<String, Message>,
}

#[derive(Debug)]
struct Message {
    text: String,
    file: PathBuf,
    line: usize,
    column: usize,
}

/// What [`check`] found, and what it counted.
#[derive(Debug, Default)]
pub(crate) struct Checked {
    pub(crate) findings: Vec<Finding>,
    /// For each finding, what is wrong, one by one: `"inbox.empty" has no message in de, fr` is two.
    facts: Vec<Vec<String>>,
    /// Keys of the source languages.
    pub(crate) keys: usize,
    /// Languages of all catalogs, the source ones too.
    pub(crate) languages: usize,
    /// Messages whose placeholders weren't compared, because they or their source have ICU arguments.
    pub(crate) icu: usize,
}

/// Every catalog under `root`, in the order of their paths. All or nothing: each cause names a file. A root that is a
/// file has none.
pub(crate) fn read(root: &Path) -> Result<Found, Vec<String>> {
    let (mut manifests, mut causes) = (Vec::new(), Vec::new());
    if root.is_dir() {
        list(root, false, &mut manifests, &mut causes);
    }
    manifests.sort();
    if !causes.is_empty() {
        return Err(causes);
    }
    read_all(&manifests, &on_disk)
}

/// The text of a file, or `None` when there is none.
type Load<'l> = &'l dyn Fn(&Path) -> Result<Option<String>, String>;

pub(crate) fn on_disk(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// The manifest of each catalog that has a file `change` touches, in the order of their paths. It may be there on one
/// side only.
pub(crate) fn touched(change: &Change) -> Vec<PathBuf> {
    let files: BTreeSet<PathBuf> = change.others().collect();
    let around = files.iter().flat_map(|f| f.ancestors().skip(1).map(|dir| dir.join(MANIFEST)));
    let found: BTreeSet<PathBuf> = around.filter(|m| files.contains(m) || (change.holds(m) && m.is_file())).collect();
    found.into_iter().collect()
}

/// The catalogs of `manifests`, but those that aren't there, with each file's text from `load`.
pub(crate) fn read_all(manifests: &[PathBuf], load: Load<'_>) -> Result<Found, Vec<String>> {
    let mut found = Found::default();
    let mut causes = Vec::new();
    for path in manifests {
        let manifest = match json(path, load) {
            Ok(Some(manifest)) => manifest,
            Ok(None) => continue,
            Err(why) => {
                causes.push(why);
                continue;
            }
        };
        match catalog(path, &manifest, load) {
            Ok(Some(c)) => found.catalogs.push(c),
            Ok(None) => found.others.push(path.clone()),
            Err(why) => causes.push(why),
        }
    }
    if causes.is_empty() { Ok(found) } else { Err(causes) }
}

/// The manifests under `dir`, in the directories the reader looks in for Rust files.
fn list(dir: &Path, in_src: bool, found: &mut Vec<PathBuf>, causes: &mut Vec<String>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => return causes.push(format!("{}: {e}", dir.display())),
    };
    for entry in entries {
        let (path, kind) = match entry.and_then(|e| Ok((e.path(), e.file_type()?))) {
            Ok(found) => found,
            Err(e) => {
                causes.push(format!("{}: {e}", dir.display()));
                continue;
            }
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if kind.is_dir() {
            if !name.starts_with('.') && (in_src || !matches!(name.as_str(), "target" | "vendor" | "node_modules")) {
                list(&path, in_src || name == "src", found, causes);
            }
        } else if name == MANIFEST {
            found.push(path);
        }
    }
}

/// The catalog whose manifest is `path`, or `None` when that file isn't Rune's.
fn catalog(path: &Path, manifest: &Json, load: Load<'_>) -> Result<Option<Catalog>, String> {
    let Some(locales) = manifest.get("locales").and_then(Json::array) else { return Ok(None) };
    if locales.first().is_none_or(|l| l.get("id").is_none()) {
        return Ok(None);
    }
    let layers: Vec<&str> = manifest.get("layers").and_then(Json::array).into_iter().flatten().filter_map(Json::string).collect();
    let dir = path.parent().unwrap_or(Path::new(""));
    let mut read = Vec::new();
    for l in locales {
        let id = l.get("id").and_then(Json::string).filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        let id = id.ok_or_else(|| format!("{}: a locale needs an `id` of letters, digits, `-` or `_`", path.display()))?;
        let tag = normal(l.get("tag").and_then(Json::string).unwrap_or(id));
        let mut messages = BTreeMap::new();
        for layer in &layers {
            layer_messages(&dir.join(layer).join(format!("{id}.json")), &mut messages, load)?;
        }
        read.push(Locale { id: id.to_string(), tag, messages });
    }
    let source = read.remove(0);
    if source.messages.is_empty() {
        return Err(format!("{}: the source language `{}` has no message in any layer", path.display(), source.id));
    }
    Ok(Some(Catalog { manifest: path.to_path_buf(), source, rest: read }))
}

/// Puts the messages of one file over those of the layers before it. No file is no message.
fn layer_messages(path: &Path, messages: &mut BTreeMap<String, Message>, load: Load<'_>) -> Result<(), String> {
    let Some(json) = json(path, load)? else { return Ok(()) };
    let Json::Object(members) = json else { return Err(format!("{}: isn't a JSON object", path.display())) };
    // The last of two members with one name counts, also when it isn't a string and so is no message.
    let last: BTreeMap<String, (usize, usize, Json)> = members.into_iter().map(|(n, v)| (n.text, (n.line, n.column, v))).collect();
    for (key, (line, column, value)) in last {
        if let Json::String(text) = value {
            messages.insert(key, Message { text, file: path.to_path_buf(), line, column });
        }
    }
    Ok(())
}

/// The JSON in `path`, or `None` when there is no such file.
fn json(path: &Path, load: Load<'_>) -> Result<Option<Json>, String> {
    let Some(text) = load(path)? else { return Ok(None) };
    json::parse(&text).map(Some).map_err(|why| format!("{}:{why}", path.display()))
}

fn normal(tag: &str) -> String {
    tag.trim().split(['-', '_']).filter(|s| !s.is_empty()).map(str::to_ascii_lowercase).collect::<Vec<_>>().join("-")
}

/// Every finding in `catalogs`, whose keys the code of `tree` uses. Without a tree, `unused-key` isn't checked.
pub(crate) fn check(catalogs: &[Catalog], tree: Option<&Tree>) -> Result<Checked, String> {
    let mut checked = Checked::default();
    if catalogs.is_empty() {
        return Ok(checked);
    }
    let named = tree.map(Named::of).transpose()?;
    for c in catalogs {
        checked.keys += c.source.messages.len();
        checked.languages += 1 + c.rest.len();
        c.placeholders(&mut checked);
        c.missing(&mut checked);
        if let Some(named) = &named {
            c.unused(named, &mut checked);
        }
    }
    Ok(checked)
}

impl Checked {
    /// Keeps only the findings that say something is wrong that `was` doesn't say.
    pub(crate) fn keep_new(&mut self, was: &Checked) {
        let old: HashSet<&String> = was.facts.iter().flatten().collect();
        let mut new = self.facts.iter().map(|facts| facts.iter().any(|f| !old.contains(f)));
        self.findings.retain(|_| new.next().unwrap_or(true));
        self.facts.retain(|facts| facts.iter().any(|f| !old.contains(f)));
    }
}

impl Catalog {
    /// Adds a finding at `m`, about `key`. `wrong` is each thing that is wrong with it.
    fn add(&self, checked: &mut Checked, m: &Message, rule: &'static str, key: &str, wrong: Vec<String>, message: String) {
        let fact = |w: String| format!("{}: {rule}: {key:?}: {w}", self.manifest.display());
        checked.facts.push(wrong.into_iter().map(fact).collect());
        checked.findings.push(Finding { rule, file: m.file.clone(), line: m.line, column: m.column, message });
    }

    /// The base and category of `key` when it is a form of a plural: the source has `base.one` and `base.other`.
    fn plural<'k>(&self, key: &'k str) -> Option<(&'k str, &'k str)> {
        let (base, category) = key.rsplit_once('.')?;
        let has = |form: &str| self.source.messages.contains_key(&format!("{base}.{form}"));
        (CATEGORIES.contains(&category) && has("one") && has("other")).then_some((base, category))
    }

    fn placeholders(&self, checked: &mut Checked) {
        for locale in &self.rest {
            for (key, m) in &locale.messages {
                let plural = self.plural(key);
                // Another language has other plural forms: one the source lacks is compared with its `other`.
                let source = self.source.messages.get(key);
                let other = || plural.and_then(|(base, _)| self.source.messages.get(&format!("{base}.other")));
                let Some(source) = source.or_else(other) else { continue };
                if icu(&m.text) || icu(&source.text) {
                    checked.icu += 1;
                    continue;
                }
                let (here, there) = (placeholders(&m.text), placeholders(&source.text));
                let mut known = there.clone();
                if let Some((base, _)) = plural {
                    known.insert(COUNT);
                    let forms = CATEGORIES.iter().filter_map(|c| self.source.messages.get(&format!("{base}.{c}")));
                    known.extend(forms.flat_map(|m| placeholders(&m.text)));
                }
                // "One message" needs no count.
                let optional = |name: &str| name == COUNT && plural.is_some_and(|(_, category)| category != "other");
                let extra: Vec<&str> = here.difference(&known).copied().collect();
                let lacking: Vec<&str> = there.difference(&here).copied().filter(|n| !optional(n)).collect();
                let mut why = Vec::new();
                if !extra.is_empty() {
                    why.push(format!("has {}, which {} doesn't", braced(&extra), self.source.id));
                }
                if !lacking.is_empty() {
                    why.push(format!("lacks {}, which {} has", braced(&lacking), self.source.id));
                }
                if !why.is_empty() {
                    let has = extra.iter().map(|n| format!("{} has {n}", locale.id));
                    let wrong = has.chain(lacking.iter().map(|n| format!("{} lacks {n}", locale.id))).collect();
                    let message = format!("{key:?} in {} {}", locale.id, why.join(", and "));
                    self.add(checked, m, PLACEHOLDER_MISMATCH, key, wrong, message);
                }
            }
        }
    }

    fn missing(&self, checked: &mut Checked) {
        for (key, m) in &self.source.messages {
            // `other` stands in for each other form, and which of those a language has differs.
            if self.plural(key).is_some_and(|(_, category)| category != "other") {
                continue;
            }
            let lack: Vec<&str> = self.rest.iter().filter(|l| !self.gives(l, key)).map(|l| l.id.as_str()).collect();
            if !lack.is_empty() {
                let wrong = lack.iter().map(|id| format!("none in {id}")).collect();
                self.add(checked, m, MISSING_KEY, key, wrong, format!("{key:?} has no message in {}", lack.join(", ")));
            }
        }
        for locale in &self.rest {
            for (key, m) in &locale.messages {
                if !self.source.messages.contains_key(key) && self.plural(key).is_none() {
                    let source = &self.source.id;
                    let message = format!("{key:?} has a message in {} and none in {source}, the source: no code can use it", locale.id);
                    self.add(checked, m, MISSING_KEY, key, vec![format!("only in {}", locale.id)], message);
                }
            }
        }
    }

    /// Whether `locale` has a message for `key`, or the language it is a variant of does: Rune shows `de`'s in `de-AT`.
    fn gives(&self, locale: &Locale, key: &str) -> bool {
        let mut tag = locale.tag.as_str();
        let mut found = locale.messages.contains_key(key);
        while let Some((parent, _)) = tag.rsplit_once('-').filter(|_| !found) {
            tag = parent;
            found = std::iter::once(&self.source).chain(&self.rest).find(|l| l.tag == tag).is_some_and(|l| l.messages.contains_key(key));
        }
        found
    }

    fn unused(&self, named: &Named, checked: &mut Checked) {
        for (key, m) in &self.source.messages {
            let used = match self.plural(key) {
                // The forms of a plural are one message to the code. Said once, at `other`.
                Some((_, category)) if category != "other" => continue,
                Some((base, _)) => named.has(base) || CATEGORIES.iter().any(|c| named.has(&format!("{base}.{c}"))),
                None => named.has(key),
            };
            if !used {
                let key = self.plural(key).map_or(key.as_str(), |(base, _)| base);
                self.add(checked, m, UNUSED_KEY, key, vec!["unused".into()], format!("no string in the code names {key:?}"));
            }
        }
    }
}

/// `{{count}}, {{name}}`.
fn braced(names: &[&str]) -> String {
    names.iter().map(|n| format!("{{{{{n}}}}}")).collect::<Vec<_>>().join(", ")
}

/// The name in each `{{ name }}` of `text`, found as Rune's `template` finds them.
fn placeholders(text: &str) -> BTreeSet<&str> {
    let mut names = BTreeSet::new();
    let mut rest = text;
    while let Some((_, inner)) = rest.split_once("{{") {
        let Some((name, after)) = inner.split_once('}') else { break };
        rest = match after.strip_prefix('}') {
            Some(after) if !name.is_empty() => {
                names.insert(name.trim());
                after
            }
            // One brace further: the second of these two may begin a `{{`.
            _ => &rest[rest.len() - inner.len() - 1..],
        };
    }
    names
}

/// Whether `text` has an ICU argument with a type, `{count, plural, …}`. In its branches `{{name}}` may be an ICU
/// `{name}` in the braces of the branch.
fn icu(text: &str) -> bool {
    text.split('{').skip(1).any(|after| {
        let name = after.split([',', '}']).next().unwrap_or_default();
        !name.trim().is_empty() && after[name.len()..].starts_with(',')
    })
}

/// The string literals of the code, tests and macros too. An app gives a key to a macro of its own as often as to
/// `Key::named`, so every literal that is a key counts as a use of it.
#[derive(Debug, Default)]
struct Named(HashSet<String>);

impl Named {
    fn of(tree: &Tree) -> Result<Named, String> {
        let mut named = Named::default();
        for file in &tree.files {
            // A script's first line isn't Rust; `#![...]` is.
            let script = file.text.starts_with("#!") && !file.text[2..].trim_start().starts_with('[');
            let text = if script { file.text.split_once('\n').map_or("", |(_, rest)| rest) } else { &file.text };
            let tokens: TokenStream = text.parse().map_err(|e| format!("{}: {e}", file.path.display()))?;
            let mut open = vec![tokens];
            while let Some(tokens) = open.pop() {
                for t in tokens {
                    match t {
                        TokenTree::Group(g) => open.push(g.stream()),
                        TokenTree::Literal(l) => named.add(&l.to_string()),
                        _ => {}
                    }
                }
            }
        }
        Ok(named)
    }

    /// Adds a literal as written. Of `"status.{}"` only what is before the brace is known.
    fn add(&mut self, written: &str) {
        if written.contains('"')
            && let Ok(s) = syn::parse_str::<syn::LitStr>(written)
        {
            let value = s.value();
            if let Some((before, _)) = value.split_once('{').filter(|(before, _)| before.ends_with(SEPARATORS)) {
                self.0.insert(before.to_string());
            }
            self.0.insert(value);
        }
    }

    /// Whether a literal is `key`, or is its beginning up to a separator, which the code puts the rest behind:
    /// `format!("status.{state}")`.
    fn has(&self, key: &str) -> bool {
        self.0.contains(key) || key.match_indices(SEPARATORS).any(|(at, _)| at > 0 && self.0.contains(&key[..=at]))
    }
}

#[cfg(test)]
mod tests {
    use rune_a11y_lint::{Names, read_files};

    use super::*;

    /// A language from `(key, message)` pairs, each on a line of its own in `<id>.json`.
    fn locale(id: &str, messages: &[(&str, &str)]) -> Locale {
        let messages = messages.iter().enumerate().map(|(i, (key, text))| {
            (key.to_string(), Message { text: text.to_string(), file: PathBuf::from(format!("{id}.json")), line: i + 1, column: 1 })
        });
        Locale { id: id.into(), tag: normal(id), messages: messages.collect() }
    }

    fn checked(source: Locale, rest: Vec<Locale>, code: &str) -> Checked {
        let tree = read_files(vec![(PathBuf::from("src/lib.rs"), code.to_string())], &Names::default()).expect("it parses");
        check(&[Catalog { manifest: "locales.json".into(), source, rest }], Some(&tree)).expect("it is Rust")
    }

    /// One of two missing messages added: the finding has other words, and nothing new is wrong.
    #[test]
    fn a_finding_that_got_smaller_is_not_new() {
        let catalog = |de: &[(&str, &str)], fr: &[(&str, &str)]| {
            let source = locale("en", &[("a", "{{n}} {{m}}"), ("b", "B")]);
            checked(source, vec![locale("de", de), locale("fr", fr)], "")
        };
        let was = catalog(&[("a", "x")], &[("a", "{{n}} {{m}}")]);
        let new = |mut now: Checked| {
            now.keep_new(&was);
            assert_eq!(now.findings.len(), now.facts.len());
            now.findings.into_iter().map(|f| f.message).collect::<Vec<_>>()
        };
        assert_eq!(new(catalog(&[("a", "{{n}}"), ("b", "B")], &[("a", "{{n}} {{m}}")])), Vec::<String>::new());
        assert_eq!(new(catalog(&[("a", "x"), ("b", "B")], &[("b", "B")])), ["\"a\" has no message in fr"]);
        assert_eq!(new(catalog(&[("a", "{{o}}")], &[("a", "{{n}} {{m}}")])).len(), 1);
    }

    /// The findings of one rule, `file:line message`.
    fn of(rule: &str, c: &Checked) -> Vec<String> {
        c.findings.iter().filter(|f| f.rule == rule).map(|f| format!("{}:{} {}", f.file.display(), f.line, f.message)).collect()
    }

    #[test]
    fn placeholders_are_found_as_rune_finds_them() {
        let found = |text| placeholders(text).into_iter().collect::<Vec<_>>();
        assert_eq!(found("{{b}} and {{ a }}, {{b}}"), ["a", "b"]);
        assert_eq!(found("{a} {{{b}} {{c} {{d}}"), ["d", "{b"]);
        assert_eq!(found("{{}} {{"), Vec::<&str>::new());
        assert_eq!(found("{{é}}{{}}{{x}}"), ["x", "é"]);
    }

    #[test]
    fn an_icu_argument_has_a_type() {
        assert!(icu("{count, plural, one {{name}} other {#}}") && icu("Hi {{ n , select, other {x}}"));
        assert!(!icu("{name}, {{count}}, and {}, {") && !icu("a, b"));
    }

    #[test]
    fn a_placeholder_must_be_in_both() {
        let en = locale("en", &[("a", "{{n}} of {{all}}"), ("b", "Hi {{name}}"), ("c", "{{x}}"), ("d", "{n, plural, other {{{x}}}}")]);
        let de = locale("de", &[("a", "{{all}}, {{ n }}"), ("b", "Hallo {{sender}}"), ("c", "x"), ("d", "{{y}}")]);
        let c = checked(en, vec![de], "");
        assert_eq!(
            of(PLACEHOLDER_MISMATCH, &c),
            [
                "de.json:2 \"b\" in de has {{sender}}, which en doesn't, and lacks {{name}}, which en has",
                "de.json:3 \"c\" in de lacks {{x}}, which en has",
            ]
        );
        assert_eq!(c.icu, 1);
    }

    #[test]
    fn a_form_of_a_plural_may_leave_the_count_out_or_put_it_in() {
        let en = locale("en", &[("n.one", "One in {{box}}"), ("n.other", "{{count}} in {{box}}")]);
        let ar = locale("ar", &[("n.two", "2 {{box}}"), ("n.one", "{{count}} {{box}}"), ("n.few", "{{count}}"), ("n.other", "{{box}}")]);
        assert_eq!(
            of(PLACEHOLDER_MISMATCH, &checked(en, vec![ar], "")),
            ["ar.json:3 \"n.few\" in ar lacks {{box}}, which en has", "ar.json:4 \"n.other\" in ar lacks {{count}}, which en has"]
        );
    }

    #[test]
    fn a_key_a_language_lacks_is_one_finding_at_the_source() {
        let en = locale("en", &[("a", "A"), ("b", "B")]);
        let c = checked(en, vec![locale("de", &[("a", "A")]), locale("fr", &[]), locale("ja", &[("a", "A"), ("b", "B")])], "");
        assert_eq!(of(MISSING_KEY, &c), ["en.json:1 \"a\" has no message in fr", "en.json:2 \"b\" has no message in de, fr"]);
    }

    /// Rune shows `de`'s message in `de-AT`, and `en`'s in `en-GB`, which is no fallback to another language.
    #[test]
    fn a_variant_lacks_only_what_its_language_lacks() {
        let en = locale("en", &[("a", "A"), ("b", "B")]);
        let rest = vec![locale("en-GB", &[]), locale("de", &[("a", "A")]), locale("de_AT", &[]), locale("zh-Hant-HK", &[("a", "A")])];
        assert_eq!(of(MISSING_KEY, &checked(en, rest, "")), ["en.json:2 \"b\" has no message in de, de_AT, zh-Hant-HK"]);
    }

    #[test]
    fn of_a_plural_only_other_must_be_there() {
        let en = locale("en", &[("n.one", "1"), ("n.other", "{{count}}"), ("x.other", "Else")]);
        let ja = locale("ja", &[("n.other", "{{count}}"), ("x.other", "E")]);
        let ru = locale("ru", &[("n.one", "1"), ("n.few", "{{count}}"), ("x.other", "E"), ("x.few", "E")]);
        assert_eq!(
            of(MISSING_KEY, &checked(en, vec![ja, ru], "")),
            [
                "en.json:2 \"n.other\" has no message in ru",
                "ru.json:4 \"x.few\" has a message in ru and none in en, the source: no code can use it"
            ]
        );
    }

    #[test]
    fn a_key_is_used_where_a_string_names_it() {
        let en = || {
            locale(
                "en",
                &[
                    ("a.b", ""),
                    ("in.macro", ""),
                    ("status.on", ""),
                    ("n.one", ""),
                    ("n.other", ""),
                    ("m.one", ""),
                    ("m.other", ""),
                    ("gone", ""),
                ],
            )
        };
        let code = concat!(
            "//! \"gone\" in a comment\n/// gone\n",
            "fn v() { Key::named(KEYS, \"a.b\"); x(t!(r#\"in.macro\"#)); find(&format!(\"status.{s}\")); PluralKey::named(PLURALS, \"n\"); }",
        );
        assert_eq!(
            of(UNUSED_KEY, &checked(en(), vec![], code)),
            ["en.json:8 no string in the code names \"gone\"", "en.json:7 no string in the code names \"m\""]
        );
        assert_eq!(of(UNUSED_KEY, &checked(en(), vec![], "#!/usr/bin/env cargo\nfn v() { t(\"gone{}\") }")).len(), 6);
    }
}
