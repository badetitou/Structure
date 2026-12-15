//! The base side of a pull request from its head sources and unified diff,
//! without fetching the base: modified files are the head content with the
//! diff's hunks reverse-applied, deleted files are rebuilt from their removed
//! lines, renamed files go back to their old path, added files do not exist.
//!
//! Pure (no git, no I/O): it runs in the browser extension, where the diff is
//! GitHub's `application/vnd.github.diff` and the head sources come from the
//! head tarball.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::impact::FileChange;

/// How one file of the head differs on the base side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BaseFile {
    /// The file at `path` has this content on the base side.
    Content { path: String, content: String },
    /// The head file at `path` does not exist on the base side (added, or
    /// the new path of a rename).
    Absent { path: String },
}

/// What the diff says about the base side: one entry per path that differs
/// from the head, and the renames (`(old, new)`), a move-file hint.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BaseOverrides {
    pub files: Vec<BaseFile>,
    pub renames: Vec<(String, String)>,
}

impl BaseOverrides {
    /// The base sources: `head` with the overrides applied, sorted by path.
    pub fn apply(&self, head: &[(String, String)]) -> Vec<(String, String)> {
        let mut out: BTreeMap<&str, &str> =
            head.iter().map(|(p, c)| (p.as_str(), c.as_str())).collect();
        for f in &self.files {
            if let BaseFile::Absent { path } = f {
                out.remove(path.as_str());
            }
        }
        for f in &self.files {
            if let BaseFile::Content { path, content } = f {
                out.insert(path, content);
            }
        }
        out.into_iter()
            .map(|(p, c)| (p.to_string(), c.to_string()))
            .collect()
    }

    /// The paths whose content differs between base and head: changed,
    /// added, deleted, or either side of a rename.
    pub fn changed_paths(&self) -> BTreeSet<&str> {
        self.files
            .iter()
            .map(|f| match f {
                BaseFile::Content { path, .. } | BaseFile::Absent { path } => path.as_str(),
            })
            .collect()
    }
}

/// Why the base side cannot be rebuilt from the diff: the caller fetches the
/// base sources instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchError {
    /// A source file's diff carries no content (binary, truncated, quoted
    /// path the parser does not read).
    Incomplete { path: String, reason: String },
    /// A source file of the diff is not among the head files.
    MissingHead { path: String },
    /// A hunk does not match the head content.
    Mismatch { path: String, line: u32 },
}

impl fmt::Display for PatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PatchError::Incomplete { path, reason } => {
                write!(f, "the diff of {path} is incomplete ({reason})")
            }
            PatchError::MissingHead { path } => write!(f, "{path} is not among the head files"),
            PatchError::Mismatch { path, line } => {
                write!(
                    f,
                    "the diff of {path} does not apply to the head at line {line}"
                )
            }
        }
    }
}

impl std::error::Error for PatchError {}

/// One line of a hunk body: its kind (`' '`, `'-'`, `'+'`), its text without
/// the line terminator, and whether a newline follows it.
#[derive(Debug, Clone)]
struct HunkLine<'a> {
    kind: u8,
    text: &'a str,
    newline: bool,
}

#[derive(Debug, Clone)]
struct Hunk<'a> {
    /// 1-based start on the new side (0 when the new side is empty).
    new_start: u32,
    lines: Vec<HunkLine<'a>>,
}

#[derive(Debug, Default)]
struct FilePatch<'a> {
    old: Option<String>,
    new: Option<String>,
    rename_from: Option<String>,
    rename_to: Option<String>,
    copy: bool,
    added: bool,
    deleted: bool,
    binary: bool,
    quoted: bool,
    /// Path from the `diff --git a/X b/Y` line (`Y`), for headers-only entries.
    header: Option<String>,
    hunks: Vec<Hunk<'a>>,
}

impl FilePatch<'_> {
    fn is_added(&self) -> bool {
        self.added || self.old.as_deref() == Some("/dev/null")
    }

    fn is_deleted(&self) -> bool {
        self.deleted || self.new.as_deref() == Some("/dev/null")
    }

    /// Old (base) path, `None` for an added or copied file.
    fn old_path(&self) -> Option<String> {
        if self.copy || self.is_added() {
            return None;
        }
        self.rename_from
            .clone()
            .or_else(|| self.old.clone())
            .or_else(|| self.header.clone())
    }

    /// New (head) path, `None` for a deleted file.
    fn new_path(&self) -> Option<String> {
        if self.is_deleted() {
            return None;
        }
        self.rename_to
            .clone()
            .or_else(|| self.new.clone())
            .or_else(|| self.header.clone())
    }

    /// Path to name in errors.
    fn name(&self) -> String {
        self.new_path()
            .or_else(|| self.old_path())
            .unwrap_or_default()
    }
}

/// `p` without surrounding quotes (git quotes paths with special or
/// non-ASCII characters; their escapes stay, so such a path never matches a
/// head file, but its extension still says whether it is a source).
fn unquote(p: &str) -> &str {
    p.strip_prefix('"')
        .and_then(|q| q.strip_suffix('"'))
        .unwrap_or(p)
}

fn strip_side(p: &str, side: &str) -> String {
    let p = unquote(p.trim_end_matches('\t'));
    if p == "/dev/null" {
        return p.to_string();
    }
    p.strip_prefix(side).unwrap_or(p).to_string()
}

/// `@@ -os[,oc] +ns[,nc] @@` -> (oc, ns, nc); a missing count is 1.
fn hunk_header(line: &str) -> Option<(u32, u32, u32)> {
    fn side(t: &str) -> Option<(u32, u32)> {
        match t.split_once(',') {
            Some((s, c)) => Some((s.parse().ok()?, c.parse().ok()?)),
            None => Some((t.parse().ok()?, 1)),
        }
    }
    let mut it = line.split_whitespace().skip(1);
    let (_, oc) = side(it.next()?.strip_prefix('-')?)?;
    let (ns, nc) = side(it.next()?.strip_prefix('+')?)?;
    Some((oc, ns, nc))
}

/// Splits `text` into lines without their `\n` (a `\r` stays), and whether
/// the last one ends with a newline.
fn lines_of(text: &str) -> (Vec<&str>, bool) {
    if text.is_empty() {
        return (vec![], true);
    }
    let newline = text.ends_with('\n');
    let body = text.strip_suffix('\n').unwrap_or(text);
    (body.split('\n').collect(), newline)
}

fn parse(diff: &str) -> Vec<FilePatch<'_>> {
    let mut out: Vec<FilePatch<'_>> = Vec::new();
    let (lines, _) = lines_of(diff);
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let mut p = FilePatch::default();
            if rest.starts_with('"') {
                p.quoted = true;
            } else if let Some(idx) = rest.find(" b/") {
                p.header = Some(rest[idx + 3..].to_string());
            }
            out.push(p);
            continue;
        }
        let Some(cur) = out.last_mut() else { continue };
        if let Some(r) = line.strip_prefix("rename from ") {
            cur.rename_from = Some(unquote(r).to_string());
            cur.quoted |= r.starts_with('"');
        } else if let Some(r) = line.strip_prefix("rename to ") {
            cur.rename_to = Some(unquote(r).to_string());
            cur.quoted |= r.starts_with('"');
        } else if line.starts_with("new file mode ") {
            cur.added = true;
        } else if line.starts_with("deleted file mode ") {
            cur.deleted = true;
        } else if line.starts_with("copy from ") || line.starts_with("copy to ") {
            cur.copy = true;
        } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
            cur.binary = true;
        } else if let Some(p) = line.strip_prefix("--- ") {
            cur.quoted |= p.starts_with('"');
            cur.old = Some(strip_side(p, "a/"));
        } else if let Some(p) = line.strip_prefix("+++ ") {
            cur.quoted |= p.starts_with('"');
            cur.new = Some(strip_side(p, "b/"));
        } else if line.starts_with("@@ ") {
            let Some((mut rem_old, new_start, mut rem_new)) = hunk_header(line) else {
                continue;
            };
            let mut hunk = Hunk {
                new_start,
                lines: Vec::new(),
            };
            while (rem_old > 0 || rem_new > 0) && i < lines.len() {
                let body = lines[i];
                let kind = body.as_bytes().first().copied().unwrap_or(b' ');
                let kind = if kind == b' ' || body.is_empty() {
                    b' '
                } else {
                    kind
                };
                match kind {
                    b'\\' => {
                        if let Some(last) = hunk.lines.last_mut() {
                            last.newline = false;
                        }
                        i += 1;
                        continue;
                    }
                    b'+' => rem_new = rem_new.saturating_sub(1),
                    b'-' => rem_old = rem_old.saturating_sub(1),
                    b' ' => {
                        rem_old = rem_old.saturating_sub(1);
                        rem_new = rem_new.saturating_sub(1);
                    }
                    _ => break,
                }
                // An empty body line is an empty context line (some tools
                // trim its space).
                let text = body.get(1..).unwrap_or("");
                hunk.lines.push(HunkLine {
                    kind,
                    text,
                    newline: true,
                });
                i += 1;
            }
            // A "no newline" marker right after the last body line.
            if i < lines.len() && lines[i].starts_with('\\') {
                if let Some(last) = hunk.lines.last_mut() {
                    last.newline = false;
                }
                i += 1;
            }
            cur.hunks.push(hunk);
        }
    }
    out
}

fn join(lines: &[&str], newline: bool) -> String {
    let mut s = lines.join("\n");
    if newline && !lines.is_empty() {
        s.push('\n');
    }
    s
}

/// `head` with `hunks` reverse-applied: the old side.
fn reverse_apply(path: &str, head: &str, hunks: &[Hunk<'_>]) -> Result<String, PatchError> {
    let (head_lines, head_newline) = lines_of(head);
    let mismatch = |line: usize| PatchError::Mismatch {
        path: path.to_string(),
        line: line as u32,
    };
    let mut out: Vec<&str> = Vec::with_capacity(head_lines.len());
    // Whether the old side ends with a newline, when a hunk reaches its end.
    let mut tail_newline: Option<bool> = None;
    // Next head line (0-based) not yet copied.
    let mut next = 0usize;
    for h in hunks {
        // `+ns,0` (no new line) names the line before the hunk.
        let start = if h.lines.iter().all(|l| l.kind == b'-') {
            h.new_start as usize
        } else {
            h.new_start.saturating_sub(1) as usize
        };
        if start < next || start > head_lines.len() {
            return Err(mismatch(h.new_start as usize));
        }
        out.extend_from_slice(&head_lines[next..start]);
        let mut at = start;
        for l in &h.lines {
            if l.kind != b'-' {
                if head_lines.get(at) != Some(&l.text) {
                    return Err(mismatch(at + 1));
                }
                at += 1;
            }
            if l.kind != b'+' {
                out.push(l.text);
            }
        }
        if at == head_lines.len() {
            tail_newline = h
                .lines
                .iter()
                .rev()
                .find(|l| l.kind != b'+')
                .map(|l| l.newline);
        }
        next = at;
    }
    out.extend_from_slice(&head_lines[next..]);
    let newline = if next == head_lines.len() {
        tail_newline.unwrap_or(head_newline)
    } else {
        head_newline
    };
    Ok(join(&out, newline))
}

/// The removed lines of a deleted file's hunks: its whole old content.
fn deleted_content(hunks: &[Hunk<'_>]) -> String {
    let mut lines = Vec::new();
    let mut newline = true;
    for l in hunks.iter().flat_map(|h| &h.lines) {
        if l.kind == b'-' {
            lines.push(l.text);
            newline = l.newline;
        }
    }
    join(&lines, newline)
}

/// The base side of the head sources `head` (`(path, content)`) under the
/// unified `diff`. Only files for which `is_source` holds are rebuilt (on
/// either path); other entries of the diff are ignored, as are head files the
/// diff does not name.
pub fn base_overrides(
    head: &[(String, String)],
    diff: &str,
    is_source: &dyn Fn(&str) -> bool,
) -> Result<BaseOverrides, PatchError> {
    let texts: BTreeMap<&str, &str> = head.iter().map(|(p, c)| (p.as_str(), c.as_str())).collect();
    let mut out = BaseOverrides::default();
    for p in parse(diff) {
        let old = p.old_path();
        let new = p.new_path();
        let relevant = old.as_deref().is_some_and(is_source)
            || new.as_deref().is_some_and(is_source)
            || (p.quoted && old.is_none() && new.is_none());
        if !relevant {
            continue;
        }
        let incomplete = |reason: &str| PatchError::Incomplete {
            path: p.name(),
            reason: reason.to_string(),
        };
        if p.quoted {
            return Err(incomplete("quoted path"));
        }
        if p.binary {
            return Err(incomplete("binary"));
        }
        if let (Some(o), Some(n)) = (&old, &new)
            && o != n
        {
            out.renames.push((o.clone(), n.clone()));
        }
        // The new path is absent on the base side unless it is also the old one.
        if let Some(n) = &new
            && old.as_deref() != Some(n.as_str())
        {
            out.files.push(BaseFile::Absent { path: n.clone() });
        }
        let Some(old) = old else { continue };
        if !is_source(&old) {
            continue;
        }
        let content = match &new {
            None => {
                if p.hunks.is_empty() {
                    return Err(incomplete("deleted file without content"));
                }
                deleted_content(&p.hunks)
            }
            Some(n) => {
                let Some(text) = texts.get(n.as_str()) else {
                    return Err(PatchError::MissingHead { path: n.clone() });
                };
                if p.hunks.is_empty() {
                    if old == *n {
                        // Mode change only: same content.
                        continue;
                    }
                    (*text).to_string()
                } else {
                    reverse_apply(n, text, &p.hunks)?
                }
            }
        };
        out.files.push(BaseFile::Content { path: old, content });
    }
    Ok(out)
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// `line` with every whole-identifier occurrence of an old name of `pairs`
/// replaced by its new name, all pairs at once (longest old name first at a
/// position, so `a.b` wins over `a`).
fn substitute(line: &str, pairs: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(line.len());
    let mut prev: Option<char> = None;
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        let at_boundary = prev.is_none_or(|c| !is_ident(c));
        let hit = at_boundary
            .then(|| {
                pairs.iter().find(|(old, _)| {
                    rest.starts_with(old)
                        && rest[old.len()..]
                            .chars()
                            .next()
                            .is_none_or(|c| !is_ident(c))
                })
            })
            .flatten();
        match hit {
            Some((old, new)) => {
                out.push_str(new);
                prev = old.chars().last();
                i += old.len();
            }
            None => {
                let Some(c) = rest.chars().next() else { break };
                out.push(c);
                prev = Some(c);
                i += c.len_utf8();
            }
        }
    }
    out
}

/// Head-side lines (0-based) of `diff` whose change is exactly `pairs`
/// applied (`(old name, new name)`, e.g. the names of a rename): in a block
/// of removed then added lines with as many of each, the i-th added line is
/// explained when it differs from the i-th removed line and equals it with
/// every old name replaced by its new one. By head path.
pub fn substituted_lines(
    diff: &str,
    pairs: &[(String, String)],
) -> BTreeMap<String, BTreeSet<u32>> {
    let mut pairs: Vec<(&str, &str)> = pairs
        .iter()
        .filter(|(o, n)| !o.is_empty() && o != n)
        .map(|(o, n)| (o.as_str(), n.as_str()))
        .collect();
    pairs.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.cmp(b)));
    pairs.dedup_by(|a, b| a.0 == b.0);
    let mut out: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    if pairs.is_empty() {
        return out;
    }
    for p in parse(diff) {
        let Some(path) = p.new_path() else { continue };
        for h in &p.hunks {
            let mut n = h.new_start.saturating_sub(1);
            let mut removed: Vec<&str> = Vec::new();
            let mut added: Vec<(u32, &str)> = Vec::new();
            let mut flush = |removed: &mut Vec<&str>, added: &mut Vec<(u32, &str)>| {
                if removed.len() == added.len() {
                    for (old, (line, new)) in removed.iter().zip(added.iter()) {
                        if old != new && substitute(old, &pairs) == *new {
                            out.entry(path.clone()).or_default().insert(*line);
                        }
                    }
                }
                removed.clear();
                added.clear();
            };
            for l in &h.lines {
                match l.kind {
                    b'-' => {
                        if !added.is_empty() {
                            flush(&mut removed, &mut added);
                        }
                        removed.push(l.text);
                    }
                    b'+' => {
                        added.push((n, l.text));
                        n += 1;
                    }
                    _ => {
                        flush(&mut removed, &mut added);
                        n += 1;
                    }
                }
            }
            flush(&mut removed, &mut added);
        }
    }
    out
}

/// `changes` split into the lines `explained` does not cover (kept) and
/// those it covers, by file. A change with no lines (the whole file) is
/// explained only when `line_count` gives the file's length and every line
/// is covered. Files with nothing left are dropped from each side.
pub fn split_changes(
    changes: &[FileChange],
    explained: &BTreeMap<String, BTreeSet<u32>>,
    line_count: &dyn Fn(&str) -> Option<u32>,
) -> (Vec<FileChange>, Vec<FileChange>) {
    let mut kept = Vec::new();
    let mut covered = Vec::new();
    for c in changes {
        let Some(lines) = explained.get(&c.file) else {
            kept.push(c.clone());
            continue;
        };
        if c.lines.is_empty() {
            let whole = line_count(&c.file).is_some_and(|n| (0..n).all(|l| lines.contains(&l)));
            if whole { &mut covered } else { &mut kept }.push(c.clone());
            continue;
        }
        let mut k = FileChange {
            file: c.file.clone(),
            lines: vec![],
        };
        let mut x = k.clone();
        for &(start, end) in &c.lines {
            let mut run: Option<(u32, bool)> = None;
            for l in start..end {
                let e = lines.contains(&l);
                match run {
                    Some((s, re)) if re != e => {
                        if re { &mut x } else { &mut k }.lines.push((s, l));
                        run = Some((l, e));
                    }
                    None => run = Some((l, e)),
                    _ => {}
                }
            }
            if let Some((s, re)) = run {
                if re { &mut x } else { &mut k }.lines.push((s, end));
            }
        }
        if !k.lines.is_empty() {
            kept.push(k);
        }
        if !x.lines.is_empty() {
            covered.push(x);
        }
    }
    (kept, covered)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(p: &str) -> bool {
        p.ends_with(".java")
    }

    fn f(p: &str, c: &str) -> (String, String) {
        (p.to_string(), c.to_string())
    }

    fn base(head: &[(String, String)], diff: &str) -> Vec<(String, String)> {
        base_overrides(head, diff, &src).unwrap().apply(head)
    }

    #[test]
    fn modified_file_is_reverse_patched() {
        let head = vec![f("A.java", "a\nB\nc\nd\ne\nF\ng\n"), f("Z.java", "z\n")];
        let diff = "diff --git a/A.java b/A.java\nindex 1..2 100644\n--- a/A.java\n+++ b/A.java\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n@@ -5,3 +5,3 @@\n e\n-f\n+F\n g\n";
        assert_eq!(
            base(&head, diff),
            [f("A.java", "a\nb\nc\nd\ne\nf\ng\n"), f("Z.java", "z\n")]
        );
    }

    #[test]
    fn insertions_and_deletions_change_line_counts() {
        let head = vec![f("A.java", "1\n2\nnew1\nnew2\n3\n5\n")];
        let diff = "diff --git a/A.java b/A.java\n--- a/A.java\n+++ b/A.java\n@@ -1,4 +1,6 @@\n 1\n 2\n+new1\n+new2\n 3\n-4\n 5\n";
        assert_eq!(base(&head, diff), [f("A.java", "1\n2\n3\n4\n5\n")]);
    }

    #[test]
    fn pure_deletion_hunk_at_start_and_end() {
        let head = vec![f("A.java", "b\nc\n")];
        let diff = "diff --git a/A.java b/A.java\n--- a/A.java\n+++ b/A.java\n@@ -1 +0,0 @@\n-a\n@@ -4 +2,0 @@\n-d\n";
        assert_eq!(base(&head, diff), [f("A.java", "a\nb\nc\nd\n")]);
    }

    #[test]
    fn added_deleted_and_renamed_files() {
        let head = vec![
            f("New.java", "n\n"),
            f("p/B.java", "x\nY\n"),
            f("Same.java", "s\n"),
        ];
        let diff = "\
diff --git a/New.java b/New.java
new file mode 100644
--- /dev/null
+++ b/New.java
@@ -0,0 +1 @@
+n
diff --git a/Old.java b/Old.java
deleted file mode 100644
--- a/Old.java
+++ /dev/null
@@ -1,2 +0,0 @@
-o1
-o2
diff --git a/q/B.java b/p/B.java
similarity index 80%
rename from q/B.java
rename to p/B.java
--- a/q/B.java
+++ b/p/B.java
@@ -1,2 +1,2 @@
 x
-y
+Y
";
        let o = base_overrides(&head, diff, &src).unwrap();
        assert_eq!(
            o.renames,
            [("q/B.java".to_string(), "p/B.java".to_string())]
        );
        assert_eq!(
            o.apply(&head),
            [
                f("Old.java", "o1\no2\n"),
                f("Same.java", "s\n"),
                f("q/B.java", "x\ny\n"),
            ]
        );
        assert_eq!(
            o.changed_paths().into_iter().collect::<Vec<_>>(),
            ["New.java", "Old.java", "p/B.java", "q/B.java"]
        );
    }

    #[test]
    fn pure_rename_keeps_the_content() {
        let head = vec![f("b/A.java", "a\n")];
        let diff = "diff --git a/a/A.java b/b/A.java\nsimilarity index 100%\nrename from a/A.java\nrename to b/A.java\n";
        assert_eq!(base(&head, diff), [f("a/A.java", "a\n")]);
    }

    #[test]
    fn missing_final_newline_on_either_side() {
        // Head gained a final newline.
        let head = vec![f("A.java", "a\nb\n")];
        let diff = "diff --git a/A.java b/A.java\n--- a/A.java\n+++ b/A.java\n@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+b\n";
        assert_eq!(base(&head, diff), [f("A.java", "a\nb")]);
        // Head lost it.
        let head = vec![f("A.java", "a\nb")];
        let diff = "diff --git a/A.java b/A.java\n--- a/A.java\n+++ b/A.java\n@@ -1,2 +1,2 @@\n a\n-b\n+b\n\\ No newline at end of file\n";
        assert_eq!(base(&head, diff), [f("A.java", "a\nb\n")]);
    }

    #[test]
    fn crlf_lines_round_trip() {
        let head = vec![f("A.java", "a\r\nB\r\n")];
        let diff = "diff --git a/A.java b/A.java\n--- a/A.java\n+++ b/A.java\n@@ -1,2 +1,2 @@\n a\r\n-b\r\n+B\r\n";
        assert_eq!(base(&head, diff), [f("A.java", "a\r\nb\r\n")]);
    }

    #[test]
    fn non_sources_are_ignored() {
        let head = vec![f("A.java", "a\n")];
        let diff = "diff --git a/README.md b/README.md\n--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-x\n+y\nBinary files a/logo.png and b/logo.png differ\n";
        assert_eq!(base(&head, diff), head);
    }

    #[test]
    fn mismatch_missing_head_and_incomplete_are_errors() {
        let head = vec![f("A.java", "a\nX\n")];
        let diff = "diff --git a/A.java b/A.java\n--- a/A.java\n+++ b/A.java\n@@ -1,2 +1,2 @@\n a\n-b\n+B\n";
        assert_eq!(
            base_overrides(&head, diff, &src),
            Err(PatchError::Mismatch {
                path: "A.java".into(),
                line: 2
            })
        );
        let diff =
            "diff --git a/C.java b/C.java\n--- a/C.java\n+++ b/C.java\n@@ -1 +1 @@\n-c\n+C\n";
        assert_eq!(
            base_overrides(&head, diff, &src),
            Err(PatchError::MissingHead {
                path: "C.java".into()
            })
        );
        let diff = "diff --git a/A.java b/A.java\nindex 1..2 100644\nBinary files a/A.java and b/A.java differ\n";
        assert!(matches!(
            base_overrides(&head, diff, &src),
            Err(PatchError::Incomplete { .. })
        ));
        let diff = "diff --git a/D.java b/D.java\ndeleted file mode 100644\n";
        assert!(matches!(
            base_overrides(&head, diff, &src),
            Err(PatchError::Incomplete { .. })
        ));
    }

    #[test]
    fn quoted_source_paths_are_incomplete() {
        let head = vec![f("\u{e9}.java", "A\n")];
        let diff = "diff --git \"a/\\303\\251.java\" \"b/\\303\\251.java\"\n--- \"a/\\303\\251.java\"\n+++ \"b/\\303\\251.java\"\n@@ -1 +1 @@\n-a\n+A\n";
        assert!(matches!(
            base_overrides(&head, diff, &src),
            Err(PatchError::Incomplete { reason, .. }) if reason == "quoted path"
        ));
        let diff = "diff --git \"a/x y.java\" \"b/z \\303.java\"\nsimilarity index 100%\nrename from \"x y.java\"\nrename to \"z \\303.java\"\n";
        assert!(matches!(
            base_overrides(&head, diff, &src),
            Err(PatchError::Incomplete { .. })
        ));
        // A quoted path that is not a source is ignored.
        let diff = "diff --git \"a/\\303.md\" \"b/\\303.md\"\n--- \"a/\\303.md\"\n+++ \"b/\\303.md\"\n@@ -1 +1 @@\n-a\n+b\n";
        assert_eq!(base(&head, diff), head);
    }

    #[test]
    fn hunk_body_lines_that_look_like_headers() {
        let head = vec![f("A.java", "a\n++ x\nc\n")];
        let diff = "diff --git a/A.java b/A.java\n--- a/A.java\n+++ b/A.java\n@@ -1,3 +1,3 @@\n a\n--- y\n+++ x\n c\n";
        assert_eq!(base(&head, diff), [f("A.java", "a\n-- y\nc\n")]);
    }

    #[test]
    fn substitution_explains_renamed_call_sites_only() {
        let diff = "\
diff --git a/Ctl.java b/Ctl.java
--- a/Ctl.java
+++ b/Ctl.java
@@ -1,6 +1,6 @@
 class Ctl {
-  int a() { return svc.run(); }
-  int b() { return svc.run() + 1; }
+  int a() { return svc.execute(); }
+  int b() { return svc.execute() + 2; }
-  int c() { return rerun(); }
+  int c() { return execute(); }
   String s = \"run\";
@@ -10,2 +10,3 @@
 import com.acme.account.Svc;
+import com.acme.order.Svc;
 x
";
        let pairs = vec![
            ("run".to_string(), "execute".to_string()),
            ("com.acme.account".to_string(), "com.acme.order".to_string()),
        ];
        let got = substituted_lines(diff, &pairs);
        // Line 1 (a) is a pure rename; b also changed a constant; c renamed
        // another identifier; the import is an addition, not a change.
        assert_eq!(got.get("Ctl.java").cloned(), Some(BTreeSet::from([1])));
        assert_eq!(
            substitute(
                "import com.acme.account.Svc; // run",
                &[("com.acme.account", "com.acme.order"), ("run", "go")]
            ),
            "import com.acme.order.Svc; // go"
        );
        assert_eq!(
            substitute("prerun(run_x, run)", &[("run", "go")]),
            "prerun(run_x, go)"
        );
        assert!(substituted_lines(diff, &[]).is_empty());
    }

    #[test]
    fn changes_split_by_explained_lines() {
        let changes = vec![
            FileChange {
                file: "A.java".into(),
                lines: vec![(0, 4), (8, 9)],
            },
            FileChange {
                file: "B.java".into(),
                lines: vec![(2, 3)],
            },
            FileChange {
                file: "R.java".into(),
                lines: vec![],
            },
            FileChange {
                file: "S.java".into(),
                lines: vec![],
            },
        ];
        let explained = BTreeMap::from([
            ("A.java".to_string(), BTreeSet::from([1, 2, 8])),
            ("R.java".to_string(), BTreeSet::from([0, 1, 2])),
            ("S.java".to_string(), BTreeSet::from([0])),
        ]);
        let count = |f: &str| match f {
            "R.java" => Some(3),
            "S.java" => Some(2),
            _ => None,
        };
        let (kept, covered) = split_changes(&changes, &explained, &count);
        let lines = |v: &[FileChange]| -> Vec<(String, Vec<(u32, u32)>)> {
            v.iter()
                .map(|c| (c.file.clone(), c.lines.clone()))
                .collect()
        };
        assert_eq!(
            lines(&kept),
            [
                ("A.java".to_string(), vec![(0, 1), (3, 4)]),
                ("B.java".to_string(), vec![(2, 3)]),
                ("S.java".to_string(), vec![]),
            ]
        );
        assert_eq!(
            lines(&covered),
            [
                ("A.java".to_string(), vec![(1, 3), (8, 9)]),
                ("R.java".to_string(), vec![]),
            ]
        );
    }
}
