# rune-i18n-lint

Finds translation mistakes in [Rune](https://github.com/anomalyco/rune) views from their source, without building the app.

**Status:** no rule yet. It lists the string literals given to text builders, the step every rule starts from. The plan
is in [AGENTS.md](AGENTS.md).

## Use

```bash
rune-i18n-lint app              # list the string literals given to text builders under app/
rune-i18n-lint app --not-read   # list the arguments of text builders that aren't only literals
```

A line is one literal, in the order of the files' paths and then as written: `src/ui.rs:14:16: label: "Save"`. A literal
that is an argument of a macro says so: `src/ui.rs:20:23: text: "{} items" in format!`. The text builders are `text`,
`.label()`, `.help()`, `.placeholder()` and `.description()`. A summary goes to stderr.

What happens to a literal:

| Where | |
| --- | --- |
| `text("Save")`, `.label(r#"Say "hi""#)` | listed |
| in each branch of an `if` or a `match` that is the argument | listed; the argument also counts as not read in part |
| in `format!` or another macro whose arguments are expressions | listed, with the macro's name; the argument counts as not read in part |
| in a constant or a variable: `text(SAVE)` | not listed; the argument counts as not read (tinkworks/rune-a11y-lint#18) |
| given to a helper that passes it to `text`: `t("Save")` | not listed; `text(s)` in the helper counts as not read (#19) |
| in a macro whose arguments aren't expressions | not read; stderr names the macro |
| in code only compiled for tests (`#[cfg(test)]`) | not listed; counted |

It reads the source with the reader of [rune-a11y-lint](https://github.com/tinkworks/rune-a11y-lint), so a builder is
Rune's by its name and import, and a function of the app named `text` isn't one.

These it doesn't see, and doesn't count:

- files it doesn't read: in a hidden directory, in `node_modules`, in a `target` or `vendor` directory outside `src`,
  behind a link to a directory, or named by `include!`;
- text given to another builder of Rune's (`text_static`, `text_fmt`, `rich`, `.label_static()`, `.description_static()`) or
  of another crate (`Cell::text("OK")`);
- a builder that isn't called with its text there: `.map(text)`, `El::label(row(), "Save")`.

On mek's `app` crate (mek at `eddb23b`, 38 files, 15,865 lines) it lists 118 literals from 173 calls of text builders;
114 arguments aren't read, 47 of those in part, and 1 macro definition isn't read. That takes 0.26 to 0.28 s over five
runs: a release build on a 4-vCPU Intel Xeon at 2.20 GHz (Linux VM), 2026-12-22, `time rune-i18n-lint app` in mek's
checkout.

## What it will answer

Rune has a translation library, `rune-i18n`: message catalogs, plurals, numbers, dates and lists for each language, and
a fake language (`en-XA`) that shows untranslated text once the app runs. rune-i18n-lint will read the views' source and
the catalogs, so the same mistakes show before anything is built:

- text a person reads, written in the code instead of a catalog: `text`, `.label()`, `.help()`, `.placeholder()`,
  `.description()`;
- a sentence glued together from pieces, which another language orders differently;
- a plural chosen by hand (`if n == 1`);
- a number, date or list formatted by hand;
- a `{{name}}` in a translation that the source message doesn't have, or the other way round;
- a key no code uses, and a key a language lacks.

It won't say whether a translation is right, or whether it fits: the second needs the rendered app.

## Build

```bash
cargo build --release
```

## Exit codes

| Code | Means |
| --- | --- |
| 0 | Every file it looks at (see above) was read, and the literals were listed (`--not-read`: the arguments) |
| 2 | No answer: no root given, no `.rs` file, no text builder outside tests, a file that can't be read or parsed, which it names, or a list that couldn't be written |

## License

[FSL-1.1-ALv2](LICENSE-FSL.md)
