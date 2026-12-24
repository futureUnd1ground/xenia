use crate::{Editor, Job, PanelFocus, ProjectIndex, PromptKind, SidePanel};
use std::path::{Path, PathBuf};

pub(super) const OPEN_PROJECT: &str = ":open-project";
pub(super) const CLOSE_PROJECT: &str = ":close-project";

#[derive(Default)]
pub(super) struct Explorer {
    folder: Option<PathBuf>,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    pub generation: u64,
    picker_pending: Option<PathBuf>,
    picker: Option<(PathBuf, Vec<(String, String)>)>,
}

impl Editor {
    pub fn explorer_folder(&self) -> Option<&Path> {
        self.explorer.folder.as_deref().or(self.root.as_deref())
    }

    pub fn explorer_can_go_up(&self) -> bool {
        self.explorer.folder.is_some()
    }

    pub fn explorer_can_go_back(&self) -> bool {
        !self.explorer.back.is_empty()
    }

    pub fn explorer_can_go_forward(&self) -> bool {
        !self.explorer.forward.is_empty()
    }

    pub(super) fn reset_explorer(&mut self) {
        self.explorer.folder = None;
        self.explorer.back.clear();
        self.explorer.forward.clear();
        self.expanded.clear();
        self.tree_selected = 0;
    }

    pub fn enter_tree_folder(&mut self, index: usize) {
        if let Some(path) = self
            .tree_rows
            .get(index)
            .filter(|row| row.folder)
            .map(|row| row.path.clone())
        {
            self.navigate_folder(path);
        }
    }

    pub fn open_tree_project(&mut self, index: usize) {
        if let Some(path) = self
            .tree_rows
            .get(index)
            .filter(|row| row.folder)
            .map(|row| row.path.clone())
        {
            self.project(path);
        }
    }

    pub(super) fn explorer_up(&mut self) {
        if let Some(path) = self.explorer.folder.as_deref().and_then(Path::parent) {
            self.navigate_folder(path.to_owned());
        }
    }

    pub(super) fn explorer_history(&mut self, back: bool) {
        let next = if back {
            self.explorer.back.pop()
        } else {
            self.explorer.forward.pop()
        };
        if let (Some(next), Some(old)) = (next, self.explorer_folder().map(Path::to_owned)) {
            if back {
                self.explorer.forward.push(old);
            } else {
                self.explorer.back.push(old);
            }
            self.set_explorer_folder(next);
        }
    }

    fn navigate_folder(&mut self, next: PathBuf) {
        let Some(old) = self.explorer_folder().map(Path::to_owned) else {
            return;
        };
        if old != next {
            self.explorer.back.push(old);
            if self.explorer.back.len() > 64 {
                self.explorer.back.remove(0);
            }
            self.explorer.forward.clear();
            self.set_explorer_folder(next);
        }
    }

    fn set_explorer_folder(&mut self, next: PathBuf) {
        self.status = next.display().to_string();
        self.explorer.folder = (Some(&next) != self.root.as_ref()).then_some(next);
        self.tree_selected = 0;
        self.panel_focus = PanelFocus::Sidebar;
        self.terminal_focus(false);
        self.refresh_tree();
    }

    pub(super) fn close_project(&mut self) {
        self.explorer.generation = self.explorer.generation.wrapping_add(1);
        self.root = None;
        self.index = ProjectIndex::default();
        self.reset_explorer();
        self.refresh_tree();
        self.clear_project_services();
        self.show_side(SidePanel::Project);
        self.status = "Project closed. Open files and terminal sessions are available.".into();
        self.recovery_needed = true;
    }

    pub(super) fn open_project_picker(&mut self) {
        let start = self
            .explorer_folder()
            .and_then(Path::parent)
            .map(Path::to_owned)
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .map(PathBuf::from)
            })
            .or_else(|| std::env::current_dir().ok());
        self.prompt(PromptKind::ProjectFolder);
        if let Some(folder) = start {
            self.prompt.as_mut().unwrap().text = folder.to_string_lossy().into_owned();
        }
        self.project_picker_update();
    }

    fn picker_path(&self) -> Option<PathBuf> {
        let prompt = self
            .prompt
            .as_ref()
            .filter(|p| p.kind == PromptKind::ProjectFolder)?;
        let text = prompt.text.trim();
        if text.is_empty() {
            return None;
        }
        let path = PathBuf::from(text);
        if let Ok(relative) = path.strip_prefix("~") {
            return std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(PathBuf::from)
                .map(|home| home.join(relative));
        }
        if path.is_absolute() {
            return Some(path);
        }
        self.explorer_folder()
            .map(|base| base.join(&path))
            .or_else(|| std::env::current_dir().ok().map(|base| base.join(&path)))
    }

    pub(super) fn project_picker_update(&mut self) {
        let Some(path) = self.picker_path() else {
            return;
        };
        if self.explorer.picker_pending.is_none()
            && self
                .explorer
                .picker
                .as_ref()
                .is_none_or(|(loaded, _)| loaded != &path)
        {
            self.explorer.picker_pending = Some(path.clone());
            self.job(Job::ProjectFolders(path));
        }
    }

    pub(super) fn project_picker_ready(&mut self, path: PathBuf, items: Vec<(String, String)>) {
        self.explorer.picker_pending = None;
        self.explorer.picker = Some((path, items));
    }

    pub(super) fn project_picker_results(&self, limit: usize) -> Vec<(String, String)> {
        let Some(path) = self.picker_path() else {
            return Vec::new();
        };
        self.explorer
            .picker
            .as_ref()
            .filter(|(loaded, _)| *loaded == path)
            .map_or_else(Vec::new, |(_, entries)| {
                entries.iter().take(limit).cloned().collect()
            })
    }

    pub(super) fn project_picker_tab(&mut self) {
        let selected = self.prompt.as_ref().map_or(0, |p| p.selected);
        if let Some((_, path)) = self
            .project_picker_results(selected + 1)
            .into_iter()
            .nth(selected)
            && let Some(prompt) = &mut self.prompt
        {
            prompt.text = path;
            prompt.selected = 0;
            self.project_picker_update();
        }
    }

    pub(super) fn project_picker_target(&self) -> Option<PathBuf> {
        let prompt = self.prompt.as_ref()?;
        self.project_picker_results(prompt.selected + 1)
            .into_iter()
            .nth(prompt.selected)
            .map(|(_, path)| PathBuf::from(path))
            .or_else(|| self.picker_path())
    }
}

pub(super) fn project_folders(path: &Path) -> Vec<(String, String)> {
    let (parent, prefix, exact) = if path.is_dir() {
        (path, String::new(), true)
    } else if let Some(parent) = path.parent() {
        let prefix = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        (parent, prefix, false)
    } else {
        return Vec::new();
    };
    let mut list = Vec::new();
    if exact && let Some(path) = parent.to_str() {
        list.push(("Open this folder".into(), path.into()));
    }
    if exact && let Some(up) = parent.parent().and_then(Path::to_str) {
        list.push(("..   Parent folder".into(), up.into()));
    }
    if let Ok(entries) = std::fs::read_dir(parent) {
        let mut children = entries
            .take(10_000)
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let name = entry.file_name().into_string().ok()?;
                if !name.to_lowercase().starts_with(&prefix) {
                    return None;
                }
                let kind = entry.file_type().ok()?;
                if !kind.is_dir() && !(kind.is_symlink() && path.is_dir()) {
                    return None;
                }
                Some((format!("{name}/"), path.to_str()?.to_owned()))
            })
            .collect::<Vec<_>>();
        children.sort_unstable_by(|a, b| {
            a.0.to_lowercase()
                .cmp(&b.0.to_lowercase())
                .then_with(|| a.0.cmp(&b.0))
        });
        list.extend(children.into_iter().take(1000));
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, Key, Profile};
    use std::{
        fs, io,
        time::{Duration, Instant},
    };

    fn drain(editor: &mut Editor) {
        let until = Instant::now() + Duration::from_secs(3);
        while editor.busy() && Instant::now() < until {
            editor.update();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!editor.busy(), "{}", editor.status);
    }

    #[test]
    fn browse_switch_and_close_preserve_unsaved_buffers() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("project");
        let nested = root.join("notes");
        let other = temp.path().join("other project");
        fs::create_dir_all(&nested)?;
        fs::create_dir_all(&other)?;
        fs::write(nested.join("Пример.md"), "# Existing\n")?;
        let root = root.canonicalize()?;
        let nested = nested.canonicalize()?;
        let other = other.canonicalize()?;
        let mut editor = Editor::new(
            Profile {
                directory: temp.path().join("profile"),
            },
            vec![],
            false,
        );
        editor.insert_tab(Document::scratch("Draft", ""));
        editor.text("unsaved");
        let draft_id = editor.tabs[editor.active_tab()].id;
        editor.project(root.clone());
        drain(&mut editor);
        assert_eq!(editor.root.as_deref(), Some(root.as_path()));

        editor.panel_focus = PanelFocus::Sidebar;
        editor.key(Key::plain("right"));
        assert_eq!(editor.explorer_folder(), Some(nested.as_path()));
        assert_eq!(editor.root.as_deref(), Some(root.as_path()));
        assert_eq!(editor.tree_rows[0].path, nested.join("Пример.md"));
        editor.key(Key::plain("backspace"));
        assert_eq!(editor.explorer_folder(), Some(root.as_path()));
        editor.explorer_history(true);
        assert_eq!(editor.explorer_folder(), Some(nested.as_path()));
        editor.explorer_history(false);
        assert_eq!(editor.explorer_folder(), Some(root.as_path()));

        editor.project(other.clone());
        drain(&mut editor);
        assert_eq!(editor.root.as_deref(), Some(other.as_path()));
        assert_eq!(editor.recent_roots.first(), Some(&other));
        editor.close_project();
        assert!(editor.root.is_none());
        assert_eq!(editor.tabs[editor.active_tab()].id, draft_id);
        assert!(editor.document().dirty());
        assert_eq!(editor.document().rope().slice(0..7), "unsaved");
        assert!(editor.recent_roots.contains(&root));

        editor.project(root);
        editor.close_project();
        drain(&mut editor);
        assert!(editor.root.is_none());
        editor.shutdown();
        Ok(())
    }

    #[test]
    fn picker_filters_directories_and_supports_unicode_paths() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let docs = temp.path().join("Документы");
        fs::create_dir(&docs)?;
        fs::write(temp.path().join("Доклад.txt"), "file")?;
        let items = project_folders(&temp.path().join("Док"));
        assert_eq!(
            items,
            vec![("Документы/".to_owned(), docs.to_str().unwrap().to_owned())]
        );
        assert_eq!(project_folders(&docs)[0].0, "Open this folder");
        Ok(())
    }
}
