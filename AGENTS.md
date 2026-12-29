# rune-i18n-lint

Finds translation mistakes in Rune views from their source, without building the app.

## Rules

- Work on a branch and open a pull request. Never push to `main`.
- A check answers in under a second. Work grows with the change or the named target, never with the
  size of the repository.
- Never report success for work that didn't happen: no match, no input or an unreadable file is an
  error with its own exit code.
- A new dependency needs a reason: `default-features = false`, only the features used, one version
  of every crate (`deny.toml`).
- No `unsafe`.
- Unit tests live in the module. `tests/cli.rs` runs the built binary. Tests write only under
  `CARGO_TARGET_TMPDIR`.
- A number in the README names the machine, the date and the command that reproduces it.

## Validate

```bash
cargo fmt --check && cargo lint && cargo t
```

CI also runs `cargo deny`, repo-rules (`repo-rules.toml`), lock-rules, `cargo shear`, actionlint, zizmor,
shellcheck and typos, and on a pull request nagz: clippy's lints on what the change adds. nagz is advisory:
its warnings never fail the job, and clippy decides. `ci` is the one check to require. `ci/tools.txt` and
`ci/tools.sha256` pin repo-rules, lock-rules, nagz and release-plan, released binaries that
`scripts/pinned-binary.sh` downloads and checks; they are copied from the template, so a bump is made there
and copied out, never here.

## Main is red

The run summary lists the merges it covers. Run the failed test alone at a commit in that range
until you find the one that broke it, then fix forward:

```bash
gh workflow run ci.yml -f job=rust -f ref=<full sha> -f test='test(=name)'
```

## Map

- `src/main.rs`: the command line. It must never exit with 0 without having checked something.
- `src/change.rs`: `--base REV`: the files a change touches, now and before, from `git`, and which findings are new. It
  knows no rule, so that rune-a11y-lint can take it.
- `src/config.rs`: the names of the text builders: Rune's, or the `--config` file's. It also reads that file's `lookups`,
  `baseline` and `exclude`.
- `src/files.rs`: the files under the root, and the `exclude` globs that leave some out. A glob that matches none is a finding.
- `src/baseline.rs`: `--baseline FILE`: how many `untranslated-text` findings each file may have, and which files differ.
- `src/lookups.rs`: the lookups of an app's own catalog (`c.text(k::SAVE)`), and which arguments are nothing but these.
- `src/strings.rs`: the string literals given to text builders, from the chains that rune-a11y-lint's reader finds. The
  reader is a git dependency at a full commit of its `main` (`deny.toml` allows that one source); change it there, never
  here. To take a newer one, put its commit in `rev` in `Cargo.toml` and run `cargo update -p rune-a11y-lint`.
- `src/helpers.rs`: the app's own functions that pass a parameter to a text builder, so that what a call gives them is text.
- `src/methods.rs`: the app's own methods named as one of Rune's that take more arguments, and which of their parameters reach
  a text builder.
- `src/roles.rs`: what each literal in an argument is (the text, a key, given to other code), from the argument parsed
  again with `syn`. A key is the name given to `rune-i18n`'s `Key::named` or `PluralKey::named`, or to a lookup the
  `--config` file names, never guessed from its look.
- `src/macros.rs`: the app's `macro_rules!` macros that only give an argument to one of these (`t!("inbox.title")`), from
  their tokens.
- `src/shapes.rs`: what is done by hand in an argument (`glued-sentence`, `hand-plural`, `hand-format`), from the argument
  parsed with `syn`. `rune-i18n`'s methods are known by name and number of arguments.
- `src/rules.rs`: the rules, and the `// i18n-ok(<rule>): <why>` comments, for a site or a whole file, found by `src/comments.rs`.
- `src/catalogs.rs`: finds and reads the `rune-i18n` catalogs under the root as Rune's `codegen` does, and the rules on them:
  `placeholder-mismatch`, `missing-key`, `unused-key`. `src/json.rs`: JSON with the line and column of each key.
- `tests/cli.rs`: runs the built binary on `tests/fixtures/`. A rule has a fixture that fails (`<rule>_fails`, with `_` for
  `-`) and one that passes (`<rule>_passes`); the rules on the catalogs share `catalogs_fails` and `catalogs_passes`.
- `mek/pull-request.js`: what [mek](https://github.com/tinkworks/mek) checks on a pull request, beside `ci.yml`.

## Next

In this order:

1. Read a tree's Rust files and list the strings given to text builders, with `syn`. No files, or a file that can't be
   parsed, is exit code 2. Built, on rune-a11y-lint's reader.
2. `untranslated-text`: a literal with a letter in it, given to a builder a person reads or hears. Not a key, an
   identifier or a test. A site that is right on purpose carries `// i18n-ok(<rule>): <why>`. Built.
3. `glued-sentence`, `hand-plural`, `hand-format`: each with a fixture that fails and one that passes. Built, in the
   arguments of text builders.
4. The catalogs: placeholders that differ between languages, missing keys, unused keys. Rune's codegen already rejects
   invalid ICU messages and falls back to the source language for a missing key: don't check the first again. Built.
5. Method names as configuration, with Rune's as the default, and `--base REV`: only what a change adds. Built.
6. A scoreboard against the `en-XA` language on a real app: text that stays unaccented there should be a finding here.
7. `i18nLint()` in mek, then releases.
