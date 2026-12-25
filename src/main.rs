//! Finds translation mistakes in Rune views from their source, without building the app.

mod baseline;
mod catalogs;
mod change;
mod comments;
mod config;
mod files;
mod helpers;
mod json;
mod lookups;
mod macros;
mod methods;
mod roles;
mod rules;
mod shapes;
mod strings;

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use rune_a11y_lint::Tree;

use crate::baseline::{Baseline, Compared};
use crate::change::{Change, Site};
use crate::config::Words;
use crate::files::Excluded;
use crate::roles::Role;
use crate::rules::Finding;
use crate::strings::Listing;

/// At least one finding.
const FOUND: u8 = 1;
/// No answer: nothing was checked.
const NO_ANSWER: u8 = 2;

/// Finds text written, joined or formatted in the code of a Rune app instead of with its catalogs, where it is given to
/// `text`, `.label()`, `.help()`, `.placeholder()` and `.description()`, or to the builders a `--config` file names, and
/// mistakes in its `rune-i18n` catalogs, without building it.
#[derive(Parser)]
#[command(name = "rune-i18n-lint", version)]
struct Cli {
    /// The directory of the app's source, or one file
    root: PathBuf,
    /// List the string literals given to text builders instead of checking them
    #[arg(long, conflicts_with = "not_read")]
    strings: bool,
    /// List what isn't read instead of checking: the arguments of text builders that aren't only string literals, and
    /// the literals given to code that isn't followed
    #[arg(long)]
    not_read: bool,
    /// Report only what the change since REV adds, reading only the files it touches: the working tree, new files
    /// included, compared with the last commit that REV and HEAD share
    #[arg(long, value_name = "REV", conflicts_with_all = ["strings", "not_read"])]
    base: Option<String>,
    /// A TOML file that names the text builders, instead of Rune's: `builders = ["text"]`, `methods = ["label"]`, and the
    /// lookups of the app's own catalog: `lookups = [{ method = "text", key = 0, from = "k::*" }]`. `baseline = "FILE"` is
    /// --baseline, from the directory of this file. `exclude = ["src/gallery/**"]` leaves files under ROOT out
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
    /// Accept the old untranslated texts that FILE counts for each file: fail only for a file with more of them than its
    /// entry. The other rules fail as without it
    #[arg(long, value_name = "FILE", conflicts_with_all = ["strings", "not_read", "base", "write_baseline"])]
    baseline: Option<PathBuf>,
    /// Fail too for a file with fewer untranslated texts than its entry in the baseline
    #[arg(long, conflicts_with_all = ["strings", "not_read", "base", "write_baseline"])]
    strict_baseline: bool,
    /// Write the baseline of the code as it is to FILE, instead of reporting findings
    #[arg(long, value_name = "FILE", conflicts_with_all = ["strings", "not_read", "base"])]
    write_baseline: Option<PathBuf>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.config.as_deref().map_or_else(|| Ok(Words::default()), Words::read).and_then(|words| run(&cli, &words)) {
        Ok(code) => code,
        Err(why) => {
            eprintln!("{why}\nrune-i18n-lint: nothing was checked");
            ExitCode::from(NO_ANSWER)
        }
    }
}

/// Checks or lists what the command line asks for. An error is why there is no answer.
fn run(cli: &Cli, words: &Words) -> Result<ExitCode, String> {
    if let Some(rev) = &cli.base {
        return added(cli, words, rev);
    }
    let stored = stored(cli, words)?;
    let mut excluded = Excluded::by(if cli.root.is_file() { &[] } else { &words.exclude });
    let tree = excluded.read(&cli.root, &words.names())?;
    let listing = strings::list(&tree, words, true);
    if listing.calls == 0 {
        let but = if excluded.files == 0 { String::new() } else { format!("; {} are excluded", excluded.files) };
        return Err(format!("{}: no text builder outside tests in {} files{but}", cli.root.display(), tree.files.len()));
    }
    let checked = if cli.strings || cli.not_read { None } else { Some(check(cli, &tree, &listing, &mut excluded)?) };
    if let (Some(path), Some(checked)) = (&cli.write_baseline, &checked) {
        let code = write_baseline(&cli.root, path, &tree, checked)?;
        left_out(cli, words, excluded.files);
        return Ok(code);
    }
    let compared = checked.as_ref().zip(stored).map(|(c, (path, stored))| (path, stored.compare(&Baseline::of(&cli.root, &c.findings))));
    let fails = |f: &&Finding| compared.as_ref().is_none_or(|(_, c)| c.fails(&cli.root, f));
    let out = match &checked {
        Some(checked) => findings(checked.findings.iter().filter(fails)),
        None if cli.not_read => not_read(&tree, &listing),
        None => literals(&tree, &listing),
    };
    if !print(&out) {
        return Ok(ExitCode::from(NO_ANSWER));
    }
    unread(&tree);
    if let Some(checked) = &checked {
        summary(&tree, words, &listing, checked, false);
        left_out(cli, words, excluded.files);
        let lower = compared.is_some_and(|(path, compared)| {
            beside(path, &compared, checked.findings.len());
            cli.strict_baseline && !compared.under.is_empty()
        });
        return Ok(if out.is_empty() && !lower { ExitCode::SUCCESS } else { ExitCode::from(FOUND) });
    }
    eprintln!(
        "{} string literals from {} text builder calls in {} files; {} arguments not read, {} of them in part; \
         {} literals in test code not listed; {} macros not read",
        listing.literals.len(),
        listing.calls,
        tree.files.len(),
        listing.not_read.len(),
        partly(&listing),
        listing.in_tests,
        tree.unread.len(),
    );
    looked_up(words, &listing);
    left_out(cli, words, excluded.files);
    Ok(ExitCode::SUCCESS)
}

/// The baseline to compare with, and its file: `--baseline`'s, or the `--config` file's. None when nothing is compared.
fn stored<'c>(cli: &'c Cli, words: &'c Words) -> Result<Option<(&'c Path, Baseline)>, String> {
    if cli.strings || cli.not_read {
        return Ok(None);
    }
    let path = cli.baseline.as_deref().or(words.baseline.as_deref()).filter(|_| cli.write_baseline.is_none());
    if cli.strict_baseline && path.is_none() {
        return Err("--strict-baseline: no baseline: name one with --baseline FILE, or with `baseline` in the --config file".into());
    }
    if (path.is_some() || cli.write_baseline.is_some()) && cli.root.is_file() {
        return Err(format!("{}: a baseline has the paths under a directory, and this is one file", cli.root.display()));
    }
    path.map(|path| Baseline::read(path).map(|b| (path, b))).transpose()
}

/// `--write-baseline`: stores how many untranslated texts each file has.
fn write_baseline(root: &Path, path: &Path, tree: &Tree, checked: &AllChecked) -> Result<ExitCode, String> {
    let now = Baseline::of(root, &checked.findings);
    std::fs::write(path, now.json()).map_err(|e| format!("{}: {e}", path.display()))?;
    unread(tree);
    eprintln!("{}: {} {} findings in {} files", path.display(), now.findings(), rules::UNTRANSLATED_TEXT, now.files());
    let others = checked.findings.len() - now.findings();
    if others > 0 {
        eprintln!("{others} findings of other rules aren't in it: a baseline doesn't accept them");
    }
    Ok(ExitCode::SUCCESS)
}

/// Says which files aren't as the baseline has them, and how many of the `all` findings are new.
fn beside(path: &Path, compared: &Compared, all: usize) {
    for d in &compared.over {
        eprintln!("{}: {} over the baseline of {}", d.file, d.count, d.entry);
    }
    for d in &compared.under {
        eprintln!("{}: {} under the baseline of {}: lower it", d.file, d.count, d.entry);
    }
    eprintln!("{}: {} findings within the baseline, {} new", path.display(), compared.within, all - compared.within);
}

/// `--base`: the findings in the files and catalogs the change touches that weren't there before it.
fn added(cli: &Cli, words: &Words, rev: &str) -> Result<ExitCode, String> {
    let change = Change::since(&cli.root, rev, "json", &words.exclude)?;
    let mut manifests = catalogs::touched(&change);
    let mut excluded = Excluded::by(if cli.root.is_file() { &[] } else { &words.exclude });
    excluded.take_from(&mut manifests, &cli.root);
    let excluded = excluded.files + change.excluded();
    // Not a pass by default: the diff was read, and git has Rust files there.
    if change.files() == 0 && manifests.is_empty() {
        let but = if excluded == 0 { "" } else { " that isn't excluded" };
        eprintln!("{}: no .rs file and no catalog there{but} changed since {}: nothing is added", cli.root.display(), change.base());
        left_out(cli, words, excluded);
        return Ok(ExitCode::SUCCESS);
    }
    let names = words.names();
    let tree = change.now(&names)?;
    let listing = strings::list(&tree, words, false);
    let mut text = rules::check(&tree, &listing);
    let all = text.findings.len();
    // Without a finding there is none to have been there before.
    if all > 0 {
        let was = change.was(&names)?;
        let was = rules::check(&was, &strings::list(&was, words, false)).findings;
        let what = |f: &Finding| format!("{}: {}", f.rule, f.message);
        let sites: Vec<Site> = text.findings.iter().map(|f| Site { what: what(f), file: f.file.clone(), line: f.line }).collect();
        let mut added = change.added(&was.iter().map(what).collect::<Vec<_>>(), &sites)?.into_iter();
        text.findings.retain(|_| added.next().unwrap_or(true));
    }
    let found = catalogs::read_all(&manifests, &catalogs::on_disk).map_err(|causes| causes.join("\n"))?;
    let mut catalogs = catalogs::check(&found.catalogs, None)?;
    let all = all + catalogs.findings.len();
    if !catalogs.findings.is_empty() {
        let as_of = |causes: Vec<String>| format!("{}\nas of {}, which --base compares with", causes.join("\n"), change.base());
        let was = catalogs::read_all(&manifests, &|path| change.text_before(path)).map_err(as_of)?;
        catalogs.keep_new(&catalogs::check(&was.catalogs, None)?);
    }
    let checked = AllChecked::of(text, catalogs, found);
    if !print(&findings(&checked.findings)) {
        return Ok(ExitCode::from(NO_ANSWER));
    }
    unread(&tree);
    let new = checked.findings.len();
    eprintln!("since {}, in the changed files and catalogs only; {} more findings there aren't new", change.base(), all - new);
    summary(&tree, words, &listing, &checked, true);
    left_out(cli, words, excluded);
    if !words.exclude.is_empty() && !cli.root.is_file() {
        eprintln!("not checked with --base: whether each glob of `exclude` matches a file, which needs all of them");
    }
    Ok(if new == 0 { ExitCode::SUCCESS } else { ExitCode::from(FOUND) })
}

/// Writes `out` to stdout. Says so when it couldn't be written.
fn print(out: &str) -> bool {
    // A reader that has seen enough (`| head`) closes the pipe: the exit code still answers. Any other failure, such as a
    // full disk, cuts the list short.
    let mut stdout = io::stdout().lock();
    if let Err(e) = stdout.write_all(out.as_bytes()).and_then(|()| stdout.flush())
        && e.kind() != io::ErrorKind::BrokenPipe
    {
        eprintln!("rune-i18n-lint: the list couldn't be written: {e}");
        return false;
    }
    true
}

/// Names each macro that may hold text and wasn't read.
fn unread(tree: &Tree) {
    for u in &tree.unread {
        eprintln!("{}: not read: the arguments of `{}!` aren't expressions", tree.show(&u.place), u.name);
    }
}

/// How many arguments the lookups of the `--config` file give, when it names any.
fn looked_up(words: &Words, listing: &Listing) {
    if !words.lookups.is_empty() {
        eprintln!("from a catalog: {} arguments, by the lookups that --config names", listing.from_catalog);
    }
}

/// How many files the globs of the `--config` file left out, when it has any.
fn left_out(cli: &Cli, words: &Words, files: usize) {
    if words.exclude.is_empty() {
        return;
    }
    if cli.root.is_file() {
        eprintln!("`exclude` leaves nothing out here: {} is one file", cli.root.display());
    } else {
        eprintln!("{files} files excluded, by the globs that --config names");
    }
}

/// How many arguments were read only in part.
fn partly(listing: &Listing) -> usize {
    listing.not_read.iter().filter(|n| n.why == strings::Why::Partly).count()
}

/// What every rule found.
struct AllChecked {
    /// Of the code and the catalogs, by file, line and column.
    findings: Vec<Finding>,
    text: rules::Checked,
    catalogs: catalogs::Checked,
    found: catalogs::Found,
}

impl AllChecked {
    fn of(mut text: rules::Checked, mut catalogs: catalogs::Checked, found: catalogs::Found) -> AllChecked {
        let mut findings = std::mem::take(&mut text.findings);
        findings.append(&mut catalogs.findings);
        rules::sort(&mut findings);
        AllChecked { findings, text, catalogs, found }
    }
}

/// Runs every rule, or says which files couldn't be read.
fn check(cli: &Cli, tree: &Tree, listing: &Listing, excluded: &mut Excluded<'_>) -> Result<AllChecked, String> {
    let found = catalogs::read(&cli.root, excluded).map_err(|causes| causes.join("\n"))?;
    let catalogs = catalogs::check(&found.catalogs, Some(tree))?;
    let mut text = rules::check(tree, listing);
    if let Some(config) = &cli.config {
        text.findings.append(&mut excluded.unmatched(config, &cli.root));
    }
    Ok(AllChecked::of(text, catalogs, found))
}

/// `src/ui.rs:12:20: untranslated-text: "Save" given to .label() is written in the code, not taken from a catalog`
fn findings<'f>(found: impl IntoIterator<Item = &'f Finding>) -> String {
    let mut out = String::new();
    for f in found {
        out.push_str(&format!("{}:{}:{}: {}: {}\n", f.file.display(), f.line, f.column, f.rule, f.message));
    }
    out
}

/// What was found, what wasn't checked and what wasn't read, each counted.
fn summary(tree: &Tree, words: &Words, listing: &Listing, checked: &AllChecked, base: bool) {
    let partly = partly(listing);
    let count = |role: fn(&Role) -> bool| listing.literals.iter().filter(|l| role(&l.role)).count();
    eprintln!(
        "{} findings, {} silenced, among {} string literals from {} text builder calls in {} files\n\
         not checked: {} catalog keys, {} literals that decide which text, {} like an identifier, {} without a letter, \
         {} in test code\n\
         not read: {} literals given to code that isn't followed, {} arguments ({partly} of them in part), {} macros",
        checked.findings.len(),
        checked.text.silenced,
        listing.literals.len(),
        listing.calls,
        tree.files.len(),
        count(|r| *r == Role::Key),
        listing.deciding,
        checked.text.identifiers,
        checked.text.no_letter,
        listing.in_tests,
        count(|r| matches!(r, Role::NotFollowed(_))),
        listing.not_read.len(),
        tree.unread.len(),
    );
    looked_up(words, listing);
    for path in &checked.found.others {
        eprintln!("{}: not read: isn't a list of rune-i18n's languages", path.display());
    }
    let catalogs = &checked.catalogs;
    if base && checked.found.catalogs.is_empty() {
        eprintln!("no catalog changed: none was checked");
    } else if checked.found.catalogs.is_empty() {
        eprintln!("no catalog (`locales.json`) there: no key and no translation was checked");
    } else {
        eprintln!(
            "{} catalogs: {} keys in {} languages; placeholders not compared in {} messages with ICU arguments",
            checked.found.catalogs.len(),
            catalogs.keys,
            catalogs.languages,
            catalogs.icu,
        );
    }
    if base {
        eprintln!("not checked with --base: {}, which needs all the code", rules::UNUSED_KEY);
    }
}

/// `src/ui.rs:12:20: label: "Save"`, and ` in format!` for a literal in a macro.
fn literals(tree: &Tree, listing: &Listing) -> String {
    let mut out = String::new();
    for l in &listing.literals {
        out.push_str(&format!("{}: {}: {:?}", tree.show(&l.place), l.builder, l.value));
        if let Some(m) = &l.in_macro {
            out.push_str(&format!(" in {m}!"));
        }
        out.push('\n');
    }
    out
}

/// `src/ui.rs:12:20: label: SAVE: a variable or constant, whose value isn't followed`, and each literal given to code
/// that isn't followed, with what it was given to.
fn not_read(tree: &Tree, listing: &Listing) -> String {
    let mut lines = Vec::new();
    for l in &listing.literals {
        if let Role::NotFollowed(why) = &l.role {
            lines.push(((l.place.file, l.place.bytes.start), format!("{}: {}: {:?}: {why}\n", tree.show(&l.place), l.builder, l.value)));
        }
    }
    for n in &listing.not_read {
        let written = strings::on_one_line(tree.text(&n.place));
        lines.push(((n.place.file, n.place.bytes.start), format!("{}: {}: {written}: {}\n", tree.show(&n.place), n.builder, n.why.says())));
    }
    lines.sort_by_key(|(at, _)| *at);
    lines.into_iter().map(|(_, line)| line).collect()
}
