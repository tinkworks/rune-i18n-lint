# rune-i18n-lint

Finds translation mistakes in [Rune](https://github.com/anomalyco/rune) views from their source, without building the app.

**Status:** nothing is checked yet. The command exits with 2 and says so. The plan is in [AGENTS.md](AGENTS.md).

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
| 2 | No answer. Today, always, except for `--help` and `--version` |

## License

[FSL-1.1-ALv2](LICENSE-FSL.md)
