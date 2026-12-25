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
    let out = run(&["tests/fixtures/app", "--strings"]);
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
    let out = run(&[dir.to_str().expect("a UTF-8 path"), "--strings"]);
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

#[test]
fn text_written_in_the_code_is_a_finding_with_its_rule_and_place() {
    let out = run(&["tests/fixtures/untranslated_text_fails"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let at = "tests/fixtures/untranslated_text_fails/src/lib.rs";
    let written = "is written in the code, not taken from a catalog";
    let expected = [
        format!("{at}:8:21: untranslated-text: \"Inbox\" given to text() {written}"),
        format!("{at}:8:35: untranslated-text: \"Messages show here\" given to .help() {written}"),
        format!("{at}:9:28: untranslated-text: \"Search\" given to .label() {written}"),
        format!("{at}:9:50: untranslated-text: \"Search mail\" given to .placeholder() {written}"),
        format!("{at}:9:86: untranslated-text: \"Finds any message\" given to .description() {written}"),
        format!("{at}:11:33: untranslated-text: \"Close\" given to text() {written}"),
        format!("{at}:11:50: untranslated-text: \"Open\" given to text() {written}"),
        format!("{at}:12:29: untranslated-text: \"{{}} unread\" in format!, given to text(), {written}"),
        format!("{at}:14:21: untranslated-text: \"Сохранить\" given to text() {written}"),
        format!("{at}:14:40: untranslated-text: \"保存\" given to .label() {written}"),
        format!("{at}:16:21: untranslated-text: `i18n-ok(untranslated-text)` needs a reason: `// i18n-ok(untranslated-text): why`"),
        format!("{at}:17:9: i18n-ok: `i18n-ok(untranslated-text)` silences nothing here: remove it"),
        format!("{at}:19:21: untranslated-text: \"Saved\" given to text() {written}"),
        format!(
            "{at}:19:31: i18n-ok: no rule is named `untranslated-txt`: the rules are untranslated-text, glued-sentence, hand-plural, hand-format"
        ),
    ];
    assert_eq!(stdout(&out), expected.map(|l| l + "\n").concat());
    assert!(stderr(&out).contains("14 findings, 0 silenced, among 13 string literals"), "{}", stderr(&out));
}

/// Keys, identifiers, text without a letter, a silenced site and test code pass; what isn't followed is counted.
#[test]
fn what_is_not_untranslated_text_passes_and_is_counted() {
    let out = run(&["tests/fixtures/untranslated_text_passes"]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        concat!(
            "0 findings, 1 silenced, among 10 string literals from 9 text builder calls in 1 files\n",
            "not checked: 2 catalog keys, 1 literals that decide which text, 2 like an identifier, 4 without a letter, 1 in test code\n",
            "not read: 1 literals given to code that isn't followed, 5 arguments (5 of them in part), 0 macros\n",
            "no catalog (`locales.json`) there: no key and no translation was checked\n",
        )
    );
    let listed = run(&["tests/fixtures/untranslated_text_passes", "--not-read"]);
    assert!(
        stdout(&listed).contains("tests/fixtures/untranslated_text_passes/src/lib.rs:19:25: text: \"inbox.empty\": given to `tr!`\n"),
        "{}",
        stdout(&listed)
    );
}

/// `line:column: rule` for each finding in a fixture, and the exit code.
fn found(fixture: &str) -> (Vec<String>, Option<i32>) {
    let root = format!("tests/fixtures/{fixture}");
    let out = run(&[&root]);
    let at = format!("{root}/src/lib.rs:");
    let lines =
        stdout(&out).lines().map(|l| l.strip_prefix(&at).expect("the file").splitn(4, ':').take(3).collect::<Vec<_>>().join(":")).collect();
    (lines, out.status.code())
}

/// Each rule about text made by hand finds each case of its fixture, and nothing in the one that passes. There, the one
/// site that would be found is silenced.
#[test]
fn each_hand_rule_has_a_fixture_that_fails_and_one_that_passes() {
    for (rule, fixture, at) in [
        ("glued-sentence", "glued_sentence", &["11:21", "12:21", "14:15", "16:16", "17:16"][..]),
        ("hand-plural", "hand_plural", &["11:21", "12:31", "14:15", "19:40", "21:16", "22:16"]),
        ("hand-format", "hand_format", &["10:29", "11:29", "12:60", "14:20", "15:24", "17:24", "18:24"]),
    ] {
        let (lines, code) = found(&format!("{fixture}_fails"));
        assert_eq!(code, Some(1));
        let (silencers, findings): (Vec<_>, Vec<_>) = lines.into_iter().partition(|l| l.ends_with(": i18n-ok"));
        assert_eq!(findings, at.iter().map(|at| format!("{at}: {rule}")).collect::<Vec<_>>(), "{rule}");
        assert_eq!(silencers.len(), 1, "the comment for another rule silences nothing: {silencers:?}");

        let passes = run(&[&format!("tests/fixtures/{fixture}_passes")]);
        assert_eq!((passes.status.code(), stdout(&passes).as_str()), (Some(0), ""), "{rule}");
        assert!(stderr(&passes).starts_with("0 findings, 1 silenced, "), "{}", stderr(&passes));
    }
}

#[test]
fn a_hand_rule_says_what_to_use_instead() {
    let out = run(&["tests/fixtures/hand_format_fails"]);
    assert!(
        stdout(&out).starts_with(
            "tests/fixtures/hand_format_fails/src/lib.rs:10:29: hand-format: a number formatted by hand with `{:.2}`, given to text(): \
             use `I18n::decimal`, or `I18n::time` for a time\n"
        ),
        "{}",
        stdout(&out)
    );
}

/// Two languages and one finding of each kind. A message that isn't valid ICU is Rune's codegen's to reject.
#[test]
fn a_catalog_has_one_finding_of_each_kind() {
    let out = run(&["tests/fixtures/catalogs_fails"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let at = "tests/fixtures/catalogs_fails/i18n/app";
    let expected = [
        format!(
            "{at}/de.json:3:3: placeholder-mismatch: \"inbox.from\" in de has {{{{sender}}}}, which en doesn't, and lacks {{{{name}}}}, which en has"
        ),
        format!("{at}/en.json:4:3: missing-key: \"inbox.empty\" has no message in de"),
        format!("{at}/en.json:6:3: unused-key: no string in the code names \"inbox.old\""),
    ];
    assert_eq!(stdout(&out), expected.map(|l| l + "\n").concat());
    assert!(
        stderr(&out).contains("1 catalogs: 5 keys in 2 languages; placeholders not compared in 1 messages with ICU arguments"),
        "{}",
        stderr(&out)
    );
}

/// Layers, a plural whose forms differ, a variant of a language and a key put together in the code.
#[test]
fn a_catalog_without_a_mistake_passes() {
    let out = run(&["tests/fixtures/catalogs_passes"]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    assert_eq!(stdout(&out), "");
    assert!(stderr(&out).contains("1 catalogs: 6 keys in 4 languages"), "{}", stderr(&out));
}

#[test]
fn a_catalog_that_cannot_be_read_is_no_answer() {
    let dir = empty_dir("broken-catalog");
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).expect("write");
    std::fs::create_dir_all(dir.join("app")).expect("make a directory");
    write("a.rs", "use rune::{El, text};\nfn v() -> El { text(\"→\") }\n");
    let root = dir.to_str().expect("a UTF-8 path");
    let no_answer = |why: &str| {
        let out = run(&[root]);
        assert_eq!((out.status.code(), stdout(&out).as_str()), (Some(2), ""), "{}", stderr(&out));
        assert!(stderr(&out).contains(why) && stderr(&out).contains("nothing was checked"), "{}", stderr(&out));
    };
    write("locales.json", r#"{ "layers": ["app"], "locales": [{ "id": "en" }] }"#);
    no_answer("locales.json: the source language `en` has no message in any layer");
    write("app/en.json", "{ \"a\": \"A\",\n}");
    no_answer("en.json:2:1: expected");
    write("app/en.json", "[]");
    no_answer("en.json: isn't a JSON object");
    write("locales.json", r#"{ "locales": [{ "id": "../en" }] }"#);
    no_answer("locales.json: a locale needs an `id`");

    // Another tool's file of that name is named, and doesn't stop the check.
    write("locales.json", r#"{ "locales": ["en", "de"] }"#);
    let out = run(&[root]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(stderr(&out).contains("locales.json: not read") && stderr(&out).contains("no catalog"), "{}", stderr(&out));
}
