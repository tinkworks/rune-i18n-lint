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
        format!("{at}:21:21: untranslated-text: \"Try another word\" given to hint() {written}"),
    ];
    assert_eq!(stdout(&out), expected.map(|l| l + "\n").concat());
    assert!(stderr(&out).contains("15 findings, 0 silenced, among 14 string literals"), "{}", stderr(&out));
}

/// Keys, identifiers, text without a letter, a silenced site and test code pass; what isn't followed is counted.
#[test]
fn what_is_not_untranslated_text_passes_and_is_counted() {
    let out = run(&["tests/fixtures/untranslated_text_passes"]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    assert_eq!(stdout(&out), "");
    let at = "tests/fixtures/untranslated_text_passes/src/lib.rs";
    let definitions = [9, 17].map(|line| format!("{at}:{line}:1: not read: the arguments of `macro_rules!` aren't expressions\n")).concat();
    assert_eq!(
        stderr(&out),
        definitions
            + concat!(
                "0 findings, 1 silenced, among 16 string literals from 17 text builder calls in 1 files\n",
                "not checked: 6 catalog keys, 1 literals that decide which text, 2 like an identifier, 5 without a letter, 1 in test code\n",
                "not read: 2 literals given to code that isn't followed, 11 arguments (10 of them in part), 2 macros\n",
                "no catalog (`locales.json`) there: no key and no translation was checked\n",
            )
    );
    let listed = run(&["tests/fixtures/untranslated_text_passes", "--not-read"]);
    let listed = stdout(&listed);
    let given: Vec<&str> = listed.lines().filter(|l| l.contains(": given to ")).collect();
    let expected = [format!("{at}:36:25: text: \"inbox.empty\": given to `tr!`"), format!("{at}:37:27: text: \"Saved\": given to `loud!`")];
    assert_eq!(given, expected);
}

/// The app's own `.label(id, title)`: Rune's takes one argument, so the id isn't text. `--not-read` still names it.
#[test]
fn an_id_given_to_a_method_of_the_app_is_not_text() {
    let root = "tests/fixtures/own_method";
    let out = run(&[root]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        format!(
            "{root}/src/settings.rs:24:29: untranslated-text: \"Settings\" given to text() is written in the code, not taken from a catalog\n"
        )
    );
    assert!(stderr(&out).contains("not read: 1 literals given to code that isn't followed, 0 arguments"), "{}", stderr(&out));
    let listed = run(&[root, "--not-read"]);
    assert_eq!(
        stdout(&listed),
        format!(
            "{root}/src/settings.rs:20:13: label: \"dark-mode\": given to the app's own `.label()`, not seen to reach a text builder there\n"
        )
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
            "tests/fixtures/hand_format_fails/src/lib.rs:10:29: hand-format: a number formatted by hand with `{:.2}` in `\"{:.2}\"`, given to text(): \
             use `I18n::decimal`, or `I18n::time` for a time\n"
        ),
        "{}",
        stdout(&out)
    );
}

#[test]
fn a_config_names_the_text_builders() {
    let config = ["--config", "tests/fixtures/renamed.toml"];
    let out = run(&["tests/fixtures/renamed_fails", config[0], config[1]]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let at = "tests/fixtures/renamed_fails/src/lib.rs";
    let written = "is written in the code, not taken from a catalog";
    let expected = [
        format!("{at}:6:25: untranslated-text: \"Inbox\" given to headline() {written}\n"),
        format!("{at}:6:42: untranslated-text: \"Messages show here\" given to .caption() {written}\n"),
        format!("{at}:8:42: untranslated-text: \"Search mail\" given to .hint() {written}\n"),
    ];
    assert_eq!(stdout(&out), expected.concat());

    let out = run(&["tests/fixtures/renamed_passes", config[0], config[1]]);
    assert_eq!((out.status.code(), stdout(&out)), (Some(0), String::new()), "{}", stderr(&out));
    assert!(stderr(&out).contains("0 findings, 1 silenced, among 4 string literals from 4 text builder calls"), "{}", stderr(&out));
    // Without the config, nothing there is a text builder.
    assert_eq!(run(&["tests/fixtures/renamed_passes"]).status.code(), Some(2));
}

/// The catalog isn't `rune-i18n`'s: only the config says that `c.text(k::ADD_TODO)` is a lookup in it.
#[test]
fn a_config_names_the_lookups_of_an_own_catalog() {
    let root = "tests/fixtures/own_catalog";
    let config = ["--config", "tests/fixtures/own_catalog.toml"];
    let line = "from a catalog: 3 arguments, by the lookups that --config names\n";

    let out = run(&[root, config[0], config[1]]);
    assert_eq!((out.status.code(), stdout(&out)), (Some(0), String::new()), "{}", stderr(&out));
    let why = stderr(&out);
    assert!(why.contains(line) && why.contains("code that isn't followed, 0 arguments (0 of them in part)"), "{why}");
    let out = run(&[root, "--not-read", config[0], config[1]]);
    assert_eq!((out.status.code(), stdout(&out)), (Some(0), String::new()), "{}", stderr(&out));
    assert!(stderr(&out).contains(line) && stderr(&out).contains("; 0 arguments not read"), "{}", stderr(&out));

    let out = run(&[root, "--not-read"]);
    let at = "tests/fixtures/own_catalog/src/lib.rs";
    let expected = [
        format!("{at}:17:21: text: c.text(k::ADD_TODO): no string literal in it\n"),
        format!("{at}:18:21: text: c.text(k::CLEAR_DONE): no string literal in it\n"),
        format!("{at}:18:50: label: c.text(k::CLEAR_DONE): no string literal in it\n"),
    ];
    assert_eq!((out.status.code(), stdout(&out)), (Some(0), expected.concat()));
    let why = stderr(&out);
    assert!(why.contains("; 3 arguments not read") && !why.contains("from a catalog"), "{why}");
}

#[test]
fn a_config_that_is_wrong_is_no_answer() {
    let dir = empty_dir("bad-config");
    let config = dir.join("lint.toml");
    std::fs::write(&config, "methods = [\"label\"]\nmethod = [\"hint\"]\n").expect("write");
    let out = run(&["tests/fixtures/app", "--config", config.to_str().expect("a UTF-8 path")]);
    assert_eq!((out.status.code(), stdout(&out)), (Some(2), String::new()));
    let why = stderr(&out);
    assert!(why.contains("lint.toml:2: `method` isn't known") && why.contains("nothing was checked"), "{why}");
    let out = run(&["tests/fixtures/app", "--config", "tests/fixtures/not-there.toml"]);
    assert_eq!(out.status.code(), Some(2));
}

/// A git repository of its own, with one commit.
struct Repo(PathBuf);

impl Repo {
    fn new(name: &str, files: &[(&str, &str)]) -> Repo {
        let repo = Repo(empty_dir(name));
        repo.git(&["init", "-q", "-b", "main"]);
        repo.write(files);
        repo.commit();
        repo
    }

    fn write(&self, files: &[(&str, &str)]) {
        for (path, text) in files {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().expect("a directory")).expect("make a directory");
            std::fs::write(path, text).expect("write");
        }
    }

    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "a change"]);
    }

    /// Reads no configuration of the machine.
    fn git(&self, args: &[&str]) {
        let config = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
        let mut git = Command::new("git");
        git.args(config).args(args).current_dir(&self.0).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1");
        let out = git.output().expect("run git");
        assert!(out.status.success(), "git {args:?}: {}", stderr(&out));
    }

    /// Runs `rune-i18n-lint app --base <rev>`, and gives the exit code, stdout and stderr.
    fn since(&self, rev: &str) -> (Option<i32>, String, String) {
        self.lint(&["app", "--base", rev])
    }

    fn lint(&self, args: &[&str]) -> (Option<i32>, String, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_rune-i18n-lint")).args(args).current_dir(&self.0).output().expect("run rune-i18n-lint");
        (out.status.code(), stdout(&out), stderr(&out))
    }
}

fn view(body: &str) -> String {
    format!("use rune::{{El, row, text}};\nfn view(s: &S) -> El {{\n    row()\n{body}\n}}\n")
}

fn finding(at: &str, text: &str) -> String {
    format!("app/src/{at}: untranslated-text: \"{text}\" given to text() is written in the code, not taken from a catalog\n")
}

#[test]
fn base_reports_only_the_new_finding() {
    let (old, other) = (view("        .child(text(\"Old\"))"), view("        .child(text(\"Untouched\"))"));
    let repo = Repo::new("base-new", &[("app/src/ui.rs", &old), ("app/src/other.rs", &other)]);
    repo.write(&[("app/src/ui.rs", &view("        .child(text(\"New\"))\n        .child(text(\"Old\"))"))]);
    repo.commit();
    let (code, out, err) = repo.since("HEAD^");
    assert_eq!((code, out), (Some(1), finding("ui.rs:4:21", "New")), "{err}");
    assert!(err.contains("1 more findings there aren't new") && err.contains("in 1 files"), "{err}");
    // The whole tree has all three, and the change since now has none.
    assert_eq!(repo.lint(&["app"]).1.lines().count(), 3);
    assert_eq!(repo.since("HEAD").0, Some(0));
}

/// A file the change doesn't touch may call the helper, so `text(s)` in it isn't read.
#[test]
fn base_does_not_know_every_call_of_a_helper() {
    let helper = "use rune::{El, text};\npub fn t(s: &str) -> El { text(s) }\nfn v() -> El { t(NAME) }\n";
    let repo = Repo::new("base-helper", &[("app/src/ui.rs", &view(""))]);
    repo.write(&[("app/src/text.rs", helper)]);
    let (whole, base) = (repo.lint(&["app"]).2, repo.since("HEAD").2);
    assert!(whole.contains("isn't followed, 1 arguments"), "{whole}");
    assert!(base.contains("isn't followed, 2 arguments"), "{base}");
}

/// One text made by hand in the place of another is new: a finding says which text it is.
#[test]
fn base_reports_a_hand_plural_that_replaces_another() {
    let plural = |of: &str| view(&format!("        .child(text(if s.{of} == 1 {{ I18N.text(ONE) }} else {{ I18N.text(MANY) }}))"));
    let repo = Repo::new("base-plural", &[("app/src/ui.rs", &plural("unread"))]);
    repo.write(&[("app/src/ui.rs", &plural("drafts"))]);
    let (code, out, err) = repo.since("HEAD");
    assert_eq!(code, Some(1), "{err}");
    assert!(
        out.starts_with("app/src/ui.rs:4:21: hand-plural: ") && out.contains("`if s.drafts == 1 {") && out.lines().count() == 1,
        "{out}"
    );
}

/// What isn't committed is part of the change, a new file too. What main got since isn't.
#[test]
fn base_compares_the_working_tree_with_where_the_branch_began() {
    let repo = Repo::new("base-tree", &[("app/src/ui.rs", &view("        .child(text(\"Old\"))"))]);
    repo.git(&["checkout", "-q", "-b", "work"]);
    repo.git(&["checkout", "-q", "main"]);
    repo.write(&[("app/src/ui.rs", &view(""))]);
    repo.commit();
    repo.git(&["checkout", "-q", "work"]);
    repo.write(&[("app/src/new.rs", &view("        .child(text(\"New\"))")), ("app/target/built.rs", "not Rust")]);
    let (code, out, err) = repo.since("main");
    assert_eq!((code, out), (Some(1), finding("new.rs:4:21", "New")), "{err}");
}

#[test]
fn code_that_moved_adds_nothing() {
    let body = "        .child(text(\"One\"))\n        .child(text(\"Two\"))";
    let repo = Repo::new("base-moved", &[("app/src/ui.rs", &view(body)), ("app/src/b.rs", &view("        .child(text(\"Three\"))"))]);
    repo.git(&["mv", "app/src/ui.rs", "app/src/renamed.rs"]);
    std::fs::remove_file(repo.0.join("app/src/b.rs")).expect("remove");
    repo.write(&[("app/src/c.rs", &view("        .gap(2.0)\n        .child(text(\"Three\"))"))]);
    repo.commit();
    let (code, out, err) = repo.since("HEAD^");
    assert_eq!((code, out), (Some(0), String::new()), "{err}");
}

/// The same text again is one finding more: the one on the line the change wrote. And a comment that is gone, on a line
/// the change didn't write.
#[test]
fn a_second_one_of_the_same_and_a_lost_comment_are_new() {
    let silenced = "        // i18n-ok(untranslated-text): a name\n        .child(text(\"mek\"))";
    let repo = Repo::new("base-again", &[("app/src/ui.rs", &view(&format!("        .child(text(\"Save\"))\n{silenced}")))]);
    let now = "        .gap(1.0).child(text(\"Save\"))\n        .child(text(\"Save\"))\n        .child(text(\"mek\"))";
    repo.write(&[("app/src/ui.rs", &view(now))]);
    let (code, out, err) = repo.since("HEAD");
    assert_eq!((code, out), (Some(1), finding("ui.rs:4:30", "Save") + &finding("ui.rs:6:21", "mek")), "{err}");
}

/// The file that says `probes.rs` is only for tests isn't in the change.
#[test]
fn base_knows_a_test_module_declared_in_another_file() {
    let lib = "#[cfg(test)]\nmod probes;\nmod broken_elsewhere;\n";
    let repo = Repo::new("base-tests", &[("app/src/lib.rs", lib), ("app/src/broken_elsewhere.rs", "fn {")]);
    repo.write(&[("app/src/probes.rs", &view("        .child(text(\"In a test\"))"))]);
    let (code, out, err) = repo.since("HEAD");
    assert_eq!((code, out), (Some(0), String::new()), "{err}");
    assert!(err.contains("1 in test code") && err.contains("in 1 files"), "{err}");
}

#[test]
fn a_change_without_rust_adds_nothing_and_says_so() {
    let repo = Repo::new("base-docs", &[("app/src/ui.rs", &view("        .child(text(\"Old\"))")), ("docs/a.md", "a")]);
    repo.write(&[("docs/a.md", "b"), ("app/notes.md", "c")]);
    repo.commit();
    let (code, out, err) = repo.since("HEAD^");
    assert_eq!((code, out), (Some(0), String::new()), "{err}");
    assert!(err.contains("app: no .rs file and no catalog there changed since "), "{err}");
}

#[test]
fn base_without_an_answer_says_why() {
    let repo = Repo::new("base-none", &[("app/src/ui.rs", &view("")), ("docs/a.md", "a")]);
    for (args, why) in [
        (["app", "--base", "nope"], "--base nope: "),
        (["app", "--base=--output=x", "--config=/dev/null"], "isn't a commit"),
        (["docs", "--base", "HEAD"], "docs: git has no .rs file there"),
        (["gone", "--base", "HEAD"], "gone: "),
    ] {
        let (code, out, err) = repo.lint(&args);
        assert_eq!((code, out), (Some(2), String::new()), "{args:?}: {err}");
        assert!(err.contains(why) && err.contains("nothing was checked"), "{args:?}: {err}");
    }
    repo.write(&[("app/src/ui.rs", "fn {")]);
    let (code, _, err) = repo.since("HEAD");
    assert!(code == Some(2) && err.contains("app/src/ui.rs"), "{err}");
    // No commit in common.
    repo.git(&["checkout", "-q", "--orphan", "alone"]);
    repo.commit();
    let (code, _, err) = repo.since("main");
    assert!(code == Some(2) && err.contains("shares no commit"), "{err}");
}

#[test]
fn base_on_one_file() {
    let repo = Repo::new("base-file", &[("app/src/ui.rs", &view("")), ("app/src/b.rs", &view(""))]);
    repo.write(&[("app/src/ui.rs", &view(".child(text(\"New\"))")), ("app/src/b.rs", &view(".child(text(\"Not asked for\"))"))]);
    let (code, out, err) = repo.lint(&["app/src/ui.rs", "--base", "HEAD"]);
    assert_eq!((code, out), (Some(1), finding("ui.rs:4:13", "New")), "{err}");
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

/// A catalog with two mistakes before the change, and another catalog the change leaves alone.
#[test]
fn base_reports_what_is_new_in_a_catalog() {
    let manifest = r#"{ "layers": ["ui"], "locales": [{ "id": "en" }, { "id": "de" }] }"#;
    let view = view("        .child(text(I18N.text(Key::named(KEYS, \"a\"))))");
    let repo = Repo::new(
        "base-catalog",
        &[
            ("app/src/ui.rs", &view),
            ("app/i18n/locales.json", manifest),
            ("app/i18n/ui/en.json", "{\n\"a\": \"A {{n}}\",\n\"b\": \"B\"\n}"),
            ("app/i18n/ui/de.json", "{\n\"a\": \"A\"\n}"),
            ("app/other/locales.json", manifest),
            ("app/other/ui/en.json", "not JSON"),
        ],
    );
    repo.write(&[("app/i18n/ui/en.json", "{\n\"new\": \"New\",\n\"a\": \"A {{n}}\",\n\"b\": \"B\"\n}")]);
    repo.commit();
    let (code, out, err) = repo.since("HEAD^");
    assert_eq!((code, out.as_str()), (Some(1), "app/i18n/ui/en.json:2:1: missing-key: \"new\" has no message in de\n"), "{err}");
    assert!(err.contains("2 more findings there aren't new") && err.contains("1 catalogs: 3 keys in 2 languages"), "{err}");
    assert!(err.contains("not checked with --base: unused-key"), "{err}");

    // A change of the code alone reads no catalog.
    repo.write(&[("app/src/ui.rs", &view.replace("row()", "row().gap(1.0)"))]);
    let (code, _, err) = repo.since("HEAD");
    assert!(code == Some(0) && err.contains("no catalog changed"), "{err}");

    // A new catalog has nothing that was there before, and a language that is gone is as wrong as one never there.
    repo.commit();
    std::fs::remove_file(repo.0.join("app/i18n/ui/de.json")).expect("remove");
    repo.write(&[("app/more/locales.json", manifest), ("app/more/ui/en.json", "{\"m\": \"M\"}")]);
    let (code, out, err) = repo.since("HEAD");
    let missing = |at: &str, key: &str| format!("app/{at}: missing-key: \"{key}\" has no message in de\n");
    assert_eq!((code, out), (Some(1), missing("i18n/ui/en.json:3:1", "a") + &missing("more/ui/en.json:1:2", "m")), "{err}");
}

const TOOLBAR: &str =
    "use rune::{El, row, text};\n\npub fn toolbar() -> El {\n    row().child(text(\"Add\")).child(text(\"Clear done\"))\n}\n";
const FOOTER: &str = "use rune::{El, text};\n\npub fn footer() -> El { text(\"3 left\") }\n";

/// The app of the baseline tests: two old findings in `src/toolbar.rs`, one in `src/footer.rs`, and their baseline.
fn app_with_baseline(name: &str) -> Repo {
    let repo = Repo(empty_dir(name));
    let baseline = "{ \"src/footer.rs\": 1, \"src/toolbar.rs\": 2 }";
    repo.write(&[("app/src/toolbar.rs", TOOLBAR), ("app/src/footer.rs", FOOTER), ("b.json", baseline)]);
    repo
}

#[test]
fn a_baseline_accepts_old_findings_and_fails_a_file_with_more() {
    let repo = app_with_baseline("baseline");
    let check = || repo.lint(&["app", "--baseline", "b.json"]);
    let (code, out, err) = check();
    assert_eq!((code, out.as_str()), (Some(0), ""), "{err}");
    assert!(err.contains("3 findings, ") && err.contains("b.json: 3 findings within the baseline, 0 new"), "{err}");

    // One that moved in its file.
    let moved = TOOLBAR.replace(".child(text(\"Clear done\"))", "") + "fn clear() -> El { text(\"Clear done\") }\n";
    repo.write(&[("app/src/toolbar.rs", &moved)]);
    let (code, out, err) = check();
    assert_eq!((code, out.as_str()), (Some(0), ""), "{err}");

    repo.write(&[("app/src/footer.rs", &(FOOTER.to_string() + "fn undo() -> El { text(\"Undo\") }\n"))]);
    let (code, out, err) = check();
    assert_eq!((code, out), (Some(1), finding("footer.rs:3:30", "3 left") + &finding("footer.rs:4:24", "Undo")), "{err}");
    assert!(err.contains("src/footer.rs: 2 over the baseline of 1\n"), "{err}");
    assert!(err.contains("3 findings within the baseline, 1 new"), "{err}");
}

#[test]
fn a_file_under_its_baseline_passes_unless_it_is_strict() {
    let repo = app_with_baseline("baseline-under");
    repo.write(&[("app/src/toolbar.rs", &TOOLBAR.replace(".child(text(\"Clear done\"))", ""))]);
    let said = "src/toolbar.rs: 1 under the baseline of 2: lower it\n";
    let (code, out, err) = repo.lint(&["app", "--baseline", "b.json"]);
    assert_eq!((code, out.as_str()), (Some(0), ""), "{err}");
    assert!(err.contains(said), "{err}");
    let (code, out, err) = repo.lint(&["app", "--baseline", "b.json", "--strict-baseline"]);
    assert_eq!((code, out.as_str()), (Some(1), ""), "{err}");
    assert!(err.contains(said), "{err}");
}

#[test]
fn a_written_baseline_is_sorted_and_accepts_the_code_as_it_is() {
    let repo = app_with_baseline("baseline-write");
    repo.write(&[("app/src/clean.rs", "use rune::{El, text};\nfn v() -> El { text(\"→\") }\n")]);
    let (code, out, err) = repo.lint(&["app", "--write-baseline", "new.json"]);
    assert_eq!((code, out.as_str()), (Some(0), ""), "{err}");
    assert!(err.contains("new.json: 3 untranslated-text findings in 2 files"), "{err}");
    let written = std::fs::read_to_string(repo.0.join("new.json")).expect("read");
    assert_eq!(written, "{\n  \"src/footer.rs\": 1,\n  \"src/toolbar.rs\": 2\n}\n");
    let (code, _, err) = repo.lint(&["app", "--baseline", "new.json", "--strict-baseline"]);
    assert_eq!(code, Some(0), "{err}");
}

/// A baseline counts `untranslated-text` alone: what another rule finds is neither accepted nor hidden.
#[test]
fn a_baseline_does_not_accept_other_rules() {
    let repo = app_with_baseline("baseline-rules");
    let plural = "use rune::{El, text};\nfn v(n: u32) -> El { text(if n == 1 { \"item\" } else { \"items\" }) }\n";
    repo.write(&[("app/src/plural.rs", plural)]);
    let (code, _, err) = repo.lint(&["app", "--write-baseline", "b.json"]);
    assert!(code == Some(0) && err.contains("1 findings of other rules aren't in it"), "{err}");
    let (code, out, err) = repo.lint(&["app", "--baseline", "b.json"]);
    assert!(code == Some(1) && out.lines().count() == 1 && out.contains(": hand-plural: "), "{out}{err}");
    assert!(err.contains("5 findings within the baseline, 1 new"), "{err}");
}

/// The path is from the config's directory. `--baseline` goes before it, and `--base` and the lists don't read it.
#[test]
fn a_config_names_the_baseline() {
    let repo = app_with_baseline("baseline-config");
    repo.write(&[("ci/lint.toml", "baseline = \"old.json\"\n"), ("ci/old.json", "{ \"src/footer.rs\": 1, \"src/toolbar.rs\": 3 }")]);
    let lint = |more: &[&str]| repo.lint(&[&["app", "--config", "ci/lint.toml"], more].concat());
    let (code, _, err) = lint(&[]);
    assert!(code == Some(0) && err.contains("src/toolbar.rs: 2 under the baseline of 3"), "{err}");
    let (code, _, err) = lint(&["--strict-baseline"]);
    assert_eq!(code, Some(1), "{err}");
    let (code, _, err) = lint(&["--strict-baseline", "--baseline", "b.json"]);
    assert_eq!(code, Some(0), "{err}");
    std::fs::remove_file(repo.0.join("ci/old.json")).expect("remove");
    let (code, _, err) = lint(&["--strings"]);
    assert_eq!(code, Some(0), "{err}");
    let (code, _, err) = lint(&["--write-baseline", "ci/old.json"]);
    assert_eq!(code, Some(0), "{err}");
}

#[test]
fn a_baseline_without_an_answer_says_why() {
    let repo = app_with_baseline("baseline-wrong");
    repo.write(&[("bad.json", "{\n  \"src/a.rs\": \"2\"\n}")]);
    for (args, why) in [
        (&["app", "--baseline", "gone.json"][..], "gone.json: "),
        (&["app", "--baseline", "bad.json"], "bad.json:2:3: \"src/a.rs\" needs a count"),
        (&["app", "--strict-baseline"], "--strict-baseline: no baseline"),
        (&["app/src/footer.rs", "--baseline", "b.json"], "a baseline has the paths under a directory"),
        (&["app", "--write-baseline", "gone/b.json"], "gone/b.json: "),
    ] {
        let (code, out, err) = repo.lint(args);
        assert_eq!((code, out.as_str()), (Some(2), ""), "{args:?}: {err}");
        assert!(err.contains(why) && err.contains("nothing was checked"), "{args:?}: {err}");
    }
    let (code, _, err) = repo.lint(&["app", "--baseline", "b.json", "--base", "HEAD"]);
    assert!(code == Some(2) && err.contains("cannot be used with"), "{err}");
    // Nothing checked is nothing to store.
    repo.write(&[("empty/a.txt", "")]);
    let (code, _, err) = repo.lint(&["empty", "--write-baseline", "none.json"]);
    assert!(code == Some(2) && !repo.0.join("none.json").exists(), "{err}");
}

/// A gallery and a debug panel are never shipped: only `"Photos"` is text a user of the app sees.
#[test]
fn excluded_files_are_not_read_and_are_counted() {
    let args = ["tests/fixtures/never_shipped", "--config", "tests/fixtures/never_shipped.toml"];
    let photos = "tests/fixtures/never_shipped/src/lib.rs:9:29: untranslated-text: \"Photos\" given to text() is written in the code, not taken from a catalog\n";
    let out = run(&args);
    assert_eq!((out.status.code(), stdout(&out).as_str()), (Some(1), photos), "{}", stderr(&out));
    let why = stderr(&out);
    assert!(why.contains("in 1 files\n") && why.contains("2 files excluded, by the globs that --config names\n"), "{why}");
    let out = run(&[&args[..], &["--strings"]].concat());
    assert_eq!((out.status.code(), stdout(&out).lines().count()), (Some(0), 1), "{}", stderr(&out));
    assert!(stderr(&out).contains("2 files excluded"), "{}", stderr(&out));
    // Without the config, all four.
    assert_eq!(stdout(&run(&args[..1])).lines().count(), 4);
    // A file that is asked for is read.
    let out = run(&["tests/fixtures/never_shipped/src/debug_panel.rs", args[1], args[2]]);
    assert_eq!((out.status.code(), stdout(&out).lines().count()), (Some(1), 1), "{}", stderr(&out));
    assert!(stderr(&out).contains("`exclude` leaves nothing out here"), "{}", stderr(&out));
}

/// The gallery of `never_shipped`, with a mark for the whole file.
#[test]
fn a_mark_for_a_file_silences_each_text_in_it() {
    let gallery = include_str!("fixtures/never_shipped/src/gallery/mod.rs");
    let repo = Repo(empty_dir("file-mark"));
    let lib = include_str!("fixtures/never_shipped/src/lib.rs");
    for marked in [
        format!("//! i18n-ok(untranslated-text): a development gallery, never translated\n{gallery}"),
        gallery.replace("use rune", "// i18n-ok-file(untranslated-text): a development gallery, never translated\nuse rune"),
    ] {
        repo.write(&[("app/src/lib.rs", lib), ("app/src/gallery/mod.rs", &marked)]);
        let (code, out, err) = repo.lint(&["app"]);
        assert_eq!((code, out), (Some(1), finding("lib.rs:9:29", "Photos")), "{err}");
        assert!(err.starts_with("1 findings, 2 silenced, "), "{err}");
    }
}

/// Files that a glob matches may not parse, and a broken one that none matches is named with the root.
#[test]
fn an_excluded_file_is_not_parsed_and_a_glob_that_matches_nothing_is_a_finding() {
    let repo = Repo(empty_dir("exclude"));
    let ok = view("        .child(text(\"→\"))");
    let manifest = r#"{ "layers": ["ui"], "locales": [{ "id": "en" }] }"#;
    repo.write(&[
        ("app/src/ui.rs", &ok),
        ("app/examples/a/demo.rs", "fn {"),
        ("app/examples/i18n/locales.json", manifest),
        ("lint.toml", "exclude = [\n  \"examples/**\",\n  \"src/old/**\",\n]\n"),
    ]);
    let lint = || repo.lint(&["app", "--config", "lint.toml"]);
    let (code, out, err) = lint();
    let unmatched = "lint.toml:3:3: exclude: \"src/old/**\" matches no .rs file and no catalog under app: correct or remove it\n";
    assert_eq!((code, out.as_str()), (Some(1), unmatched), "{err}");
    // The catalog there has no message, which is no answer when it is read.
    assert!(err.contains("2 files excluded") && err.contains("no catalog"), "{err}");
    repo.write(&[("lint.toml", "exclude = [\"examples/**\"]")]);
    let (code, out, err) = lint();
    assert_eq!((code, out.as_str()), (Some(0), ""), "{err}");

    repo.write(&[("app/src/broken.rs", "fn {")]);
    let (code, _, err) = lint();
    assert!(code == Some(2) && err.contains("app/src/broken.rs:1:") && !err.contains("demo.rs"), "{err}");
    repo.write(&[("lint.toml", "exclude = [\"**\"]")]);
    let (code, _, err) = lint();
    assert!(code == Some(2) && err.contains("app: every .rs file is excluded"), "{err}");
    repo.write(&[("lint.toml", "exclude = [\n\"examples/\"]")]);
    let (code, _, err) = lint();
    assert!(code == Some(2) && err.contains("lint.toml:2: \"examples/\" names no file"), "{err}");
}

#[test]
fn base_leaves_excluded_files_out_on_both_sides() {
    let old = view("        .child(text(\"Old\"))");
    let config = "exclude = [\"src/gallery/**\", \"gone/**\"]";
    let repo = Repo::new("base-exclude", &[("app/src/ui.rs", &old), ("app/src/gallery/a.rs", &old), ("lint.toml", config)]);
    let since = || repo.lint(&["app", "--base", "HEAD", "--config", "lint.toml"]);
    repo.write(&[("app/src/gallery/a.rs", &view("        .child(text(\"New\"))")), ("app/src/gallery/b.rs", "fn {")]);
    let (code, out, err) = since();
    assert_eq!((code, out.as_str()), (Some(0), ""), "{err}");
    assert!(err.contains("no catalog there that isn't excluded changed since") && err.contains("2 files excluded"), "{err}");

    // Text that leaves the gallery is new: it wasn't checked there.
    repo.write(&[("app/src/moved.rs", &old)]);
    let (code, out, err) = since();
    assert_eq!((code, out), (Some(1), finding("moved.rs:4:21", "Old")), "{err}");
    assert!(err.contains("2 files excluded") && err.contains("not checked with --base: whether each glob"), "{err}");

    repo.write(&[("lint.toml", "exclude = [\"**\"]")]);
    let (code, _, err) = since();
    assert!(code == Some(2) && err.contains("app: every .rs file is excluded"), "{err}");
}
