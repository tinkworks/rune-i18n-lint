//! Finds translation mistakes in Rune views from their source, without building the app.

mod change;
mod comments;
mod config;
mod roles;
mod rules;
mod strings;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use rune_a11y_lint::{Tree, read};

use crate::change::{Change, Site};
use crate::config::Words;
use crate::roles::Role;
use crate::rules::{Checked, Finding};
use crate::strings::Listing;

/// At least one finding.
const FOUND: u8 = 1;
/// No answer: nothing was checked.
const NO_ANSWER: u8 = 2;

/// Finds text written in the code of a Rune app, given to `text`, `.label()`, `.help()`, `.placeholder()` and
/// `.description()`, or to the builders a `--config` file names, without building it.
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
    /// A TOML file that names the text builders, instead of Rune's: `builders = ["text"]`, `methods = ["label"]`
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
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
    let tree = read(&cli.root, &words.names()).map_err(|why| why.to_string())?;
    let listing = strings::list(&tree, words);
    if listing.calls == 0 {
        return Err(format!("{}: no text builder outside tests in {} files", cli.root.display(), tree.files.len()));
    }
    let checked = (!cli.strings && !cli.not_read).then(|| rules::check(&tree, &listing));
    let out = match &checked {
        Some(checked) => findings(&tree, checked),
        None if cli.not_read => not_read(&tree, &listing),
        None => literals(&tree, &listing),
    };
    if !print(&out) {
        return Ok(ExitCode::from(NO_ANSWER));
    }
    unread(&tree);
    if let Some(checked) = &checked {
        summary(&tree, &listing, checked);
        return Ok(if checked.findings.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(FOUND) });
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
    Ok(ExitCode::SUCCESS)
}

/// `--base`: the findings in the files the change touches that weren't there before it.
fn added(cli: &Cli, words: &Words, rev: &str) -> Result<ExitCode, String> {
    let change = Change::since(&cli.root, rev)?;
    // Not a pass by default: the diff was read, and git has Rust files there.
    if change.files() == 0 {
        eprintln!("{}: no .rs file there changed since {}: nothing is added", cli.root.display(), change.base());
        return Ok(ExitCode::SUCCESS);
    }
    let names = words.names();
    let tree = change.now(&names)?;
    let listing = strings::list(&tree, words);
    let mut checked = rules::check(&tree, &listing);
    // Without a finding there is none to have been there before.
    let was = if checked.findings.is_empty() {
        Vec::new()
    } else {
        let was = change.was(&names)?;
        rules::check(&was, &strings::list(&was, words)).findings
    };
    let what = |f: &Finding| format!("{}: {}", f.rule, f.message);
    let sites: Vec<Site> = checked.findings.iter().map(|f| Site { what: what(f), file: f.file, line: f.line }).collect();
    let mut added = change.added(&was.iter().map(what).collect::<Vec<_>>(), &sites)?.into_iter();
    let all = checked.findings.len();
    checked.findings.retain(|_| added.next().unwrap_or(true));
    if !print(&findings(&tree, &checked)) {
        return Ok(ExitCode::from(NO_ANSWER));
    }
    unread(&tree);
    let new = checked.findings.len();
    eprintln!("since {}, in the changed files only; {} more findings there aren't new", change.base(), all - new);
    summary(&tree, &listing, &checked);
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

/// How many arguments were read only in part.
fn partly(listing: &Listing) -> usize {
    listing.not_read.iter().filter(|n| n.why == strings::Why::Partly).count()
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
fn summary(tree: &Tree, listing: &Listing, checked: &Checked) {
    let partly = partly(listing);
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
