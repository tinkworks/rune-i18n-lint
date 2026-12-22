//! Runs the built binary the way CI does, on `tests/fixtures/`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rune-i18n-lint"))
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("run rune-i18n-lint")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// A directory of its own under `CARGO_TARGET_TMPDIR`, empty.
fn empty_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("make a directory");
    dir
}

#[test]
fn prints_its_version() {
    let out = run(&["--version"]);
    assert!(out.status.success());
    assert_eq!(stdout(&out).trim(), concat!("rune-i18n-lint ", env!("CARGO_PKG_VERSION")));
}

#[test]
fn checking_nothing_is_not_a_pass() {
    let out = run(&[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("<ROOT>"), "{}", stderr(&out));
}

#[test]
fn lists_each_text_builder_string_once_in_order() {
    let out = run(&["tests/fixtures/app"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        concat!(
            "tests/fixtures/app/src/lib.rs:11:29: text: \"{} unread\" in format!\n",
            "tests/fixtures/app/src/lib.rs:12:28: label: \"Close inbox\"\n",
            "tests/fixtures/app/src/lib.rs:12:51: label: \"Open inbox\"\n",
            "tests/fixtures/app/src/lib.rs:18:21: text: \"Nothing here yet\"\n",
            "tests/fixtures/app/src/lib.rs:18:46: help: \"Messages show here\"\n",
            "tests/fixtures/app/src/lib.rs:19:21: text: \"Say \\\"hi\\\"\"\n",
            "tests/fixtures/app/src/lib.rs:20:48: placeholder: \"Search mail\"\n",
            "tests/fixtures/app/src/lib.rs:22:26: text: \"Newest first\"\n",
            "tests/fixtures/app/src/lib.rs:23:26: text: \"Oldest first\"\n",
            "tests/fixtures/app/src/settings.rs:4:35: label: \"Settings\"\n",
        )
    );
    let summary = stderr(&out);
    assert!(
        summary.contains(
            "10 string literals from 11 text builder calls in 2 files; 6 arguments not read, 3 of them in part; \
             2 literals in test code not listed; 0 macros not read"
        ),
        "{summary}"
    );
}

#[test]
fn says_which_arguments_it_did_not_read() {
    let out = run(&["tests/fixtures/app", "--not-read"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        concat!(
            "tests/fixtures/app/src/lib.rs:10:21: text: TITLE: a variable or constant, whose value isn't followed\n",
            "tests/fixtures/app/src/lib.rs:11:21: text: format!(\"{} unread\", s.unread): its literals are listed, the rest of it isn't followed\n",
            "tests/fixtures/app/src/lib.rs:12:16: label: if s.open { \"Close inbox\" } else { \"Open inbox\" }: its literals are listed, the rest of it isn't followed\n",
            "tests/fixtures/app/src/lib.rs:20:75: description: s.hint(): no string literal in it\n",
            "tests/fixtures/app/src/lib.rs:21:21: text: match s.sort { Sort::New => \"Newest first\", Sort::Old => \"Ol...: its literals are listed, the rest of it isn't followed\n",
            "tests/fixtures/app/src/settings.rs:4:22: text: name: a variable or constant, whose value isn't followed\n",
        )
    );
}

/// Two files, and a macro whose arguments aren't expressions: it may hold text, so it is named.
#[test]
fn a_macro_that_is_not_read_is_named() {
    let dir = empty_dir("macros");
    std::fs::write(dir.join("a.rs"), "use rune::{El, text};\n\n\nfn v() -> El { text(\"A\") }\n").expect("write");
    std::fs::write(dir.join("b.rs"), "use rune::{El, text};\nfn v() -> El { text(\"B\") }\nviews! { a => text(\"C\") }\n").expect("write");
    let out = run(&[dir.to_str().expect("a UTF-8 path")]);
    assert_eq!(out.status.code(), Some(0));
    let root = dir.display();
    assert_eq!(stdout(&out), format!("{root}/a.rs:4:21: text: \"A\"\n{root}/b.rs:2:21: text: \"B\"\n"));
    let why = stderr(&out);
    assert!(why.contains("b.rs:3:1: not read: the arguments of `views!`") && why.contains("1 macros not read"), "{why}");
}

#[test]
fn a_file_that_does_not_parse_is_no_answer() {
    let out = run(&["tests/fixtures/broken"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(stdout(&out), "");
    let why = stderr(&out);
    assert!(why.contains("tests/fixtures/broken/src/lib.rs:") && why.contains("nothing was checked"), "{why}");
}

#[test]
fn a_tree_without_files_is_no_answer() {
    let dir = empty_dir("no-files");
    let out = run(&[dir.to_str().expect("a UTF-8 path")]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("no .rs file"), "{}", stderr(&out));
}

#[test]
fn a_root_that_is_not_there_is_no_answer() {
    let out = run(&["tests/fixtures/not-there"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("nothing was checked"), "{}", stderr(&out));
}

#[test]
fn text_only_in_tests_is_no_answer() {
    let out = run(&["tests/fixtures/tests_only"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(stdout(&out), "");
    assert!(stderr(&out).contains("no text builder outside tests in 1 files"), "{}", stderr(&out));
}
