use crate::{Document, Editor, Job, PromptKind, Rope, Selection};
use sha2::{Digest, Sha256};
use similar::TextDiff;
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use veyra_core::DiskState;

const HISTORY_FILE_LIMIT: usize = 1024 * 1024;
const HISTORY_PER_FILE: usize = 10;
const HISTORY_TOTAL: u64 = 96 * 1024 * 1024;

#[derive(Default)]
pub(super) struct History {
    pub disk: HashMap<u64, DiskState>,
    pub checking: bool,
    pub list: Vec<(PathBuf, String)>,
    pub target: Option<(u64, u64)>,
    pub proposal: Option<(u64, u64, Rope)>,
}

pub(super) fn record(directory: &Path, path: &Path, revision: &Rope) -> io::Result<()> {
    if revision.len() > HISTORY_FILE_LIMIT {
        return Ok(());
    }
    let file_root = key(directory, path);
    let list = snapshots(directory, path)?;
    if let Some((latest, _)) = list.first()
        && let Ok(before) = fs::read(latest)
    {
        let equal =
            before.len() == revision.len() && revision.chunks().flat_map(str::bytes).eq(before);
        if equal {
            return Ok(());
        }
    }
    fs::create_dir_all(&file_root)?;
    let mut snapshot = tempfile::Builder::new()
        .prefix("edit-")
        .tempfile_in(&file_root)?;
    revision.write_to(snapshot.as_file_mut())?;
    snapshot.as_file().sync_all()?;
    snapshot.keep()?;
    for (path, _) in list.into_iter().skip(HISTORY_PER_FILE - 1) {
        let _ = fs::remove_file(path);
    }
    prune_total(directory)
}

fn key(directory: &Path, path: &Path) -> PathBuf {
    use std::fmt::Write as _;
    let mut sum = String::new();
    for byte in Sha256::digest(path.as_os_str().as_encoded_bytes()) {
        let _ = write!(sum, "{byte:02x}");
    }
    directory.join(sum)
}

fn entries(root: &Path) -> io::Result<Vec<(SystemTime, PathBuf, u64)>> {
    let list = match fs::read_dir(root) {
        Ok(list) => list,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(error) => return Err(error),
    };
    Ok(list
        .flatten()
        .filter_map(|entry| {
            if entry.file_type().ok()?.is_symlink()
                || !entry.file_name().to_str()?.starts_with("edit-")
            {
                return None;
            }
            let info = entry.metadata().ok()?;
            info.is_file().then(|| {
                (
                    info.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    entry.path(),
                    info.len(),
                )
            })
        })
        .collect())
}

pub(super) fn snapshots(directory: &Path, path: &Path) -> io::Result<Vec<(PathBuf, String)>> {
    let mut files = entries(&key(directory, path))?;
    files.sort_unstable_by_key(|item| std::cmp::Reverse(item.0));
    Ok(files
        .into_iter()
        .enumerate()
        .map(|(i, (time, path, length))| {
            let secs = time.elapsed().map_or(0, |time| time.as_secs());
            let age = if secs < 60 {
                format!("{secs}s ago")
            } else if secs < 3600 {
                format!("{}m ago", secs / 60)
            } else if secs < 86400 {
                format!("{}h ago", secs / 3600)
            } else {
                format!("{}d ago", secs / 86400)
            };
            (path, format!("{}    {age}    {} B", i + 1, length))
        })
        .collect())
}

fn prune_total(directory: &Path) -> io::Result<()> {
    let mut files = Vec::new();
    for item in fs::read_dir(directory)?.flatten() {
        if item.file_type()?.is_dir() {
            files.extend(entries(&item.path())?);
        }
    }
    let mut used = files.iter().map(|item| item.2).sum::<u64>();
    if used <= HISTORY_TOTAL {
        return Ok(());
    }
    files.sort_unstable_by_key(|item| item.0);
    for (_, path, len) in files {
        if used <= HISTORY_TOTAL {
            break;
        }
        fs::remove_file(path)?;
        used -= len;
    }
    Ok(())
}

pub(super) fn difference(path: &Path, before: &Rope, after: &Rope) -> io::Result<String> {
    if before.len().max(after.len()) > 4 * HISTORY_FILE_LIMIT {
        return Err(io::Error::other("Diff preview is limited to 4 MiB"));
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let before = before.slice(0..before.len());
    let after = after.slice(0..after.len());
    Ok(TextDiff::configure()
        .timeout(Duration::from_millis(180))
        .diff_lines(&before, &after)
        .unified_diff()
        .header(&name, &name)
        .to_string())
}

impl Editor {
    pub fn disk_state(&self, index: usize) -> DiskState {
        self.tabs
            .get(index)
            .and_then(|tab| self.history.disk.get(&tab.id))
            .copied()
            .unwrap_or_default()
    }

    pub(super) fn check_open_files(&mut self) {
        if self.history.checking {
            return;
        }
        let watches = self
            .tabs
            .iter()
            .filter_map(|tab| tab.document.disk_watch().map(|watch| (tab.id, watch)))
            .collect::<Vec<_>>();
        if !watches.is_empty() {
            self.history.checking = true;
            self.job(Job::CheckDisk(watches));
        }
    }

    pub(super) fn reload_from_disk(&mut self, compare: bool) {
        let tab = &self.tabs[self.active_tab()];
        if let Some(path) = tab.document.path() {
            let path = path.to_owned();
            let id = tab.id;
            let revision = tab.document.revision();
            if compare {
                self.job(Job::DiskDiff(path, tab.document.rope().clone()));
            } else {
                self.job(Job::Reload(path, id, revision));
            }
        }
    }

    pub(super) fn apply_reload(&mut self, id: u64, revision: u64, result: io::Result<Document>) {
        let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.id == id && tab.document.revision() == revision)
        else {
            return;
        };
        let mut document = match result {
            Ok(doc) => doc,
            Err(error) => {
                self.status = error.to_string();
                return;
            }
        };
        if let Some(position) = self.tabs[index].document.selections().first() {
            document.set_selections(vec![Selection::caret(
                document.rope().boundary_before_or_at(position.head),
            )]);
        }
        let backup = self.tabs[index]
            .document
            .dirty()
            .then(|| self.tabs[index].document.recovery_copy());
        self.invalidate_language(id);
        self.history.disk.remove(&id);
        self.tabs[index].document = document;
        if let Some(backup) = backup {
            self.insert_tab(backup);
            self.select_tab(index);
            self.status = "Reloaded disk version. Unsaved changes preserved in another tab.".into();
        } else {
            self.status = "Reloaded from disk".into();
        }
        self.workspace_changed();
    }

    pub(super) fn list_local_history(&mut self) {
        let tab = &self.tabs[self.active_tab()];
        if let Some(path) = tab.document.path() {
            self.history.target = Some((tab.id, tab.document.revision()));
            self.job(Job::HistoryList(
                self.profile.history_path(),
                path.to_owned(),
                tab.id,
            ));
        }
    }

    pub(super) fn view_history(&mut self, index: usize) {
        let Some((id, revision)) = self.history.target else {
            return;
        };
        let Some(tab) = self
            .tabs
            .iter()
            .find(|tab| tab.id == id && tab.document.revision() == revision)
        else {
            return;
        };
        if let Some((sample, _)) = self.history.list.get(index)
            && let Some(path) = tab.document.path()
        {
            self.job(Job::HistoryDiff(
                sample.clone(),
                path.to_owned(),
                id,
                revision,
                tab.document.rope().clone(),
            ));
        }
    }

    pub(super) fn apply_history(&mut self) {
        let Some((id, revision, rope)) = self.history.proposal.take() else {
            return;
        };
        let Some(tab) = self
            .tabs
            .iter()
            .position(|tab| tab.id == id && tab.document.revision() == revision)
        else {
            self.status = "Document changed since the history preview".into();
            return;
        };
        self.select_tab(tab);
        let range = 0..self.document().rope().len();
        let text = rope.slice(0..rope.len());
        match self.apply_edits(vec![crate::Edit { range, text }]) {
            Ok(_) => self.status = "Restored history into the buffer. Save to persist it.".into(),
            Err(error) => self.status = error.to_string(),
        }
    }

    pub(super) fn history_results(&self, limit: usize) -> Vec<(String, String)> {
        self.history
            .list
            .iter()
            .enumerate()
            .take(limit)
            .map(|(i, (_, name))| (name.clone(), i.to_string()))
            .collect()
    }

    pub(super) fn history_list_ready(
        &mut self,
        tab: u64,
        result: io::Result<Vec<(PathBuf, String)>>,
    ) {
        if self.tabs[self.active_tab()].id != tab {
            return;
        }
        match result {
            Ok(items) => {
                self.history.list = items;
                self.prompt(PromptKind::LocalHistory);
            }
            Err(error) => self.status = error.to_string(),
        }
    }
}
