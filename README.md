# rune-i18n-lint

Finds translation mistakes in [Rune](https://github.com/anomalyco/rune) views from their source, without building the app.

**Status:** four rules on the views' source and three on the catalogs. The plan is in [AGENTS.md](AGENTS.md).

## Use

```bash
rune-i18n-lint app              # check every .rs file under app/
rune-i18n-lint app --strings    # list the string literals given to text builders under app/
rune-i18n-lint app --not-read   # list what isn't read: arguments that aren't only literals, literals given to other code
rune-i18n-lint app --base main  # only what the change since main adds
rune-i18n-lint app --config i18n-lint.toml  # text builders with other names than Rune's, lookups of the app's own catalog, files to leave out
rune-i18n-lint app --baseline i18n-baseline.json  # accept the old findings that file counts, fail when a file has more
```

A finding is one line: `src/ui.rs:14:16: untranslated-text: "Save" given to .label() is written in the code, not taken
from a catalog`. A summary goes to stderr: the findings, what wasn't checked and what wasn't read, each counted.

| Rule | Finds |
| --- | --- |
| `untranslated-text` | a string literal with a letter in it, of any script, given to a text builder: `text`, `.label()`, `.help()`, `.placeholder()`, `.description()` |
| `glued-sentence` | translated text joined with other pieces by `format!`, `format_args!`, `concat!` or `+`: `format!("{} {}", I18N.text(OPENED_BY), name)` |
| `hand-plural` | text chosen by comparing with 1: `if n == 1 { … } else { … }`, `match n { 1 => …, _ => … }` |
| `hand-format` | a number, date or list formatted without `rune-i18n`: `{:.2}` or `{:02}` in a template, `.format("%d/%m/%Y")`, `.join(", ")` |
| `placeholder-mismatch` | a `{{name}}` in a translation that the source message lacks, or the reverse |
| `missing-key` | a key a language has no message for, said once at the source's message; a key only a translation has |
| `unused-key` | a key no string in the code names |

What `untranslated-text` passes over, each counted in the summary:

- a catalog key: the name given to `rune-i18n`'s `Key::named(KEYS, "inbox.title")` or `PluralKey::named(PLURALS, "items")`,
  wherever that call stands in the argument, except inside a macro it doesn't read (see below). It is known by that
  call, not by how the literal looks. A literal given to a `macro_rules!` macro of the app that does nothing with it but
  give it to one of these is a key too: `t!("inbox.title")`. So is one given to a lookup that `--config` names;
- a literal that decides which text, and isn't it: a `match` pattern, a condition, a comparison. One inside code it doesn't
  follow (`tidy(if s.k == "a" { … })`) isn't counted;
- a literal like an identifier: one word with `_`, `::` or `://` in it, or a lower-case letter followed by a capital
  (`user_id`, `https://example.com`, `iPhone`), and no letter outside ASCII;
- a literal without a letter: `"→"`, `"{} · {}"`. In the template of `format!` or `format_args!`, a `{name}` isn't text;
- a literal made only of hex colors, `#` and 3, 4, 6 or 8 hex digits, separated by commas and spaces: `"#fff"`,
  `"#AABBCC, #112233"`. It is counted with those without a letter;
- a literal given to code it doesn't follow: a function or method in the argument (`text(tidy("Save"))`,
  `names.get("save")`), a macro other than `format!`, `format_args!`, `concat!` and one that names a message
  (`tr!("save")`), a closure. `--not-read` lists each with what it was given to;
- a literal given to a method of the app that only shares its name with Rune's, `form.label("dark-mode", DARK_MODE)`, for a
  parameter that isn't seen to reach a text builder (see below). `--not-read` lists it too;
- code only compiled for tests.

A macro of the app is known by its name. Its argument is a key only when that is sure: every rule that may take that many
arguments, in every macro of that name under the root, must give it to `Key::named` or `PluralKey::named` as it is. So
these aren't followed: a macro that passes the argument to another macro of the app, an argument in a repetition
(`$($key:literal),*`), a macro of another crate, and with `--base` one in a file the change doesn't touch.

The text of an argument is its value: the literal itself, each branch of an `if` or a `match`, the last expression of a
block, the template of `format!` or `format_args!` and what is put into it, the parts of `concat!` and of `+`, and what
`.to_string()`, `.to_owned()`, `.into()`, `.into_owned()`, `.clone()`, `.unwrap_or()`, `String::from`, `Cow::from` and
`Cow::Borrowed` give back.

`glued-sentence`, `hand-plural` and `hand-format` look at the whole argument of a text builder, except at what only decides
which text it is (a condition, a pattern) and inside a macro other than `format!`, `format_args!` and `concat!`. They know
names and shapes, not types:

- `glued-sentence`: translated text is what a method named as one of `I18n`'s, with as many arguments, gives (`.text(key)`,
  `.format(key, args)`, `.plural(key, n)`), or any call given `Key::named` or `PluralKey::named`. Another piece is a
  value or a literal with a letter. A sign beside a message (`"{} →"`) is no piece, and `·`, `•`, `|` and a new line keep
  texts apart: `"{} · {}"` passes. A joined text without a translated piece is left to `untranslated-text`.
- `hand-plural`: `== 1`, `!= 1`, `> 1`, `<= 1`, `< 2` and `>= 2`, where a branch has a string literal, a key or a message in
  it. A `match` counts with an arm for 1, one for all others, and none for 2 or more. A number that isn't a count
  (`s.tab == 1`) is found too: silence it.
- `hand-format`: decimals (`.2`) or zeros in front (`02`) in a template, but not hexadecimal; `.strftime(…)`, and `.format(…)`
  with one argument that has a `%` or isn't a literal; `.join(…)` with a `,`, a `;` or a word after a space. A plain
  `{}` isn't found: whether it is given a number can't be seen. For
  the same reason `{:.8}` on a string, which cuts it short, is found: silence it.

None of them follows a variable: `let s = if n == 1 { "" } else { "s" };` before the builder isn't found. What a helper is
given is looked at too: `t(format!("{:.2}", x))`, when `t` is a function of the app that passes it to `text`, is found, but
with `--base` only when the change touches the helper's file.

A site that is right on purpose carries `// i18n-ok(<rule>): <why>` on the finding's line or in the comment lines right
above it. Without a reason the finding stays, and says so. A silencing comment that silences nothing, or that names no
rule that exists, is a finding of its own, named `i18n-ok`. A comment silences only the rule it
names: a line with findings of two rules needs two comments, one above the other.

One comment can hold for a whole file: `//! i18n-ok(<rule>): <why>` in the file's own doc comment, or
`// i18n-ok-file(<rule>): <why>` before its first item (a `use` is one). It silences each finding of that rule in the file, and
each counts as silenced. A comment at the site goes before it. Without a reason all the findings stay, and the comment is a
finding of its own; so is one that silences nothing, and an `i18n-ok-file` after the first item.

The last three rules read the `rune-i18n` catalogs under the root: each directory with a `locales.json`, in the layers and
languages that lists, the first of which is the source. So name the directory that holds both the catalog and all the code
that uses it. Without a catalog there, the summary says that none was checked. What they pass over:

- whether a message is valid ICU: Rune's codegen checks that. A message with an ICU argument that has a type
  (`{n, plural, …}`), or whose source has one, isn't compared, and is counted; an ICU `{name}` is never compared;
- a key that a variant of a language lacks and the language itself has: Rune shows `de`'s message in `de-AT`;
- the forms of a plural (`items.one`, `items.few`): each language has its own, so only `items.other` must be there. Any form
  may have `{{count}}`, and any but `other` may leave it out;
- a key the code names in any string literal, in a macro (`tr!("inbox.title")`) or a test too, or puts together behind a
  literal that ends at a separator: `format!("status.{s}")` uses every `status.` key. A key put together otherwise
  (`format!("{group}.{name}")`), or named without a string (`tr!(inbox.title)`), is a finding all the same.

No comment silences these three: JSON has none.

`--strings` lists one literal a line, in the order of the files' paths and then as written:
`src/ui.rs:14:16: label: "Save"`. A literal that is an argument of a macro says so:
`src/ui.rs:20:23: text: "{} items" in format!`.

What happens to a literal:

| Where | |
| --- | --- |
| `text("Save")`, `.label(r#"Say "hi""#)` | listed |
| in each branch of an `if` or a `match` that is the argument | listed; the argument also counts as not read in part |
| in `format!` or another macro whose arguments are expressions | listed, with the macro's name; the argument counts as not read in part |
| in a constant or a variable: `text(SAVE)` | not listed; the argument counts as not read (tinkworks/rune-a11y-lint#18) |
| given to a helper that passes it to `text`: `t("Save")` | listed, as given to `t`; see below |
| given to the app's own `.label(id, title)` | listed; text only for a parameter that reaches a text builder there, see below |
| in a macro whose arguments aren't expressions | not read; stderr names the macro |
| in code only compiled for tests (`#[cfg(test)]`) | not listed; counted |

A helper is a function of the app, or a closure held by a variable, that returns an element and passes a parameter to a text
builder or to another helper, as it is or only in another type:

```rust
fn t(s: impl Into<String>) -> El { let s = s.into(); text(s).font(body()) }
```

What a call gives that parameter is then read as a text builder's argument is, and the call counts as one of a text
builder. A parameter isn't followed when the helper changes it (`text(s.trim())`, `mut s`, `&mut String`), gives its name to
something else, or is itself passed by name (`.map(t)`). `text(s)` in the helper counts as not read unless every call of
the helper under the root is known and one is outside tests; one in a file that `exclude` names isn't looked for. A call may be out of sight when the helper's name is also
called where the call can't be resolved (from `main.rs` to a helper in `lib.rs`, or through a `pub use`), is imported
with `as`, or stands alone in a file that imports it, or everything (`*`), by a path that doesn't begin with `crate`,
`self` or `super`. With `--base` it always counts as not read, unless the helper is a closure.

A method is known by its name, whatever it is called on: `Button::new("id").label("Save")` is text. But Rune's `.label()`,
`.help()` and `.description()` take one argument and its `.placeholder()` two. A call with more, when the app has a method of
that name with as many parameters outside its tests, is read as one to that method. What it is given is then text only for a
parameter that the method passes to a text builder, as it is or in another type (`text(title.into())`); not when it
changes it first, keeps it in a field, uses it in a closure that has a name (`let line = |k| text(title)`), or passes it to a
helper or to another such method. Of several such methods, one that does is enough. A name that only `--config` gives has no
known number of arguments, so this isn't done for it.

It reads the source with the reader of [rune-a11y-lint](https://github.com/tinkworks/rune-a11y-lint), so a builder is
Rune's by its name and import, and a function of the app named `text` isn't one. Its findings, silencing comments and
exit codes have the form of rune-a11y-lint's, without a WCAG criterion; rune-a11y-lint doesn't report a silencing
comment that silences nothing.

### Only what a change adds: `--base REV`

It compares the working tree, new files included, with the last commit that `REV` and `HEAD` share, and reads only the
`.rs` files under the root that differ, with the files that may declare their modules (`src/ui.rs`, `src/ui/mod.rs` and
`src/lib.rs` for `src/ui/list.rs`), which can say that a file is only for tests. Of a catalog it reads all when the change
touches a `.json` file in its directory, and otherwise nothing.

A finding is new when the files the change touches have more that say the same than they had. So text that only moved, to
another line, another file or a renamed one, isn't new. Of several that say the same, the ones on lines the change wrote
are reported. In a catalog, a finding is new when it says something that wasn't wrong with that key in that language
before; one that moved to another directory is new. `unused-key` isn't checked, because it needs all the code: a change
that removes the last use of a key passes. The summary counts everything in the changed files and says how many findings there aren't new. The clone
must reach the shared commit: a clone without it is exit code 2.

A change that touches no `.rs` file and no catalog under the root adds nothing: exit code 0, and stderr says so. A root where git has no
`.rs` file is exit code 2.

What it can get wrong, because it doesn't read the rest of the app: a function of the app named `text`, in a file the
change doesn't touch, is taken for Rune's, and so is a method `.label(id, title)` of the app's own in such a file. A comment
that silences the finding on such an id silences nothing in a run over the whole app, which reports the comment: an app that
runs both can't satisfy both with one. And a helper in such a file isn't known, so `t("Save")` in a changed view is a finding
only without `--base`. Files that git ignores are never part of a change.

On mek's repository (`80cf35d`, 657 files), which has no catalog, a change that touches no `.rs` file under `app` is answered in 9 ms, or 16 ms
right after a checkout, when git reads each `.rs` and `.json` file again; a change of one view (`38ffffb`) in 77 ms, or 93 ms. Each is
the median of 21 runs of a release build on a 4-vCPU Intel Xeon at 2.10 GHz (Linux VM), 2026-12-25, of
`rune-i18n-lint app --base HEAD^` with that commit checked out.

### An app with old findings: `--baseline FILE`

```json
{
  "src/footer.rs": 1,
  "src/toolbar.rs": 2
}
```

An app that adopts the rule late stores how many `untranslated-text` findings each file has, a number that may only go
down. `--write-baseline FILE` writes it: each file's path under the root, which must be a directory, sorted, without the
files that have none. It accepts whatever it finds, so read its diff.

With `--baseline FILE`, a file with more findings than its entry fails, and a file without an entry has 0. All its
`untranslated-text` findings are listed, because a count can't tell which one is new, and stderr says
`src/footer.rs: 2 over the baseline of 1`. So text that moves within its file passes, and text that moves to another file
fails there. A file with fewer passes, and stderr says `src/toolbar.rs: 1 under the baseline of 2: lower it`;
`--strict-baseline` fails then too, so that each entry is always the count of now. The summary counts the findings within
the baseline apart from the new ones.

A baseline accepts only `untranslated-text`: a finding of any other rule fails as without it. A baseline that isn't there,
or isn't such a file, is exit code 2.

`baseline = "i18n-baseline.json"` in the `--config` file is the same as the flag, with the path from that file's directory;
the flag goes before it. `--base` reports what a change adds, whatever the baseline: it takes no `--baseline`, and doesn't
read the config file's.

### Other names: `--config FILE`

```toml
# Functions of Rune's crate. The default is ["text"].
builders = ["text", "headline"]
# Methods. The default is ["label", "help", "placeholder", "description"].
methods = ["label", "caption"]
```

A list replaces Rune's; one that is left out stays Rune's. Of a name that isn't Rune's, only the first argument is text. A
name the file doesn't know, or a file that names no builder, is exit code 2. No file is looked for: only `--config` reads
one. With `--base`, both sides are read with the file as it is now.

An app with a catalog that isn't `rune-i18n`'s names its lookups in the same file:

```toml
lookups = [
  # c.text(k::ADD_TODO): the first argument is the key, a name in `k`.
  { method = "text", key = 0, from = "k::*" },
  # Catalog::text(c, ADD_TODO), known by the end of its path.
  { function = "Catalog::text", key = 1 },
]
```

`key` is the number of the argument that is the key, from 0, which is also the default; what a method is called on isn't
counted. An argument of a text builder that is such a call with its key in sight, or one in each branch of an `if` or a
`match`, isn't "not read": the summary counts it as `from a catalog`. These are keys in sight:

- a path, such as `k::ADD_TODO` or `ADD_TODO`. A name alone that begins with a lower-case letter is a variable, so its
  argument stays not read;
- a string literal, which `untranslated-text` passes over as a key, wherever the lookup stands in the argument;
- with `from`, only a path as the code writes it that has one name after that one: `k::*` is `k::ADD_TODO` and
  `crate::k::ADD_TODO`, not `k::todo::ADD`, an imported `ADD_TODO` or a literal.

A method is known by its name alone, whatever it is called on. The three rules on catalogs read only `rune-i18n`'s, so they say
nothing about these keys.

Files that never ship, such as a component gallery or an example, are left out in the same file:

```toml
exclude = ["src/gallery/**", "examples/**"]
```

A glob is a whole path from the root, with `/`: `*` is any part of a name, `?` is one character, and `**` alone between two
`/` is any number of directories. The `.rs` files they match aren't read, so one that doesn't parse is no error and a key
that only they name is an `unused-key`; nor is a catalog whose `locales.json` they match. The summary counts them:
`2 files excluded`. A glob that matches no file is a finding named `exclude`, at its line in the config file, so that a
renamed directory isn't checked again without a word. A glob of another form is exit code 2, and so is a root with every
`.rs` file excluded. A root that is one file is read whatever `exclude` says. With `--base`, the files are left out before and
after the change, so text that leaves one is new; whether each glob matches a file isn't checked, because that needs all
the files.

### What it doesn't see

These it doesn't see, and doesn't count:

- files it doesn't read, beside those that `exclude` names: in a hidden directory, in `node_modules`, in a `target` or `vendor` directory outside `src`,
  behind a link to a directory, or named by `include!`;
- text given to another builder of Rune's that `--config` doesn't name (`text_static`, `text_fmt`, `rich`, `.label_static()`, `.description_static()`) or
  of another crate (`Cell::text("OK")`);
- a builder that isn't called with its text there: `.map(text)`, `El::label(row(), "Save")`;
- text given to a helper that doesn't return an element itself (`-> Option<El>`), or to a method of the app called on an
  element: `row().badge("New")`.

On mek's `app` crate (mek at `eddb23b`, 38 files, 15,865 lines) it finds 449 untranslated texts among 551 literals from
755 calls of text builders and helpers; 92 literals have no letter, 1 is like an identifier, 9 are given to code it doesn't
follow, 441 arguments aren't read, 147 of those in part, and 1 macro definition isn't read. mek doesn't use `rune-i18n`, so
it has no keys. Of 50 findings taken evenly, 44 are text of the interface; 6 are arguably wrong: the content of mek's sample
data (an issue's text, a review comment, a change's title, a task, a line of code, an agent's name), which the app would show
as it comes. That is 12 %. A run with all four rules takes 0.22 s, the median of 21 runs of a release build on a 4-vCPU Intel Xeon at 2.10 GHz (Linux
VM), 2026-12-25, `time rune-i18n-lint app` in mek's checkout.

The three rules after it find 3 more there: the zeros in front of seconds and cents in one template
(`surfaces/queue.rs:59`), a list joined with `", "` (`ui.rs:711`) and one with `"; "`, given to a helper
(`surfaces/change.rs:133`), all right. They miss mek's plurals by hand, each in a variable or a closure (`ui.rs:1208`, `surfaces/inbox.rs:561`,
`surfaces/people.rs:110` and `:116`).

## What it will answer

Rune has a translation library, `rune-i18n`: message catalogs, plurals, numbers, dates and lists for each language, and
a fake language (`en-XA`) that shows untranslated text once the app runs. rune-i18n-lint reads the views' source and the
catalogs, so the same mistakes show before anything is built:

- text a person reads, written in the code instead of a catalog: `text`, `.label()`, `.help()`, `.placeholder()`,
  `.description()` (built: `untranslated-text`);
- a sentence glued together from pieces, which another language orders differently (built: `glued-sentence`);
- a plural chosen by hand, `if n == 1` (built: `hand-plural`);
- a number, date or list formatted by hand (built: `hand-format`);
- a `{{name}}` in a translation that the source message doesn't have, or the other way round (built: `placeholder-mismatch`);
- a key no code uses, and a key a language lacks (built: `unused-key`, `missing-key`).

It won't say whether a translation is right, or whether it fits: the second needs the rendered app.

## Build

```bash
cargo build --release
```

## Exit codes

| Code | Means |
| --- | --- |
| 0 | Every file it looks at (see above) was read and no rule found anything (`--base`: only what the change touches, and nothing new, `--strings`: the literals were listed, `--not-read`: what isn't read, `--baseline`: no file over its entry and nothing from another rule, `--write-baseline`: it was written) |
| 1 | At least one finding that no baseline accepts, or with `--strict-baseline` a file under its entry |
| 2 | No answer: no root given, no `.rs` file or every one excluded, no text builder outside tests, a file or a catalog that can't be read or parsed, which it names, a `--config` file or a baseline that is wrong, a `--base` that git can't compare with, or a list or a baseline that couldn't be written |

## License

[FSL-1.1-ALv2](LICENSE-FSL.md)
