//! Which files under the root are read: the walk for them, and the `exclude` globs of the `--config` file, which leave out
//! what never ships.

use std::path::{Component, Path, PathBuf};

use rune_a11y_lint::{Names, Tree, read_files};

use crate::rules::{EXCLUDE, Finding};

/// Files by their path under the root: `src/gallery/**`. `*` is any part of a name and `?` one character of it, and `**`
/// any number of directories.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Glob {
    written: String,
    parts: Vec<String>,
    /// Where the `--config` file has it, from 1.
    line: usize,
    column: usize,
}

impl Glob {
    /// The error is why `written` isn't one.
    pub(crate) fn parse(written: &str, (line, column): (usize, usize)) -> Result<Glob, String> {
        let parts: Vec<String> = written.split('/').map(str::to_string).collect();
        let why = if written.starts_with('/') || parts.iter().any(|p| p == "." || p == "..") {
            "isn't from the root: `src/gallery/**`, without a `/` before it, `.` or `..`"
        } else if parts.iter().any(String::is_empty) {
            "names no file: all files in a directory are `src/gallery/**`"
        } else if written.contains(['[', ']', '{', '}', '\\', '!']) {
            "has a sign that isn't known: a glob has `*`, `?` and `**`, with `/` between names"
        } else if parts.iter().any(|p| p.contains("**") && p != "**") {
            "has a `**` beside other characters: it stands alone, as in `src/**/gallery.rs`"
        } else {
            return Ok(Glob { written: written.to_string(), parts, line, column });
        };
        Err(why.to_string())
    }

    /// Whether it matches the file at `path`, which is under the root.
    fn matches(&self, path: &Path) -> bool {
        let names: Vec<_> = path.components().filter(|c| *c != Component::CurDir).map(|c| c.as_os_str().to_string_lossy()).collect();
        wild(&self.parts, &names, |p| p == "**", |p, name| name_matches(p, name))
    }
}

/// Whether any of `globs` matches the file at `path`, which is under the root.
pub(crate) fn excluded(globs: &[Glob], path: &Path) -> bool {
    globs.iter().any(|g| g.matches(path))
}

fn name_matches(pattern: &str, name: &str) -> bool {
    let (pattern, name): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
    wild(&pattern, &name, |p| *p == '*', |p, c| *p == '?' || p == c)
}

/// Whether `pattern` matches all of `items`, where one that is `any` stands for any number of them and each other for
/// `one`. Only the last `any` is ever tried again, so many of them stay quick.
fn wild<P, T>(pattern: &[P], items: &[T], any: impl Fn(&P) -> bool, one: impl Fn(&P, &T) -> bool) -> bool {
    let (mut p, mut i, mut back) = (0, 0, None);
    while let Some(item) = items.get(i) {
        match pattern.get(p) {
            Some(x) if any(x) => {
                back = Some((p, i));
                p += 1;
            }
            Some(x) if one(x, item) => {
                p += 1;
                i += 1;
            }
            _ => {
                let Some((star, from)) = back else { return false };
                back = Some((star, from + 1));
                p = star + 1;
                i = from + 1;
            }
        }
    }
    pattern.iter().skip(p).all(any)
}

/// What the globs left out of one run.
pub(crate) struct Excluded<'g> {
    globs: &'g [Glob],
    /// For each glob, whether it matched a file.
    matched: Vec<bool>,
    /// How many files weren't read.
    pub(crate) files: usize,
}

impl<'g> Excluded<'g> {
    pub(crate) fn by(globs: &'g [Glob]) -> Excluded<'g> {
        Excluded { globs, matched: vec![false; globs.len()], files: 0 }
    }

    /// Takes the files that a glob matches out of `paths`, which are with the root.
    pub(crate) fn take_from(&mut self, paths: &mut Vec<PathBuf>, root: &Path) {
        paths.retain(|path| {
            let path = path.strip_prefix(root).unwrap_or(path);
            let mut out = false;
            for (glob, matched) in self.globs.iter().zip(&mut self.matched) {
                if glob.matches(path) {
                    *matched = true;
                    out = true;
                }
            }
            self.files += usize::from(out);
            !out
        });
    }

    /// Each glob that matched nothing, a finding in the file `config`: what it left out may have a new name, and be read.
    pub(crate) fn unmatched(&self, config: &Path, root: &Path) -> Vec<Finding> {
        let unmatched = self.globs.iter().zip(&self.matched).filter(|(_, matched)| !**matched);
        let finding = |g: &Glob| Finding {
            rule: EXCLUDE,
            file: config.to_path_buf(),
            line: g.line,
            column: g.column,
            message: format!("{:?} matches no .rs file and no catalog under {}: correct or remove it", g.written, root.display()),
        };
        unmatched.map(|(g, _)| finding(g)).collect()
    }

    /// The Rust files under `root`, or `root` itself when it is a file, but those a glob matches.
    pub(crate) fn read(&mut self, root: &Path, names: &Names) -> Result<Tree, String> {
        if self.globs.is_empty() || !root.is_dir() {
            return rune_a11y_lint::read(root, names).map_err(|why| why.to_string());
        }
        // A link to a directory isn't followed.
        let rust = |path: &Path| path.extension().is_some_and(|e| e == "rs") && !path.is_dir();
        let mut paths = under(root, &rust).map_err(|causes| causes.join("\n"))?;
        self.take_from(&mut paths, root);
        if paths.is_empty() {
            let why = if self.files == 0 { "no .rs file" } else { "every .rs file is excluded" };
            return Err(format!("{}: {why}", root.display()));
        }
        let (mut files, mut causes) = (Vec::new(), Vec::new());
        for path in paths {
            match std::fs::read(&path).map(String::from_utf8) {
                Ok(Ok(text)) => files.push((path.strip_prefix(root).unwrap_or(&path).to_path_buf(), text)),
                Ok(Err(_)) => causes.push(format!("{}: isn't UTF-8 text", path.display())),
                Err(e) => causes.push(format!("{}: {e}", path.display())),
            }
        }
        if !causes.is_empty() {
            return Err(causes.join("\n"));
        }
        let from_root = |cause: &String| root.join(cause).display().to_string();
        let mut tree = read_files(files, names).map_err(|f| f.causes.iter().map(from_root).collect::<Vec<_>>().join("\n"))?;
        for f in &mut tree.files {
            f.path = root.join(&f.path);
        }
        Ok(tree)
    }
}

/// The files under the directory `root` that are `wanted`, in the order of their paths, from the directories the reader looks
/// in for Rust files. All or nothing: each cause names a directory.
pub(crate) fn under(root: &Path, wanted: &dyn Fn(&Path) -> bool) -> Result<Vec<PathBuf>, Vec<String>> {
    let (mut found, mut causes) = (Vec::new(), Vec::new());
    list(root, false, wanted, &mut found, &mut causes);
    found.sort();
    if causes.is_empty() { Ok(found) } else { Err(causes) }
}

fn list(dir: &Path, in_src: bool, wanted: &dyn Fn(&Path) -> bool, found: &mut Vec<PathBuf>, causes: &mut Vec<String>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => return causes.push(format!("{}: {e}", dir.display())),
    };
    for entry in entries {
        let (path, kind) = match entry.and_then(|e| Ok((e.path(), e.file_type()?))) {
            Ok(found) => found,
            Err(e) => {
                causes.push(format!("{}: {e}", dir.display()));
                continue;
            }
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if kind.is_dir() {
            if !name.starts_with('.') && (in_src || !matches!(name.as_str(), "target" | "vendor" | "node_modules")) {
                list(&path, in_src || name == "src", wanted, found, causes);
            }
        } else if wanted(&path) {
            found.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glob(written: &str) -> Glob {
        Glob::parse(written, (1, 1)).expect(written)
    }

    #[test]
    fn a_glob_matches_whole_paths() {
        for (written, path) in [
            ("src/gallery/**", "src/gallery/mod.rs"),
            ("src/gallery/**", "src/gallery/a/b.rs"),
            ("src/debug_panel.rs", "src/debug_panel.rs"),
            ("src/debug_*.rs", "src/debug_panel.rs"),
            ("**/gallery.rs", "gallery.rs"),
            ("**/gallery.rs", "a/b/gallery.rs"),
            ("crates/*/examples/**/v?.rs", "crates/ui/examples/x/y/v1.rs"),
            ("**/a/**/b.rs", "a/x/a/b.rs"),
            ("*a*b.rs", "xaab.rs"),
            ("src/é?.rs", "src/éü.rs"),
            ("**", "src/lib.rs"),
        ] {
            assert!(glob(written).matches(Path::new(path)), "{written} {path}");
        }
        for (written, path) in [
            ("src/gallery/**", "src/gallery.rs"),
            ("src/gallery/**", "app/src/gallery/mod.rs"),
            ("src/*", "src/gallery/mod.rs"),
            ("src/*.rs", "src/a.rsx"),
            ("gallery.rs", "src/gallery.rs"),
            ("src/?.rs", "src/ab.rs"),
            ("**/a/b.rs", "a/x/b.rs"),
        ] {
            assert!(!glob(written).matches(Path::new(path)), "{written} {path}");
        }
    }

    #[test]
    fn what_is_no_glob_says_why() {
        for (written, why) in [
            ("", "names no file"),
            ("examples/", "names no file"),
            ("src//a.rs", "names no file"),
            ("/src/a.rs", "isn't from the root"),
            ("./src/a.rs", "isn't from the root"),
            ("../a.rs", "isn't from the root"),
            ("src/{a,b}.rs", "a sign that isn't known"),
            ("!src/a.rs", "a sign that isn't known"),
            ("src/**.rs", "stands alone"),
        ] {
            assert!(Glob::parse(written, (1, 1)).is_err_and(|e| e.contains(why)), "{written}");
        }
    }

    /// Each file is counted once, and each glob that matches it has matched.
    #[test]
    fn a_file_two_globs_match_is_excluded_once() {
        let globs = ["src/a/**", "**/b.rs", "old/**"].map(glob);
        let mut excluded = Excluded::by(&globs);
        let mut paths = vec![PathBuf::from("app/src/a/b.rs"), PathBuf::from("app/src/c.rs")];
        excluded.take_from(&mut paths, Path::new("app"));
        assert_eq!((paths, excluded.files), (vec![PathBuf::from("app/src/c.rs")], 1));
        let found: Vec<String> = excluded.unmatched(Path::new("c.toml"), Path::new("app")).into_iter().map(|f| f.message).collect();
        assert_eq!(found, ["\"old/**\" matches no .rs file and no catalog under app: correct or remove it"]);
    }
}
