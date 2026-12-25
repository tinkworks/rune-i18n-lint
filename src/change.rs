//! What a change adds, for `--base REV`: the files it touches, as they are and as they were, and which findings are new.
//!
//! Nothing here knows a rule or what a catalog is, so that rune-a11y-lint can have it for its own `--base`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use rune_a11y_lint::{Names, Tree, read_files};

use crate::files::{Glob, excluded};

/// Each file with its path under the root and its text.
type Files = Vec<(PathBuf, String)>;

/// The Rust files under a root that differ from a commit.
#[derive(Debug)]
pub(crate) struct Change {
    root: PathBuf,
    /// The directory git runs in: the root, or the one a root that is a file is in.
    dir: PathBuf,
    /// Where the change began: the last commit that REV and HEAD share.
    base: String,
    now: Files,
    was: Files,
    /// The blob each file that is there now was, by its path now.
    before: HashMap<PathBuf, String>,
    /// The files that aren't Rust: each path that is there now, or was, with the blob it was.
    others: BTreeMap<PathBuf, Option<String>>,
    /// The Rust files that aren't read, on either side.
    exclude: Vec<Glob>,
    /// How many of the files it touches those are.
    excluded: usize,
}

/// One file of `git diff --raw`: a path is there when that side is a plain file.
#[derive(Debug, PartialEq, Eq)]
struct Touched {
    was: Option<(PathBuf, String)>,
    now: Option<PathBuf>,
}

/// A finding, as much as [`Change::added`] needs.
pub(crate) struct Site {
    /// What it says, without its place.
    pub(crate) what: String,
    /// With the root, as in [`Tree::files`].
    pub(crate) file: PathBuf,
    pub(crate) line: usize,
}

impl Change {
    /// What differs under `root` between the working tree, new files included, and where it left `rev`: the Rust
    /// files but those that `exclude` matches, and those with the extension `also`, which [`Change::others`] gives. A root
    /// that is a file is read whatever `exclude` says.
    pub(crate) fn since(root: &Path, rev: &str, also: &str, exclude: &[Glob]) -> Result<Change, String> {
        let meta = std::fs::metadata(root).map_err(|e| format!("{}: {e}", root.display()))?;
        let (dir, only) = if meta.is_file() {
            let dir = root.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
            (dir.to_path_buf(), root.file_name().map(PathBuf::from))
        } else {
            (root.to_path_buf(), None)
        };
        // Git would take it for an option.
        if rev.is_empty() || rev.starts_with('-') {
            return Err(format!("--base {rev:?} isn't a commit"));
        }
        let base = git(&dir, &["merge-base", rev, "HEAD"], &[]).map_err(|why| {
            let why = if why.is_empty() { "it shares no commit with HEAD here: is the clone shallow?" } else { &why };
            format!("--base {rev}: {why}")
        })?;
        let base = String::from_utf8_lossy(&base).trim().to_string();
        // Only the files that matter: right after a checkout, git can't tell by its times that a file is as it was, and
        // reads each one it is asked about.
        let which = only.as_ref().map_or_else(|| ":(glob)**/*.rs".to_string(), |only| format!(":(literal){}", only.display()));
        let more = if only.is_some() { which.clone() } else { format!(":(glob)**/*.{also}") };
        let args = ["diff", "--raw", "-z", "--no-abbrev", "-M", "--relative", "--no-color", "--no-ext-diff", &base, "--", &which, &more];
        let raw = git(&dir, &args, &[])?;
        let mut touched = parse_raw(&String::from_utf8_lossy(&raw))?;
        let new = git(&dir, &["ls-files", "-z", "--others", "--exclude-standard", "--", &which, &more], &[])?;
        touched.extend(paths(&new).map(|p| Touched { was: None, now: Some(p) }));

        let exclude = if only.is_some() { &[] } else { exclude };
        let rust = |p: &Path| only.as_ref().map_or_else(|| is_read(p, "rs"), |only| p == only);
        let wanted = |p: &Path| rust(p) && !excluded(exclude, p);
        let other = |p: &Path| only.is_none() && is_read(p, also);
        let mut others = BTreeMap::new();
        let mut now = Vec::new();
        let mut blobs = Vec::new();
        let mut before = HashMap::new();
        let mut left_out = HashSet::new();
        for t in touched {
            let sides = t.now.iter().chain(t.was.iter().map(|(p, _)| p));
            left_out.extend(sides.filter(|p| rust(p) && excluded(exclude, p)).cloned());
            if let Some(path) = t.now.as_ref().filter(|p| other(p)) {
                others.entry(path.clone()).or_insert(None);
            }
            if let Some((path, blob)) = t.was.as_ref().filter(|(p, _)| other(p)) {
                others.insert(path.clone(), Some(blob.clone()));
            }
            let was = t.was.filter(|(p, _)| wanted(p));
            let path = t.now.filter(|p| wanted(p) && !dir.join(p).is_dir());
            if let (Some((_, blob)), Some(path)) = (&was, &path) {
                before.insert(path.clone(), blob.clone());
            }
            blobs.extend(was);
            now.extend(path);
        }
        now.sort();
        blobs.sort();
        if now.is_empty() {
            let tracked = git(&dir, &["ls-files", "-z", "--cached", "--", &which], &[])?;
            let mut tracked = paths(&tracked).filter(|p| rust(p)).peekable();
            if tracked.peek().is_none() && left_out.is_empty() {
                return Err(format!("{}: git has no .rs file there", root.display()));
            }
            if !tracked.any(|p| wanted(&p)) {
                return Err(format!("{}: every .rs file is excluded", root.display()));
            }
        }
        let now = now.into_iter().map(|p| on_disk(&dir, &p).map(|text| (p, text))).collect::<Result<_, _>>()?;
        let was = contents(&dir, blobs)?;
        let (exclude, excluded) = (exclude.to_vec(), left_out.len());
        Ok(Change { root: root.to_path_buf(), dir, base, now, was, before, others, exclude, excluded })
    }

    /// The first characters of the commit it is compared with.
    pub(crate) fn base(&self) -> &str {
        self.base.get(..10).unwrap_or(&self.base)
    }

    /// How many Rust files it changed or added.
    pub(crate) fn files(&self) -> usize {
        self.now.len()
    }

    /// How many of the Rust files it touches aren't read.
    pub(crate) fn excluded(&self) -> usize {
        self.excluded
    }

    /// The files that aren't Rust and are, or were, there, each with the root.
    pub(crate) fn others(&self) -> impl Iterator<Item = PathBuf> {
        self.others.keys().map(|p| self.root.join(p))
    }

    /// Whether `path` is under the root.
    pub(crate) fn holds(&self, path: &Path) -> bool {
        path.starts_with(&self.root)
    }

    /// The text of a file that isn't Rust as it was, or `None` when it wasn't there. `path` is with the root.
    pub(crate) fn text_before(&self, path: &Path) -> Result<Option<String>, String> {
        match path.strip_prefix(&self.root).ok().and_then(|p| self.others.get(p)) {
            Some(None) => Ok(None),
            Some(Some(blob)) => {
                let text = git(&self.dir, &["cat-file", "blob", blob], &[]).map_err(|why| format!("{}: {why}", path.display()))?;
                String::from_utf8(text).map(Some).map_err(|_| format!("{}: wasn't UTF-8 text", path.display()))
            }
            // The change doesn't touch it.
            None => match std::fs::read_to_string(path) {
                Ok(text) => Ok(Some(text)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(format!("{}: {e}", path.display())),
            },
        }
    }

    /// The files it touches as they are.
    pub(crate) fn now(&self, names: &Names) -> Result<Tree, String> {
        self.read(&self.now, &HashSet::new(), names)
    }

    /// The files it touches as they were, the deleted ones too.
    pub(crate) fn was(&self, names: &Names) -> Result<Tree, String> {
        let since = self.now.iter().map(|(p, _)| p.as_path()).collect();
        self.read(&self.was, &since, names).map_err(|why| format!("{why}\nas of {}, which --base compares with", self.base()))
    }

    /// Reads `files`, and with them the files that may declare their modules: `#[cfg(test)] mod tests;` in one says that
    /// another is only for tests. Those aren't in the tree that is given back. `other` are files not to read as they are
    /// on disk, because they weren't so on this side.
    fn read(&self, files: &Files, other: &HashSet<&Path>, names: &Names) -> Result<Tree, String> {
        let mut all = files.clone();
        let mut seen: HashSet<PathBuf> = files.iter().map(|(p, _)| p.clone()).collect();
        // A root that is a file is read alone.
        if self.dir == self.root {
            for path in files.iter().flat_map(|(p, _)| declares(p)) {
                let left_out = other.contains(path.as_path()) || excluded(&self.exclude, &path);
                if !left_out && self.dir.join(&path).is_file() && seen.insert(path.clone()) {
                    let text = on_disk(&self.dir, &path)?;
                    all.push((path, text));
                }
            }
        } else {
            for (path, _) in &mut all {
                *path = PathBuf::new();
            }
        }
        let mut tree = read_files(all, names).map_err(|failure| {
            let under = if self.dir == self.root { format!("{}/", self.root.display()) } else { self.root.display().to_string() };
            failure.causes.iter().map(|c| format!("{under}{c}")).collect::<Vec<_>>().join("\n")
        })?;
        tree.files.truncate(files.len());
        tree.chains.retain(|c| c.place.file < files.len());
        tree.unread.retain(|u| u.place.file < files.len());
        for f in &mut tree.files {
            f.path = if self.dir == self.root { self.root.join(&f.path) } else { self.root.clone() };
        }
        Ok(tree)
    }

    /// For each finding of `now`, whether the change adds it. One that says the same as one of `was` was there already,
    /// wherever it is now: code that moved adds nothing. When there are more than there were, the ones on lines the
    /// change wrote are the new ones.
    pub(crate) fn added(&self, was: &[String], now: &[Site]) -> Result<Vec<bool>, String> {
        let mut old: HashMap<&str, usize> = HashMap::new();
        for what in was {
            *old.entry(what).or_default() += 1;
        }
        let mut same: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, s) in now.iter().enumerate() {
            same.entry(&s.what).or_default().push(i);
        }
        let mut added = vec![false; now.len()];
        let mut written: HashMap<&Path, Vec<(usize, usize)>> = HashMap::new();
        for (what, mut sites) in same {
            let old = old.get(what).copied().unwrap_or(0);
            let new = sites.len().saturating_sub(old);
            if new > 0 && old > 0 {
                let mut on_new_line = HashSet::new();
                for &i in &sites {
                    let Some(s) = now.get(i) else { continue };
                    if let std::collections::hash_map::Entry::Vacant(e) = written.entry(s.file.as_path()) {
                        e.insert(self.written(&s.file)?);
                    }
                    if written.get(s.file.as_path()).is_some_and(|w| w.iter().any(|(from, to)| (*from..*to).contains(&s.line))) {
                        on_new_line.insert(i);
                    }
                }
                sites.sort_by_key(|i| (!on_new_line.contains(i), std::cmp::Reverse(*i)));
            }
            for i in sites.into_iter().take(new) {
                if let Some(a) = added.get_mut(i) {
                    *a = true;
                }
            }
        }
        Ok(added)
    }

    /// The lines of a file that the change wrote, each range without its end.
    fn written(&self, file: &Path) -> Result<Vec<(usize, usize)>, String> {
        let path = if self.dir == self.root {
            file.strip_prefix(&self.root).unwrap_or(file)
        } else {
            Path::new(file.file_name().unwrap_or_default())
        };
        let Some(blob) = self.before.get(path) else { return Ok(vec![(0, usize::MAX)]) };
        // A file named `*.rs` is only that file.
        let path = format!(":(literal){}", path.display());
        let args = ["diff", "--no-color", "--no-ext-diff", "--no-textconv", "--text", "-U0", blob, "--", &path];
        Ok(hunks(&String::from_utf8_lossy(&git(&self.dir, &args, &[])?)))
    }
}

/// Runs git in `dir`, gives it `input`, and gives back what it printed, or what it said was wrong.
fn git(dir: &Path, args: &[&str], input: &[u8]) -> Result<Vec<u8>, String> {
    let failed = |e: std::io::Error| format!("git: {e}");
    let mut command = Command::new("git");
    command.arg("-C").arg(dir).args(args);
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(failed)?;
    let stdin = child.stdin.take();
    // Git answers while it is still being asked: with one thread, both could wait on a full pipe.
    let out = std::thread::scope(|s| {
        s.spawn(move || stdin.map(|mut to| to.write_all(input)));
        child.wait_with_output()
    });
    let out = out.map_err(failed)?;
    if out.status.success() { Ok(out.stdout) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

/// The paths of a list from `git ls-files -z`.
fn paths(list: &[u8]) -> impl Iterator<Item = PathBuf> {
    list.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| PathBuf::from(String::from_utf8_lossy(p).into_owned()))
}

/// `git diff --raw -z --no-abbrev`: `:100644 100644 <blob> <blob> M\0path\0`, and a second path after `R100`.
fn parse_raw(raw: &str) -> Result<Vec<Touched>, String> {
    let odd = || "git diff --raw: a line of a form that isn't known".to_string();
    let mut parts = raw.split('\0').filter(|p| !p.is_empty());
    let mut touched = Vec::new();
    while let Some(head) = parts.next() {
        let fields: Vec<&str> = head.trim_start_matches(':').split(' ').collect();
        let [mode_was, mode_now, blob, _, status] = fields.as_slice() else { return Err(odd()) };
        let path = PathBuf::from(parts.next().ok_or_else(odd)?);
        if status.starts_with('U') {
            return Err(format!("{}: isn't merged", path.display()));
        }
        // A copy leaves its source as it was: all of it is new.
        let copy = status.starts_with('C');
        let now = if copy || status.starts_with('R') { PathBuf::from(parts.next().ok_or_else(odd)?) } else { path.clone() };
        touched.push(Touched {
            // Not a link or a submodule.
            was: (mode_was.starts_with("100") && !copy).then(|| (path, (*blob).to_string())),
            now: (*mode_now != "000000" && *mode_now != "160000").then_some(now),
        });
    }
    Ok(touched)
}

/// The lines each hunk of a `git diff -U0` wrote: `@@ -4,0 +5,2 @@` is 5 and 6.
fn hunks(diff: &str) -> Vec<(usize, usize)> {
    let range = |line: &str| {
        let new = line.strip_prefix("@@ -")?.split(' ').nth(1)?.strip_prefix('+')?;
        let (from, count) = new.split_once(',').unwrap_or((new, "1"));
        let from: usize = from.parse().ok()?;
        Some((from, from.saturating_add(count.parse().ok()?)))
    };
    diff.lines().filter_map(range).collect()
}

/// The text of each of `blobs`.
fn contents(dir: &Path, blobs: Vec<(PathBuf, String)>) -> Result<Files, String> {
    if blobs.is_empty() {
        return Ok(Vec::new());
    }
    let ask: Vec<&str> = blobs.iter().flat_map(|(_, blob)| [blob.as_str(), "\n"]).collect();
    let out = git(dir, &["cat-file", "--batch"], ask.concat().as_bytes())?;
    let mut rest = out.as_slice();
    let mut files = Vec::new();
    for (path, blob) in blobs {
        // `<blob> blob <size>\n<text>\n`
        let text = (|| {
            let end = rest.iter().position(|b| *b == b'\n')?;
            let size: usize = std::str::from_utf8(rest.get(..end)?).ok()?.strip_prefix(&format!("{blob} blob "))?.parse().ok()?;
            let from = end.checked_add(1)?;
            let to = from.checked_add(size)?;
            let text = rest.get(from..to)?;
            rest = rest.get(to.checked_add(1)?..)?;
            Some(text)
        })();
        let text = text.ok_or_else(|| format!("{}: git doesn't have it as it was ({blob})", path.display()))?;
        let text = String::from_utf8(text.to_vec()).map_err(|_| format!("{}: wasn't UTF-8 text ({blob})", path.display()))?;
        files.push((path, text));
    }
    Ok(files)
}

fn on_disk(dir: &Path, path: &Path) -> Result<String, String> {
    let path = dir.join(path);
    std::fs::read(&path)
        .map_err(|e| format!("{}: {e}", path.display()))
        .and_then(|b| String::from_utf8(b).map_err(|_| format!("{}: isn't UTF-8 text", path.display())))
}

/// Whether the reader reads `path` when it reads the whole root: one with its extension, and in none of the directories that
/// [`rune_a11y_lint::read`] leaves out.
fn is_read(path: &Path, extension: &str) -> bool {
    let mut in_src = false;
    let dirs = path.parent().map_or_default(|p| p.components().collect::<Vec<_>>());
    path.extension().is_some_and(|e| e == extension)
        && dirs.iter().all(|c| {
            let name = c.as_os_str().to_string_lossy();
            let read = !name.starts_with('.') && (in_src || !matches!(&*name, "target" | "vendor" | "node_modules"));
            in_src |= name == "src";
            read
        })
}

/// Where the module of the file at `path`, or one around it, may be declared: for `src/ui/list.rs`, `src/ui.rs`,
/// `src/ui/mod.rs`, `src/lib.rs` and `src/main.rs`.
fn declares(path: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for dir in path.ancestors().skip(1) {
        found.extend(["mod.rs", "lib.rs", "main.rs"].map(|f| dir.join(f)));
        if dir.components().next_back().is_none_or(|c| c == Component::Normal("src".as_ref())) {
            break;
        }
        found.push(dir.with_extension("rs"));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(now: &[&str]) -> Change {
        let now = now.iter().map(|p| (PathBuf::from(p), String::new())).collect();
        Change {
            root: "app".into(),
            dir: "app".into(),
            base: "b".into(),
            now,
            was: Vec::new(),
            before: HashMap::new(),
            others: BTreeMap::new(),
            exclude: Vec::new(),
            excluded: 0,
        }
    }

    fn site(what: &str, file: &str, line: usize) -> Site {
        Site { what: what.into(), file: Path::new("app").join(file), line }
    }

    #[test]
    fn what_was_there_is_not_added_wherever_it_is_now() {
        let c = change(&["a.rs", "b.rs"]);
        let was = ["Save".to_string(), "Gone".to_string()];
        assert_eq!(c.added(&was, &[site("Save", "b.rs", 9), site("New", "a.rs", 1)]), Ok(vec![false, true]));
        assert_eq!(c.added(&was, &[site("Save", "a.rs", 1), site("Save", "b.rs", 1)]).map(|a| a.iter().filter(|a| **a).count()), Ok(1));
        assert_eq!(c.added(&[], &[site("Save", "a.rs", 1), site("Save", "a.rs", 2)]), Ok(vec![true, true]));
    }

    #[test]
    fn a_raw_diff_gives_both_sides() {
        let raw = concat!(
            ":100644 100644 aa 00 M\0src/a.rs\0:100644 100755 bb 00 R090\0old.rs\0new.rs\0:100644 000000 cc 00 D\0gone.rs\0",
            ":000000 100644 00 dd A\0added.rs\0:120000 100644 ee 00 T\0link.rs\0:100644 100644 ff 00 C100\0from.rs\0copy.rs\0"
        );
        let one = |was: Option<(&str, &str)>, now: Option<&str>| Touched {
            was: was.map(|(p, b)| (p.into(), b.into())),
            now: now.map(PathBuf::from),
        };
        assert_eq!(
            parse_raw(raw),
            Ok(vec![
                one(Some(("src/a.rs", "aa")), Some("src/a.rs")),
                one(Some(("old.rs", "bb")), Some("new.rs")),
                one(Some(("gone.rs", "cc")), None),
                one(None, Some("added.rs")),
                one(None, Some("link.rs")),
                one(None, Some("copy.rs")),
            ])
        );
        assert_eq!(parse_raw(""), Ok(Vec::new()));
        assert!(parse_raw(":000000 000000 00 00 U\0a.rs\0").is_err_and(|e| e.contains("isn't merged")));
        assert!(parse_raw(":100644 what\0a.rs\0").is_err());
    }

    #[test]
    fn a_hunk_gives_the_lines_it_wrote() {
        assert_eq!(hunks("--- a/x\n+++ b/x\n@@ -1,0 +2 @@ fn\n+n\n@@ -4,2 +6,3 @@\n@@ -9 +11,0 @@\n"), [(2, 3), (6, 9), (11, 11)]);
    }

    #[test]
    fn the_files_the_reader_leaves_out_are_no_part_of_a_change() {
        for path in ["a.rs", "src/ui/list.rs", "src/target/a.rs", "crates/x/src/vendor/a.rs"] {
            assert!(is_read(Path::new(path), "rs"), "{path}");
        }
        for path in ["a.txt", "src/rs", ".git/a.rs", "target/a.rs", "vendor/x/src/a.rs", "src/.x/a.rs"] {
            assert!(!is_read(Path::new(path), "rs"), "{path}");
        }
    }

    #[test]
    fn a_module_is_declared_above_it() {
        let found: Vec<String> = declares(Path::new("x/src/ui/list.rs")).iter().map(|p| p.display().to_string()).collect();
        assert_eq!(
            found,
            ["x/src/ui/mod.rs", "x/src/ui/lib.rs", "x/src/ui/main.rs", "x/src/ui.rs", "x/src/mod.rs", "x/src/lib.rs", "x/src/main.rs"]
        );
        assert_eq!(declares(Path::new("a.rs")).len(), 3);
    }
}
