use crate::{DockPanel, Editor, Effect, Key, ProjectIndex, Selection, SidePanel, SplitAxis, View};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelFocus {
    #[default]
    Editor,
    Sidebar,
    Outline,
    Dock,
}

const LEADER: &[(&str, &str, &str)] = &[
    ("f", "Find project file", "files"),
    ("o", "Open path", "open"),
    ("s", "Save file", "save"),
    ("/", "Find text", "find"),
    ("g", "Git status", "git-status"),
    ("t", "Terminal", "terminal"),
    ("r", "Run project in terminal", "project-run"),
    ("x", "Run project tests in terminal", "project-test"),
    ("b", "Show Problems", "dock-problems"),
    ("p", "Search symbols", "symbols"),
    ("w", "Switch workspace", "workspaces"),
    ("q", "Quit", "quit"),
];

impl Editor {
    pub fn workspace_changed(&mut self) {
        self.recovery_needed = true;
    }

    pub(super) fn remember_root(&mut self, root: &std::path::Path) {
        self.recent_roots.retain(|p| p != root);
        self.recent_roots.insert(0, root.to_owned());
        self.recent_roots.truncate(16);
    }

    pub(super) fn apply_index(&mut self, index: ProjectIndex) {
        self.project_tools.info = index.info.clone();
        self.index = index;
        self.reveal_tree_file();
        self.refresh_tree();
        self.refresh_git();
    }

    pub(super) fn refresh_tree(&mut self) {
        self.tree_rows = self
            .explorer_folder()
            .map_or_else(Vec::new, |root| self.index.visible(root, &self.expanded));
        self.tree_selected = self
            .tree_selected
            .min(self.tree_rows.len().saturating_sub(1));
    }

    pub(super) fn reveal_tree_file(&mut self) {
        if let Some(root) = self.explorer_folder().map(std::path::Path::to_owned)
            && let Some(path) = self
                .document()
                .path()
                .filter(|p| p.starts_with(&root))
                .map(|p| p.to_owned())
        {
            let mut changed = false;
            for ancestor in path
                .ancestors()
                .skip(1)
                .take_while(|ancestor| *ancestor != root)
            {
                changed |= self.expanded.insert(ancestor.to_owned());
            }
            if changed {
                self.refresh_tree();
            }
            if let Some(i) = self.tree_rows.iter().position(|row| row.path == path) {
                self.tree_selected = i;
            }
        }
    }

    pub fn activate_tree(&mut self, index: usize) {
        let Some(row) = self.tree_rows.get(index) else {
            return;
        };
        let path = row.path.clone();
        let folder = row.folder;
        self.tree_selected = index;
        if folder {
            self.panel_focus = PanelFocus::Sidebar;
            self.terminal_focus(false);
            if !self.expanded.remove(&path) {
                self.expanded.insert(path);
            }
            self.refresh_tree();
        } else {
            self.panel_focus = PanelFocus::Editor;
            self.terminal_focus(false);
            self.open(path);
        }
    }

    pub fn show_side(&mut self, panel: SidePanel) {
        self.layout.side = panel;
        self.sidebar = true;
        self.workspace_changed();
    }

    pub fn show_dock(&mut self, panel: DockPanel) {
        self.layout.dock = Some(panel);
        if panel != DockPanel::Terminal {
            self.terminal_focus(false);
        }
        self.workspace_changed();
    }

    pub fn hide_dock(&mut self) {
        self.layout.dock = None;
        self.terminal_focus(false);
        if self.panel_focus == PanelFocus::Dock {
            self.panel_focus = PanelFocus::Editor;
        }
        self.workspace_changed();
    }

    pub fn resize_focused(&mut self, delta: i16) {
        match self.panel_focus {
            PanelFocus::Sidebar => {
                let current = self.layout.side_width.unwrap_or(self.config.sidebar_width);
                self.layout.side_width = Some(current.saturating_add_signed(delta).clamp(145, 600));
            }
            PanelFocus::Outline => {
                self.layout.outline_width = self
                    .layout
                    .outline_width
                    .saturating_add_signed(delta)
                    .clamp(145, 500);
            }
            PanelFocus::Dock => {
                let current = self.layout.dock_height.unwrap_or(200);
                self.layout.dock_height = Some(current.saturating_add_signed(delta).clamp(85, 800));
            }
            PanelFocus::Editor => {
                self.layout.split_ratio =
                    (self.layout.split_ratio + f32::from(delta) / 650.0).clamp(0.20, 0.80);
            }
        }
        self.workspace_changed();
    }

    pub(super) fn split(&mut self, axis: SplitAxis) {
        if self.views.len() == 1 {
            self.views.push(self.views[self.active].clone());
            self.groups.push(vec![self.active_tab()]);
            self.active = 1;
        }
        self.layout.split = axis;
        self.workspace_changed();
    }

    pub(super) fn unsplit(&mut self) {
        if self.views.len() < 2 {
            return;
        }
        let view = self.views[self.active].clone();
        let mut group = self.groups[self.active].clone();
        for &tab in &self.groups[1 - self.active] {
            if !group.contains(&tab) {
                group.push(tab);
            }
        }
        self.views = vec![view];
        self.groups = vec![group];
        self.active = 0;
        self.workspace_changed();
    }

    pub fn pin_tab(&mut self, index: usize) {
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.pinned = !tab.pinned;
            self.workspace_changed();
        }
    }

    pub fn pane_tabs(&self, pane: usize) -> impl Iterator<Item = usize> + '_ {
        let group = &self.groups[pane];
        group
            .iter()
            .copied()
            .filter(|&i| self.tabs[i].pinned)
            .chain(group.iter().copied().filter(|&i| !self.tabs[i].pinned))
    }

    pub fn move_tab(&mut self, from: usize, index: usize, to: usize) {
        if from == to || from >= self.views.len() || to >= self.views.len() {
            return;
        }
        if self.groups[from].len() > 1 {
            self.groups[from].retain(|&i| i != index);
            if self.views[from].tab == index {
                self.views[from] = View {
                    tab: self.groups[from][0],
                    ..View::default()
                };
            }
        }
        self.active = to;
        self.select_tab(index);
        self.workspace_changed();
    }

    pub(super) fn next_tab(&mut self) {
        let tabs: Vec<_> = self.pane_tabs(self.active).collect();
        if let Some(index) = tabs.iter().position(|&i| i == self.active_tab()) {
            self.select_tab(tabs[(index + 1) % tabs.len()]);
        }
    }

    pub fn jump_to(&mut self, offset: usize) {
        let offset = self.document().rope().boundary_before_or_at(offset);
        self.document_mut()
            .set_selections(vec![Selection::caret(offset)]);
        self.panel_focus = PanelFocus::Editor;
        self.reveal();
        self.workspace_changed();
    }

    pub fn breadcrumbs(&self, pane: usize) -> Vec<String> {
        let doc = &self.tabs[self.views[pane].tab].document;
        doc.path().map_or_else(
            || vec![doc.title().into()],
            |path| {
                let path = self
                    .root
                    .as_ref()
                    .and_then(|root| path.strip_prefix(root).ok())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from(doc.title()));
                path.iter()
                    .map(|name| name.to_string_lossy().into_owned())
                    .collect()
            },
        )
    }

    pub(super) fn cycle_panel_focus(&mut self) {
        let mut panels = vec![PanelFocus::Editor];
        if self.sidebar && !self.focus {
            panels.push(PanelFocus::Sidebar);
        }
        if self.layout.outline && !self.focus {
            panels.push(PanelFocus::Outline);
        }
        if self.layout.dock.is_some() && !self.focus {
            panels.push(PanelFocus::Dock);
        }
        let index = panels
            .iter()
            .position(|&panel| panel == self.panel_focus)
            .unwrap_or(0);
        self.panel_focus = panels[(index + 1) % panels.len()];
        self.terminal_focus(
            self.panel_focus == PanelFocus::Dock && self.layout.dock == Some(DockPanel::Terminal),
        );
    }

    pub(super) fn panel_key(&mut self, key: &Key) -> Option<Option<Effect>> {
        let chord = key.chord();
        if self.panel_focus == PanelFocus::Editor {
            return None;
        }
        match chord.as_str() {
            "escape" if !self.terminal_focused() => self.panel_focus = PanelFocus::Editor,
            "ctrl+shift+up" => self.resize_focused(24),
            "ctrl+shift+down" => self.resize_focused(-24),
            "up" | "down"
                if self.panel_focus == PanelFocus::Sidebar
                    && self.layout.side == SidePanel::Project =>
            {
                let delta = if chord == "up" { -1 } else { 1 };
                self.tree_selected = self
                    .tree_selected
                    .saturating_add_signed(delta)
                    .min(self.tree_rows.len().saturating_sub(1));
            }
            "enter" | "right" | "space" | "left" | "backspace" | "alt+left" | "alt+right"
                if self.panel_focus == PanelFocus::Sidebar
                    && self.layout.side == SidePanel::Project =>
            {
                let selected = self.tree_selected;
                let row = self.tree_rows.get(selected);
                match chord.as_str() {
                    "backspace" => self.explorer_up(),
                    "alt+left" => self.explorer_history(true),
                    "alt+right" => self.explorer_history(false),
                    "left" if row.is_some_and(|r| r.folder && r.expanded) => {
                        self.activate_tree(selected)
                    }
                    "left" => self.explorer_up(),
                    "right" | "enter" if row.is_some_and(|r| r.folder) => {
                        self.enter_tree_folder(selected)
                    }
                    "enter" if self.root.is_none() => self.open_project_picker(),
                    "enter" | "space" => self.activate_tree(selected),
                    _ => {}
                }
            }
            "enter" if self.panel_focus == PanelFocus::Outline => {
                self.command("symbols").map_or((), |_| ())
            }
            _ => return None,
        }
        Some(None)
    }

    pub(super) fn leader_results(
        &self,
        matching: impl Fn(&str) -> bool,
        limit: usize,
    ) -> Vec<(String, String)> {
        LEADER
            .iter()
            .filter(|(key, label, _)| matching(key) || matching(label))
            .take(limit)
            .map(|(key, label, command)| (format!("{key:>2}    {label}"), (*command).into()))
            .collect()
    }

    pub(super) fn leader_key(&self, key: &Key) -> Option<&'static str> {
        (!key.ctrl && !key.alt && !key.shift)
            .then(|| {
                LEADER
                    .iter()
                    .find(|(name, _, _)| *name == key.name)
                    .map(|(_, _, command)| *command)
            })
            .flatten()
    }
}
