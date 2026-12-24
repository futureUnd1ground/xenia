mod session;
pub use session::{
    DockPanel, Session, SessionLayout, SessionSnapshot, SessionView, SidePanel, SplitAxis,
    WorkspaceLayout, read_session, write_session,
};
pub use xenia_buffer::Rope;

use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs::{self, File, Metadata},
    io::{self, BufWriter, Write},
    ops::Range,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(head: usize) -> Self {
        Self { anchor: head, head }
    }
    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
}

#[derive(Clone, Debug)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

#[derive(Clone)]
struct Version {
    rope: Rope,
    selections: Vec<Selection>,
    id: u64,
    folds: Vec<Range<usize>>,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

impl From<Metadata> for Stamp {
    fn from(value: Metadata) -> Self {
        Self {
            len: value.len(),
            modified: value.modified().ok(),
        }
    }
}

fn stamp(path: &Path) -> io::Result<Option<Stamp>> {
    match fs::metadata(path) {
        Ok(meta) => Ok(Some(meta.into())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[derive(Clone, Debug)]
pub struct Change {
    pub old: Range<usize>,
    pub new_end: usize,
}

#[derive(Clone)]
pub struct Document {
    version: Version,
    revision: u64,
    change: Option<Change>,
    saved: Option<u64>,
    undo: VecDeque<(Version, usize)>,
    redo: Vec<(Version, usize)>,
    undo_cost: usize,
    path: Option<PathBuf>,
    title: String,
    disk: Option<Stamp>,
    eol: &'static str,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

pub fn absolute_path(path: &Path) -> io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    match fs::canonicalize(&path) {
        Ok(canonical) => Ok(canonical),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
                && let Ok(parent) = fs::canonicalize(parent)
            {
                return Ok(parent.join(name));
            }
            Ok(path)
        }
        Err(error) => Err(error),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum DiskState {
    #[default]
    Current,
    Modified,
    Missing,
}

#[derive(PartialEq)]
pub struct DiskWatch {
    path: PathBuf,
    expected: Option<Stamp>,
}

impl DiskWatch {
    pub fn state(&self) -> DiskState {
        match stamp(&self.path) {
            Ok(current) if current == self.expected => DiskState::Current,
            Ok(None) => DiskState::Missing,
            Ok(Some(_)) => DiskState::Modified,
            Err(_) => DiskState::Current,
        }
    }
}

impl Document {
    fn new(rope: Rope, title: String, path: Option<PathBuf>, disk: Option<Stamp>) -> Self {
        let start = rope.line_start(1);
        let eol = if start >= 2 && rope.line_range(0).end == start - 2 {
            "\r\n"
        } else {
            "\n"
        };
        Self {
            version: Version {
                rope,
                selections: vec![Selection::default()],
                id: 0,
                folds: vec![],
            },
            revision: 0,
            change: None,
            saved: Some(0),
            undo: VecDeque::new(),
            redo: vec![],
            undo_cost: 0,
            path,
            title,
            disk,
            eol,
        }
    }

    pub fn scratch(title: impl Into<String>, text: &str) -> Self {
        Self::new(Rope::from(text), title.into(), None, None)
    }

    pub fn open(path: &Path) -> io::Result<Self> {
        let path = absolute_path(path)?;
        let (rope, disk) = match File::open(&path) {
            Ok(file) => {
                let meta: Stamp = file.metadata()?.into();
                let rope = Rope::from_reader(file)?;
                if stamp(&path)?.as_ref() != Some(&meta) {
                    return Err(io::Error::other("file changed while it was being read"));
                }
                (rope, Some(meta))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => (Rope::default(), None),
            Err(error) => return Err(error),
        };
        Ok(Self::new(rope, path_title(&path), Some(path), disk))
    }

    pub fn disk_watch(&self) -> Option<DiskWatch> {
        Some(DiskWatch {
            path: self.path.clone()?,
            expected: self.disk.clone(),
        })
    }

    pub fn recovery_copy(&self) -> Self {
        let mut copy = Self::new(
            self.rope().clone(),
            format!("{} (unsaved copy)", self.title),
            None,
            None,
        );
        copy.saved = None;
        copy
    }

    pub fn rope(&self) -> &Rope {
        &self.version.rope
    }
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn selections(&self) -> &[Selection] {
        &self.version.selections
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn change(&self) -> Option<&Change> {
        self.change.as_ref()
    }
    pub fn dirty(&self) -> bool {
        self.saved != Some(self.version.id)
    }
    pub fn newline(&self) -> &'static str {
        self.eol
    }
    pub fn folds(&self) -> &[Range<usize>] {
        &self.version.folds
    }

    pub fn set_selections(&mut self, mut selections: Vec<Selection>) {
        selections.retain(|s| self.rope().is_boundary(s.anchor) && self.rope().is_boundary(s.head));
        if selections.is_empty() {
            selections.push(Selection::default());
        }
        let mut seen = std::collections::HashSet::new();
        selections.retain(|s| seen.insert((s.anchor, s.head)));
        self.version.selections = selections;
    }

    pub fn toggle_fold(&mut self, lines: Range<usize>) -> bool {
        if lines.start >= lines.end.saturating_sub(1) || lines.end > self.rope().lines() {
            return false;
        }
        let folds = &mut self.version.folds;
        if let Some(i) = folds.iter().position(|f| f.start == lines.start) {
            folds.remove(i);
        } else {
            folds.retain(|f| f.end <= lines.start || f.start >= lines.end);
            folds.push(lines);
            folds.sort_by_key(|f| f.start);
        }
        true
    }

    pub fn apply(&mut self, mut edits: Vec<Edit>) -> io::Result<bool> {
        edits.retain(|e| !e.range.is_empty() || !e.text.is_empty());
        if edits.is_empty() {
            return Ok(false);
        }
        edits.sort_by_key(|e| (e.range.start, e.range.end));
        let rope = self.rope();
        let mut previous: Option<&Range<usize>> = None;
        for edit in &edits {
            let range = &edit.range;
            if range.start > range.end
                || !rope.is_boundary(range.start)
                || !rope.is_boundary(range.end)
                || previous.is_some_and(|p| p.end > range.start || p.start == range.start)
            {
                return Err(invalid("overlapping edits or invalid UTF-8 positions"));
            }
            previous = Some(range);
        }

        let mut new_rope = rope.clone();
        let mut folds = self.version.folds.clone();
        for edit in edits.iter().rev() {
            let first = new_rope.line_of(edit.range.start);
            let last = new_rope.line_of(edit.range.end);
            let added = edit.text.bytes().filter(|&b| b == b'\n').count();
            folds.retain_mut(|fold| {
                if fold.end <= first {
                    return true;
                }
                if fold.start > last {
                    fold.start = fold.start - (last - first) + added;
                    fold.end = fold.end - (last - first) + added;
                    return true;
                }
                false
            });
            new_rope = new_rope.replace(edit.range.clone(), &edit.text).unwrap();
        }

        let mut removed = 0;
        let mut inserted = 0;
        let selections = edits
            .iter()
            .map(|edit| {
                let caret = edit.range.start - removed + inserted + edit.text.len();
                removed += edit.range.len();
                inserted += edit.text.len();
                Selection::caret(caret)
            })
            .collect();

        let start = edits[0].range.start;
        let old_end = edits.last().unwrap().range.end;
        self.change = Some(Change {
            old: start..old_end,
            new_end: old_end - removed + inserted,
        });
        self.revision += 1;
        let before = std::mem::replace(
            &mut self.version,
            Version {
                rope: new_rope,
                selections,
                id: self.revision,
                folds,
            },
        );
        let cost = inserted.saturating_add(removed);
        self.undo_cost = self.undo_cost.saturating_add(cost);
        self.undo.push_back((before, cost));
        while self.undo.len() > 1 && (self.undo.len() > 512 || self.undo_cost > 96 * 1024 * 1024) {
            if let Some((_, cost)) = self.undo.pop_front() {
                self.undo_cost -= cost;
            }
        }
        self.redo.clear();
        Ok(true)
    }

    pub fn edit_selections(
        &mut self,
        input: &str,
        backward: bool,
        forward: bool,
    ) -> io::Result<bool> {
        let rope = self.rope();
        let mut ranges: Vec<_> = self
            .selections()
            .iter()
            .map(|s| {
                let range = s.range();
                if !range.is_empty() {
                    return range;
                }
                if backward {
                    return rope.prev_grapheme(range.start)..range.end;
                }
                if forward {
                    return range.start..rope.next_grapheme(range.end);
                }
                range
            })
            .collect();
        ranges.sort_by_key(|r| (r.start, r.end));
        let mut merged: Vec<Range<usize>> = Vec::new();
        for range in ranges {
            if let Some(last) = merged.last_mut()
                && (range.start < last.end || last.start == range.start)
            {
                last.end = last.end.max(range.end);
            } else {
                merged.push(range);
            }
        }
        self.apply(
            merged
                .into_iter()
                .map(|range| Edit {
                    range,
                    text: input.to_owned(),
                })
                .collect(),
        )
    }

    pub fn undo(&mut self) -> bool {
        if let Some((version, cost)) = self.undo.pop_back() {
            self.undo_cost -= cost;
            self.redo
                .push((std::mem::replace(&mut self.version, version), cost));
            self.revision += 1;
            self.change = None;
            return true;
        }
        false
    }

    pub fn redo(&mut self) -> bool {
        if let Some((version, cost)) = self.redo.pop() {
            self.undo_cost += cost;
            self.undo
                .push_back((std::mem::replace(&mut self.version, version), cost));
            self.revision += 1;
            self.change = None;
            return true;
        }
        false
    }

    pub fn prepare_save(&self, destination: Option<&Path>) -> io::Result<Save> {
        let path = destination
            .map(absolute_path)
            .transpose()?
            .or_else(|| self.path.clone())
            .ok_or_else(|| invalid("choose a path with Save As"))?;
        let expected = if self.path.as_ref() == Some(&path) {
            self.disk.clone()
        } else {
            None
        };
        Ok(Save {
            path,
            expected,
            version: self.version.id,
            rope: self.rope().clone(),
        })
    }

    pub fn complete_save(&mut self, result: Saved) {
        self.title = path_title(&result.path);
        self.path = Some(result.path);
        self.disk = Some(result.disk);
        self.saved = Some(result.version);
    }
}

fn path_title(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub struct Save {
    path: PathBuf,
    expected: Option<Stamp>,
    version: u64,
    rope: Rope,
}

pub struct Saved {
    path: PathBuf,
    disk: Stamp,
    version: u64,
}

impl Save {
    pub fn snapshot(&self) -> (&Path, &Rope) {
        (&self.path, &self.rope)
    }

    pub fn write(self) -> io::Result<Saved> {
        let parent = self
            .path
            .parent()
            .ok_or_else(|| invalid("no parent directory"))?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        if let Some(meta) = fs::metadata(&self.path)
            .ok()
            .filter(|_| self.expected.is_some())
        {
            temporary.as_file().set_permissions(meta.permissions())?;
        }
        write_rope(&self.rope, temporary.as_file_mut())?;
        if stamp(&self.path)? != self.expected {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "destination changed on disk; use Save As",
            ));
        }
        let file = if self.expected.is_none() {
            temporary.persist_noclobber(&self.path)
        } else {
            temporary.persist(&self.path)
        }?;
        Ok(Saved {
            path: self.path,
            disk: file.metadata()?.into(),
            version: self.version,
        })
    }
}

fn write_rope(rope: &Rope, file: &mut File) -> io::Result<()> {
    let mut buffer = BufWriter::new(&mut *file);
    rope.write_to(&mut buffer)?;
    buffer.flush()?;
    drop(buffer);
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multi_cursor_edits_are_one_reversible_revision() {
        let mut doc = Document::scratch("x", "☃aaa\nxyz");
        doc.set_selections(vec![Selection { anchor: 3, head: 5 }, Selection::caret(9)]);
        doc.edit_selections("🌙", false, false).unwrap();
        assert_eq!(doc.rope().slice(0..doc.rope().len()), "☃🌙a\nxy🌙z");
        assert!(doc.undo());
        assert!(!doc.dirty());
        assert_eq!(doc.selections()[0].range(), 3..5);
        assert!(doc.redo());
        assert!(doc.dirty());
    }

    #[test]
    fn failed_transactions_and_external_conflicts_preserve_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test");
        fs::write(&path, "🦀 text").unwrap();
        let mut doc = Document::open(&path).unwrap();
        assert!(
            doc.apply(vec![Edit {
                range: 1..2,
                text: "x".into()
            }])
            .is_err()
        );
        assert_eq!(doc.revision(), 0);
        doc.edit_selections("x", false, false).unwrap();
        fs::write(&path, "external").unwrap();
        assert!(doc.prepare_save(None).unwrap().write().is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "external");
    }
}
