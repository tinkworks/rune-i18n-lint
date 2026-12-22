//! Finds translation mistakes in Rune views from their source, without building the app.

mod strings;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use rune_a11y_lint::{Names, Tree, read};

use crate::strings::Listing;

/// No answer: nothing was checked.
const NO_ANSWER: u8 = 2;

/// Lists the string literals given to `text`, `.label()`, `.help()`, `.placeholder()` and `.description()` in a Rune
/// app's source, without building it.
/// No rule is built yet.
#[derive(Parser)]
#[command(name = "rune-i18n-lint", version)]
struct Cli {
    /// The directory of the app's source, or one file
    root: PathBuf,
    /// List the arguments of text builders that aren't only string literals, instead of the literals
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
    let out = if cli.not_read { not_read(&tree, &listing) } else { literals(&tree, &listing) };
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

/// `src/ui.rs:12:20: label: SAVE: a variable or constant, whose value isn't followed`
fn not_read(tree: &Tree, listing: &Listing) -> String {
    let mut out = String::new();
    for n in &listing.not_read {
        let written: String = tree.text(&n.place).split_whitespace().collect::<Vec<_>>().join(" ");
        let written = match written.char_indices().nth(60) {
            Some((at, _)) => format!("{}...", &written[..at]),
            None => written,
        };
        out.push_str(&format!("{}: {}: {written}: {}\n", tree.show(&n.place), n.builder, n.why.says()));
    }
    out
}
