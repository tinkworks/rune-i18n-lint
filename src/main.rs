//! Finds translation mistakes in Rune views from their source, without building the app.

mod catalogs;
mod comments;
mod json;
mod roles;
mod rules;
mod shapes;
mod strings;

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use rune_a11y_lint::{Names, Tree, read};

use crate::roles::Role;
use crate::rules::Finding;
use crate::strings::Listing;

/// At least one finding.
const FOUND: u8 = 1;
/// No answer: nothing was checked.
const NO_ANSWER: u8 = 2;

/// Finds text written, joined or formatted in the code of a Rune app instead of with its catalogs, where it is given to
/// `text`, `.label()`, `.help()`, `.placeholder()` and `.description()`, and mistakes in its `rune-i18n` catalogs, without
/// building it.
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
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let tree = match read(&cli.root, &Names::default()) {
        Ok(tree) => tree,
        Err(why) => {
            eprintln!("{why}\nrune-i18n-lint: nothing was checked");
            return ExitCode::from(NO_ANSWER);
        }
    };
    let listing = strings::list(&tree);
    if listing.calls == 0 {
        eprintln!(
            "{}: no text builder outside tests in {} files\nrune-i18n-lint: nothing was checked",
            cli.root.display(),
            tree.files.len()
        );
        return ExitCode::from(NO_ANSWER);
    }
    let checked = if cli.strings || cli.not_read {
        None
    } else {
        match check(&cli.root, &tree, &listing) {
            Ok(checked) => Some(checked),
            Err(causes) => {
                eprintln!("{}\nrune-i18n-lint: nothing was checked", causes.join("\n"));
                return ExitCode::from(NO_ANSWER);
            }
        }
    };
    let out = match &checked {
        Some(checked) => findings(checked),
        None if cli.not_read => not_read(&tree, &listing),
        None => literals(&tree, &listing),
    };
    // A reader that has seen enough (`| head`) closes the pipe: the exit code still answers. Any other failure, such as a
    // full disk, cuts the list short.
    let mut stdout = io::stdout().lock();
    if let Err(e) = stdout.write_all(out.as_bytes()).and_then(|()| stdout.flush())
        && e.kind() != io::ErrorKind::BrokenPipe
    {
        eprintln!("rune-i18n-lint: the list couldn't be written: {e}");
        return ExitCode::from(NO_ANSWER);
    }
    for u in &tree.unread {
        eprintln!("{}: not read: the arguments of `{}!` aren't expressions", tree.show(&u.place), u.name);
    }
    let partly = listing.not_read.iter().filter(|n| n.why == strings::Why::Partly).count();
    if let Some(checked) = &checked {
        summary(&tree, &listing, checked, partly);
        return if checked.findings.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(FOUND) };
    }
    eprintln!(
        "{} string literals from {} text builder calls in {} files; {} arguments not read, {partly} of them in part; \
         {} literals in test code not listed; {} macros not read",
        listing.literals.len(),
        listing.calls,
        tree.files.len(),
        listing.not_read.len(),
        listing.in_tests,
        tree.unread.len(),
    );
    ExitCode::SUCCESS
}

/// What every rule found.
struct AllChecked {
    /// Of the code and the catalogs, by file, line and column.
    findings: Vec<Finding>,
    text: rules::Checked,
    catalogs: catalogs::Checked,
    found: catalogs::Found,
}

/// Runs every rule, or says which files couldn't be read.
fn check(root: &Path, tree: &Tree, listing: &Listing) -> Result<AllChecked, Vec<String>> {
    let found = catalogs::read(root)?;
    let mut catalogs = catalogs::check(&found.catalogs, tree).map_err(|why| vec![why])?;
    let mut text = rules::check(tree, listing);
    let mut findings = std::mem::take(&mut text.findings);
    findings.append(&mut catalogs.findings);
    rules::sort(&mut findings);
    Ok(AllChecked { findings, text, catalogs, found })
}

/// `src/ui.rs:12:20: untranslated-text: "Save" given to .label() is written in the code, not taken from a catalog`
fn findings(checked: &AllChecked) -> String {
    let mut out = String::new();
    for f in &checked.findings {
        out.push_str(&format!("{}:{}:{}: {}: {}\n", f.file.display(), f.line, f.column, f.rule, f.message));
    }
    out
}

/// What was found, what wasn't checked and what wasn't read, each counted.
fn summary(tree: &Tree, listing: &Listing, checked: &AllChecked, partly: usize) {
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
    for path in &checked.found.others {
        eprintln!("{}: not read: isn't a list of rune-i18n's languages", path.display());
    }
    let catalogs = &checked.catalogs;
    if checked.found.catalogs.is_empty() {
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
        let written: String = tree.text(&n.place).split_whitespace().collect::<Vec<_>>().join(" ");
        let written = match written.char_indices().nth(60) {
            Some((at, _)) => format!("{}...", &written[..at]),
            None => written,
        };
        lines.push(((n.place.file, n.place.bytes.start), format!("{}: {}: {written}: {}\n", tree.show(&n.place), n.builder, n.why.says())));
    }
    lines.sort_by_key(|(at, _)| *at);
    lines.into_iter().map(|(_, line)| line).collect()
}
