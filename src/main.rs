//! Finds translation mistakes in Rune views from their source, without building the app.

mod comments;
mod roles;
mod rules;
mod shapes;
mod strings;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use rune_a11y_lint::{Names, Tree, read};

use crate::roles::Role;
use crate::rules::Checked;
use crate::strings::Listing;

/// At least one finding.
const FOUND: u8 = 1;
/// No answer: nothing was checked.
const NO_ANSWER: u8 = 2;

/// Finds text written, joined or formatted in the code of a Rune app instead of with its catalogs, where it is given to
/// `text`, `.label()`, `.help()`, `.placeholder()` and `.description()`, without building it.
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
    let checked = (!cli.strings && !cli.not_read).then(|| rules::check(&tree, &listing));
    let out = match &checked {
        Some(checked) => findings(&tree, checked),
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

/// `src/ui.rs:12:20: untranslated-text: "Save" given to .label() is written in the code, not taken from a catalog`
fn findings(tree: &Tree, checked: &Checked) -> String {
    let mut out = String::new();
    for f in &checked.findings {
        let path = tree.files.get(f.file).map_or_default(|f| f.path.display().to_string());
        out.push_str(&format!("{path}:{}:{}: {}: {}\n", f.line, f.column, f.rule, f.message));
    }
    out
}

/// What was found, what wasn't checked and what wasn't read, each counted.
fn summary(tree: &Tree, listing: &Listing, checked: &Checked, partly: usize) {
    let count = |role: fn(&Role) -> bool| listing.literals.iter().filter(|l| role(&l.role)).count();
    eprintln!(
        "{} findings, {} silenced, among {} string literals from {} text builder calls in {} files\n\
         not checked: {} catalog keys, {} literals that decide which text, {} like an identifier, {} without a letter, \
         {} in test code\n\
         not read: {} literals given to code that isn't followed, {} arguments ({partly} of them in part), {} macros",
        checked.findings.len(),
        checked.silenced,
        listing.literals.len(),
        listing.calls,
        tree.files.len(),
        count(|r| *r == Role::Key),
        listing.deciding,
        checked.identifiers,
        checked.no_letter,
        listing.in_tests,
        count(|r| matches!(r, Role::NotFollowed(_))),
        listing.not_read.len(),
        tree.unread.len(),
    );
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
