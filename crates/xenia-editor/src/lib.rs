mod bindings;
mod editing;
mod explorer;
mod history;
mod jobs;
mod language;
mod vim;
pub use language::ServerState;
mod motions;
mod preferences;
mod preview;
mod project;
pub use preview::{MarkdownStyle, Preview};
mod project_tools;
pub use preferences::{SETTINGS, Setting, SettingKind};
mod services;
mod workspace;
use services::Services;

use jobs::{Event, Job, worker};
use project::ProjectIndex;
pub use project::{TreeRow, project_files};
use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender},
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime},
};
pub use workspace::PanelFocus;
pub use xenia_config::{
    Appearance, Config, Density, FileIcons, IconStyle, LineNumbers, Mode, Profile, ThemeName,
    hex_color,
};
pub use xenia_core::{
    DiskState, DockPanel, Document, Edit, Rope, Selection, SidePanel, SplitAxis, WorkspaceLayout,
    absolute_path,
};
use xenia_core::{SessionLayout, SessionSnapshot, SessionView};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Vim {
    #[default]
    Normal,
    Insert,
    Visual,
    VisualLine,
    VisualBlock,
    Replace,
    OperatorPending,
    Command,
}

#[derive(Clone, Debug)]
pub struct Key {
    pub name: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Key {
    pub fn plain(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    pub fn chord(&self) -> String {
        let mut chord = String::new();
        if self.ctrl {
            chord.push_str("ctrl+");
        }
        if self.alt {
            chord.push_str("alt+");
        }
        if self.shift {
            chord.push_str("shift+");
        }
        chord.push_str(&self.name.to_lowercase());
        chord
    }
}

#[derive(Clone, Default)]
pub struct View {
    pub tab: usize,
    pub top: usize,
    pub left: usize,
}

pub struct Tab {
    pub id: u64,
    pub document: Document,
    pub pinned: bool,
    pub language: Option<String>,
    pub preview: Option<Preview>,
}

pub enum Effect {
    Quit,
    Copy(String),
    Paste,
}

#[derive(Clone)]
enum Input {
    Key(Key),
    Text(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PromptKind {
    Commands,
    Files,
    Open,
    Save,
    Find,
    Vim,
    VimHelp,
    VimSearch,
    Argument,
    Completion,
    Locations,
    Workspaces,
    ProjectFolder,
    Symbols,
    Leader,
    Settings,
    Themes,
    SettingValue,
    Languages,
    Trust,
    ProjectSearch,
    ProjectFindReplace,
    ProjectReplacement,
    SearchResults,
    RunProject,
    ConfirmGit,
    LocalHistory,
    KeyCommands,
    KeyRecord,
}

pub struct Prompt {
    pub kind: PromptKind,
    pub text: String,
    pub selected: usize,
    pub replace_on_input: bool,
}

const VIM_COMMANDS: &[(&str, &str, &str)] = &[
    ("w", ":w [path]", "Save the current file"),
    ("wq", ":wq", "Save and quit Xenia"),
    ("q", ":q", "Quit if there are no unsaved changes"),
    ("q!", ":q!", "Quit with unsaved changes in recovery"),
    ("e", ":e <path>", "Open a file"),
    ("sp", ":sp", "Split the editor below"),
    ("split", ":split", "Split the editor below"),
    ("vs", ":vs", "Split the editor to the right"),
    ("vsplit", ":vsplit", "Split the editor to the right"),
    ("bnext", ":bnext", "Go to next buffer"),
    ("terminal", ":terminal", "Open the terminal"),
    ("run", ":run", "Run project in terminal"),
    ("test", ":test", "Run project tests in terminal"),
    (
        "%s",
        ":%s/pattern/replacement/g",
        "Replace matches in the buffer",
    ),
    ("set", ":set <option>", "Show or set supported Vim options"),
    (
        "map",
        ":map <keys> <command>",
        "Show or set Xenia command mappings",
    ),
    ("help", ":help [query]", "Search Vim keys and commands"),
    ("<line>", ":<line>", "Jump to a line number"),
];

fn vim_suggestions(input: &str, limit: usize) -> Vec<(String, String)> {
    let name = input.split_whitespace().next().unwrap_or("");
    VIM_COMMANDS
        .iter()
        .filter(|(id, _, _)| {
            id.starts_with(name) || (*id == "<line>" && name.parse::<usize>().is_ok())
        })
        .take(limit)
        .map(|(id, syntax, description)| {
            let completion = if *id == "<line>" {
                input.trim().to_owned()
            } else {
                let tail = input
                    .trim_start()
                    .split_once(char::is_whitespace)
                    .map(|(_, tail)| tail);
                match tail {
                    Some(tail) => format!("{id} {tail}"),
                    None if *id == "e" => "e ".into(),
                    None => (*id).into(),
                }
            };
            (format!("{syntax}   ·   {description}"), completion)
        })
        .collect()
}

pub const COMMANDS: &[(&str, &str, &str)] = &[
    ("project-open", "Open project folder…", "Ctrl+Alt+Shift+O"),
    ("project-close", "Close project", ""),
    ("explorer-up", "Go to parent folder in Explorer", ""),
    ("explorer-back", "Go back in Explorer", ""),
    ("explorer-forward", "Go forward in Explorer", ""),
    ("theme-picker", "Choose color theme…", ""),
    ("appearance", "Customize appearance", ""),
    ("appearance-colors", "Customize colors", ""),
    ("open", "Open file or directory…", "Ctrl+O"),
    ("files", "Find project file…", "Ctrl+P"),
    ("new", "New editor", "Ctrl+N"),
    ("save", "Save", "Ctrl+S"),
    ("save-as", "Save as…", "Ctrl+Shift+S"),
    ("save-all", "Save open modified files", ""),
    ("markdown-preview", "Preview Markdown", ""),
    ("reload-file", "Reload active file from disk", ""),
    ("disk-diff", "Compare active buffer with disk", ""),
    ("local-history", "Browse local file history…", ""),
    (
        "restore-local-history",
        "Restore version from local history preview",
        "",
    ),
    ("find", "Find text…", "Ctrl+F"),
    ("next-match", "Next match", "F3"),
    ("undo", "Undo", "Ctrl+Z"),
    ("redo", "Redo", "Ctrl+Shift+Z"),
    ("split", "Split editor to the right", "Ctrl+\\"),
    ("split-down", "Split editor below", "Ctrl+Shift+\\"),
    ("unsplit", "Keep current editor pane", ""),
    ("pin-tab", "Pin or unpin active tab", ""),
    ("move-tab", "Move tab to other pane", ""),
    ("workspaces", "Switch workspace…", "Ctrl+Alt+O"),
    ("project-panel", "Show project tree", ""),
    ("settings", "Edit settings…", "Ctrl+,"),
    ("keybindings", "Edit keyboard shortcuts…", ""),
    ("settings-toml", "Open profile TOML", ""),
    ("settings-import", "Import profile settings…", ""),
    ("settings-export", "Export profile settings…", ""),
    ("show-terminal", "Focus terminal", ""),
    ("toggle-outline", "Toggle symbol outline", ""),
    ("symbols", "Search document symbols…", "Ctrl+Shift+O"),
    ("language-mode", "Set document language…", ""),
    ("project-info", "Show detected project tools", ""),
    ("project-run", "Run project in terminal…", "F5"),
    ("project-test", "Run project tests in terminal…", "F7"),
    (
        "project-search",
        "Search workspace with regex…",
        "Ctrl+Shift+F",
    ),
    (
        "project-replace",
        "Preview project regex replacement…",
        "Ctrl+Shift+H",
    ),
    (
        "apply-project-replace",
        "Apply workspace replacement preview",
        "",
    ),
    ("language-server", "Language server information", ""),
    ("lsp-restart", "Restart project language server", ""),
    ("lsp-logs", "Language server logs", ""),
    ("lsp-install", "Install managed rust-analyzer…", ""),
    ("lsp-pin", "Select rust-analyzer version for workspace…", ""),
    ("trust-project", "Trust project language tooling…", ""),
    (
        "untrust-project",
        "Revoke project language tooling trust",
        "",
    ),
    ("dock-problems", "Show Problems panel", ""),
    ("dock-output", "Show Output panel", ""),
    ("dock-debug", "Show Debug Console", ""),
    ("dock-close", "Hide bottom panel", ""),
    ("focus-panel", "Cycle keyboard focus", "Shift+F6"),
    ("move-sidebar", "Move sidebar to opposite edge", ""),
    ("grow-panel", "Grow focused panel", ""),
    ("shrink-panel", "Shrink focused panel", ""),
    ("switch-pane", "Switch editor pane", "F6"),
    ("next-tab", "Next tab", "Ctrl+Tab"),
    ("close", "Close tab", "Ctrl+W"),
    ("focus", "Toggle focus mode", "F11"),
    ("sidebar", "Toggle project panel", "Ctrl+B"),
    ("fold", "Fold or unfold block", "Ctrl+L"),
    ("cursor-below", "Add cursor below", "Ctrl+Alt+Down"),
    ("cursor-above", "Add cursor above", "Ctrl+Alt+Up"),
    ("standard", "Use Standard mode", ""),
    ("vim", "Use Vim mode", ""),
    ("vim-help", "Search Vim keys and commands", ""),
    ("vim-tutor", "Open Xenia Tutor", ""),
    ("emacs", "Use Emacs mode", ""),
    ("helix", "Use Helix mode", ""),
    ("custom", "Use Custom mode", ""),
    ("record", "Start or stop macro recording", "F8"),
    ("replay", "Replay macro", "F9"),
    ("zoom-in", "Increase font size", ""),
    ("zoom-out", "Decrease font size", ""),
    ("terminal", "Toggle integrated terminal", "Ctrl+`"),
    ("terminal-focus", "Switch terminal focus", "F12"),
    ("terminal-shell", "Show terminal shell", ""),
    ("terminal-task", "Show project task terminal", ""),
    (
        "terminal-switch",
        "Switch between shell and task terminals",
        "F10",
    ),
    ("git-status", "Git status", ""),
    ("git-diff", "Git working tree diff", ""),
    ("git-staged", "Git staged diff", ""),
    ("git-history", "Git commit history", ""),
    ("git-file-history", "Git history of active file", ""),
    ("git-blame", "Git blame active file", ""),
    ("git-branches", "Git list branches", ""),
    ("git-stashes", "Git list stashes", ""),
    ("git-commit", "Git commit staged changes…", ""),
    ("git-switch", "Git switch branch…", ""),
    ("git-stash", "Git stash tracked changes…", ""),
    ("git-apply-stash", "Git apply stash by index…", ""),
    ("conflict-ours", "Keep current side of merge conflict", ""),
    (
        "conflict-theirs",
        "Keep incoming side of merge conflict",
        "",
    ),
    ("git-stage", "Git stage file…", ""),
    ("git-unstage", "Git unstage file…", ""),
    ("complete", "Complete symbol", "Ctrl+Space"),
    ("definition", "Go to definition", "F2"),
    ("references", "Find references", "Shift+F2"),
    ("hover", "Show symbol information", ""),
    ("rename", "Rename symbol…", "F4"),
    ("format", "Format document", ""),
    ("diagnostics", "Show diagnostics", ""),
    ("extensions", "List installed extensions", ""),
    ("extension", "Run extension…", ""),
    ("ai-plan", "AI plan…", ""),
    ("ai-build", "AI build proposal…", ""),
    ("ai-analyze", "AI analyze…", ""),
    ("apply-proposal", "Apply proposal", ""),
    ("debug-start", "Debug executable…", ""),
    ("debug-break", "Toggle breakpoint", ""),
    ("debug-continue", "Debug continue", ""),
    ("debug-next", "Debug step over", ""),
    ("debug-in", "Debug step in", ""),
    ("debug-out", "Debug step out", ""),
    ("debug-stack", "Show debug stack", ""),
    ("debug-scopes", "Show debug scopes for frame…", ""),
    ("debug-variables", "Show debug variables…", ""),
    ("debug-stop", "Stop debugger", ""),
    ("quit", "Quit Xenia", "Ctrl+Q"),
];

pub struct Editor {
    pub tabs: Vec<Tab>,
    pub views: Vec<View>,
    pub active: usize,
    pub config: Config,
    pub profile: Profile,
    pub mode: Mode,
    pub vim: Vim,
    pub root: Option<PathBuf>,
    index: ProjectIndex,
    pub tree_rows: Vec<TreeRow>,
    expanded: HashSet<PathBuf>,
    pub tree_selected: usize,
    pub recent_roots: Vec<PathBuf>,
    explorer: explorer::Explorer,
    pub layout: WorkspaceLayout,
    pub panel_focus: PanelFocus,
    pub groups: Vec<Vec<usize>>,
    pub dock_output: Vec<String>,
    pub debug_output: Vec<String>,
    git_confirmation: Option<(PathBuf, String, String)>,
    trust_target: Option<PathBuf>,
    languages: language::Languages,
    project_tools: project_tools::ProjectTools,
    history: history::History,
    bindings: bindings::Bindings,
    pub sidebar: bool,
    pub focus: bool,
    pub prompt: Option<Prompt>,
    pub preferences: preferences::Preferences,
    pub status: String,
    pub height: usize,
    pub width: usize,
    next_id: u64,
    pending_open: usize,
    saving: HashSet<u64>,
    format_saves: HashMap<u64, Instant>,
    idle_saves: HashMap<u64, (u64, Option<Instant>)>,
    send: Option<Sender<Job>>,
    receive: Receiver<Event>,
    worker: Option<JoinHandle<()>>,
    recovery_due: Instant,
    config_due: Instant,
    config_time: Option<SystemTime>,
    recovery_needed: bool,
    recovery_enabled: bool,
    find: String,
    find_request: u64,
    quit_after_save: Option<u64>,
    quit_ready: bool,
    modal: vim::Modal,
    vim_register: String,
    emacs_mark: bool,
    recording: bool,
    replaying: bool,
    recorded: Vec<Input>,
    services: Services,
    argument_for: String,
}

impl Editor {
    pub fn new(profile: Profile, paths: Vec<PathBuf>, restore: bool) -> Self {
        let (config, status) = match profile.load() {
            Ok(config) => (config, String::new()),
            Err(error) => (Config::default(), error.to_string()),
        };
        let (send, receive, worker) = worker();
        let now = Instant::now();
        let mut editor = Self {
            tabs: vec![Tab {
                id: 0,
                pinned: false,
                language: None,
                preview: None,
                document: Document::scratch("Untitled", ""),
            }],
            views: vec![View::default()],
            active: 0,
            mode: config.mode,
            sidebar: config.sidebar,
            config,
            config_time: file_time(&profile.config_path()),
            profile,
            vim: Vim::Normal,
            root: None,
            index: ProjectIndex::default(),
            tree_rows: vec![],
            expanded: HashSet::new(),
            tree_selected: 0,
            recent_roots: vec![],
            explorer: Default::default(),
            layout: WorkspaceLayout::default(),
            panel_focus: PanelFocus::Editor,
            groups: vec![vec![0]],
            dock_output: vec![],
            debug_output: vec![],
            git_confirmation: None,
            trust_target: None,
            languages: Default::default(),
            project_tools: Default::default(),
            history: Default::default(),
            bindings: Default::default(),
            focus: false,
            prompt: None,
            preferences: Default::default(),
            status,
            height: 24,
            width: 80,
            next_id: 1,
            pending_open: 0,
            saving: HashSet::new(),
            format_saves: HashMap::new(),
            idle_saves: HashMap::new(),
            send: Some(send),
            receive,
            worker: Some(worker),
            recovery_due: now,
            config_due: now,
            recovery_needed: false,
            recovery_enabled: true,
            find: String::new(),
            find_request: 0,
            quit_after_save: None,
            quit_ready: false,
            modal: vim::Modal::default(),
            vim_register: String::new(),
            emacs_mark: false,
            recording: false,
            replaying: false,
            recorded: vec![],
            services: Services::new(false),
            argument_for: String::new(),
        };
        if paths.is_empty() && restore {
            editor.job(Job::Restore(editor.profile.recovery_path()));
        }
        for path in paths {
            editor.open(path);
        }
        editor
    }

    fn job(&self, job: Job) {
        if let Some(send) = &self.send {
            let _ = send.send(job);
        }
    }

    pub fn active_tab(&self) -> usize {
        self.views[self.active].tab
    }
    pub fn document(&self) -> &Document {
        &self.tabs[self.active_tab()].document
    }
    pub fn document_mut(&mut self) -> &mut Document {
        let index = self.active_tab();
        &mut self.tabs[index].document
    }

    pub fn busy(&self) -> bool {
        self.pending_open > 0 || !self.saving.is_empty() || !self.format_saves.is_empty()
    }

    pub fn open(&mut self, path: PathBuf) {
        self.pending_open += 1;
        self.status = format!("Opening {}", path.display());
        self.job(Job::Open(path, self.explorer.generation));
    }

    pub fn project(&mut self, path: PathBuf) {
        self.explorer.generation = self.explorer.generation.wrapping_add(1);
        self.pending_open += 1;
        self.status = format!("Opening project {}", path.display());
        self.job(Job::Project(path, self.explorer.generation));
    }

    fn insert_tab(&mut self, document: Document) {
        let id = self.next_id;
        self.next_id += 1;
        if self.tabs.len() == 1
            && self.tabs[0].id == 0
            && self.tabs[0].document.path().is_none()
            && !self.tabs[0].document.dirty()
            && self.tabs[0].document.rope().is_empty()
        {
            self.tabs[0] = Tab {
                id,
                document,
                pinned: false,
                language: None,
                preview: None,
            };
        } else {
            self.tabs.push(Tab {
                id,
                document,
                pinned: false,
                language: None,
                preview: None,
            });
        }
        self.select_tab(self.tabs.len() - 1);
    }

    pub fn show_text(&mut self, title: &str, text: &str) {
        self.insert_tab(Document::scratch(title, text));
    }

    pub fn select_tab(&mut self, index: usize) {
        if index != self.active_tab() && index < self.tabs.len() {
            self.vim_tab_changed();
        }
        if index < self.tabs.len() {
            if !self.groups[self.active].contains(&index) {
                self.groups[self.active].push(index);
            }
            if self.views[self.active].tab == index {
                self.reveal_tree_file();
                return;
            }
            self.views[self.active] = View {
                tab: index,
                ..View::default()
            };
            self.reveal();
            self.reveal_tree_file();
            self.recovery_needed = true;
        }
    }

    pub fn save(&mut self, path: Option<&Path>) {
        let index = self.active_tab();
        self.save_tab(index, path);
    }

    fn save_tab(&mut self, index: usize, path: Option<&Path>) {
        let tab = &self.tabs[index];
        if self.saving.contains(&tab.id) || self.format_saves.contains_key(&tab.id) {
            return;
        }
        if path.is_none()
            && self.config.format_on_save
            && tab.preview.is_none()
            && tab.document.dirty()
            && self.start_format_save(index)
        {
            return;
        }
        self.save_tab_now(index, path);
    }

    fn save_tab_now(&mut self, index: usize, path: Option<&Path>) {
        let tab = &self.tabs[index];
        if tab.preview.is_some() {
            self.status = "Preview tabs are read-only".into();
            return;
        }
        if self.saving.contains(&tab.id) {
            return;
        }
        match tab.document.prepare_save(path) {
            Ok(save) => {
                self.saving.insert(tab.id);
                self.job(Job::Save(
                    tab.id,
                    save,
                    self.config
                        .local_history
                        .then(|| self.profile.history_path()),
                ));
                self.status = "Saving…".into();
            }
            Err(error) => self.status = error.to_string(),
        }
    }

    pub fn update(&mut self) -> bool {
        let mut changed = false;
        while let Ok(event) = self.receive.try_recv() {
            changed = true;
            match event {
                Event::Directory(generation, path, result) => {
                    self.pending_open -= 1;
                    if generation != self.explorer.generation {
                        continue;
                    }
                    match result {
                        Ok(index) => {
                            if self.root.as_ref() != Some(&path) {
                                self.reset_explorer();
                                self.clear_project_services();
                            }
                            self.remember_root(&path);
                            self.root = Some(path);
                            self.apply_index(index);
                            self.sidebar = true;
                            self.layout.side = SidePanel::Project;
                            self.status.clear();
                            self.recovery_needed = true;
                        }
                        Err(error) => {
                            self.status = format!("Could not open {}: {error}", path.display())
                        }
                    }
                }
                Event::ProjectFolders(path, entries) => self.project_picker_ready(path, entries),
                Event::Preview(title, result) => {
                    if !title.ends_with(" · Preview") {
                        self.pending_open = self.pending_open.saturating_sub(1);
                    }
                    match result {
                        Ok(preview) => self.show_preview(&title, preview),
                        Err(error) => self.status = error.to_string(),
                    }
                }
                Event::Open(generation, result) => {
                    self.pending_open -= 1;
                    match result {
                        Ok((document, detected_root)) => {
                            if let Some(index) = self
                                .tabs
                                .iter()
                                .position(|tab| tab.document.path() == document.path())
                            {
                                self.select_tab(index);
                            } else {
                                if self.root.is_none()
                                    && generation == self.explorer.generation
                                    && let Some(root) = detected_root
                                {
                                    self.project(root);
                                }
                                self.insert_tab(document);
                            }
                            self.status.clear();
                        }
                        Err(error) => self.status = error.to_string(),
                    }
                }
                Event::Save(id, result) => {
                    self.saving.remove(&id);
                    let quit = self.quit_after_save == Some(id);
                    if quit {
                        self.quit_after_save = None;
                    }
                    self.quit_ready |= quit && result.is_ok();
                    match result {
                        Ok(saved) => {
                            self.history.disk.remove(&id);
                            self.notify_saved(id);
                            if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                                tab.document.complete_save(saved);
                                self.status = format!("Saved {}", tab.document.title());
                                self.recovery_needed = true;
                            }
                        }
                        Err(error) => self.status = error.to_string(),
                    }
                }
                Event::Disk(states) => {
                    self.history.checking = false;
                    let active = self.tabs[self.active_tab()].id;
                    for (id, watch, state) in states {
                        if self.saving.contains(&id)
                            || self
                                .tabs
                                .iter()
                                .find(|tab| tab.id == id)
                                .and_then(|tab| tab.document.disk_watch())
                                .as_ref()
                                != Some(&watch)
                        {
                            continue;
                        }
                        let old = self.history.disk.insert(id, state).unwrap_or_default();
                        if id == active && state != old && state != DiskState::Current {
                            self.status = if state == DiskState::Missing {
                                "File removed or renamed on disk. Save As is available."
                            } else {
                                "File changed on disk. Compare with disk or reload."
                            }
                            .into();
                        }
                    }
                }
                Event::Reload(id, revision, result) => self.apply_reload(id, revision, result),
                Event::DiskDiff(result) => match result {
                    Ok(diff) => self.show_text("Disk diff", &diff),
                    Err(error) => self.status = error.to_string(),
                },
                Event::HistoryList(id, result) => self.history_list_ready(id, result),
                Event::HistoryDiff(id, revision, result) => match result {
                    Ok((rope, text)) => {
                        self.history.proposal = Some((id, revision, rope));
                        self.show_text("Local history diff", &text);
                    }
                    Err(error) => self.status = error.to_string(),
                },
                Event::Restore(Ok(session))
                    if self.tabs.len() == 1
                        && self.tabs[0].id == 0
                        && !self.tabs[0].document.dirty() =>
                {
                    if !session.documents.is_empty() {
                        self.tabs.clear();
                        for document in session.documents {
                            self.tabs.push(Tab {
                                id: self.next_id,
                                document,
                                pinned: false,
                                language: None,
                                preview: None,
                            });
                            self.next_id += 1;
                        }
                        self.select_tab(session.active.min(self.tabs.len() - 1));
                    }
                    if !session.layout.views.is_empty() {
                        self.views = session
                            .layout
                            .views
                            .into_iter()
                            .take(2)
                            .map(|view| {
                                let tab = view.tab.min(self.tabs.len() - 1);
                                let rope = self.tabs[tab].document.rope();
                                View {
                                    tab,
                                    top: view.top.min(rope.lines().saturating_sub(1)),
                                    left: view.left.min(rope.len()),
                                }
                            })
                            .collect();
                        self.active = session.layout.pane.min(self.views.len() - 1);
                        self.focus = session.layout.focus;
                        if let Some(sidebar) = session.layout.sidebar {
                            self.sidebar = sidebar;
                        }
                    }
                    self.layout = session.layout.workspace;
                    self.layout.split_ratio = self.layout.split_ratio.clamp(0.20, 0.80);
                    self.recent_roots = session.layout.recent_roots.into_iter().take(16).collect();
                    for (i, language) in session.layout.languages {
                        if let Some(tab) = self.tabs.get_mut(i) {
                            tab.language = Some(language);
                        }
                    }
                    for i in session.layout.pinned {
                        if let Some(tab) = self.tabs.get_mut(i) {
                            tab.pinned = true;
                        }
                    }
                    self.groups = (0..self.views.len())
                        .map(|pane| {
                            let group =
                                session.layout.groups.get(pane).cloned().unwrap_or_else(|| {
                                    if pane == 0 {
                                        (0..self.tabs.len()).collect()
                                    } else {
                                        vec![]
                                    }
                                });
                            let mut seen = HashSet::new();
                            let mut group: Vec<_> = group
                                .into_iter()
                                .filter(|&i| i < self.tabs.len() && seen.insert(i))
                                .collect();
                            if !group.contains(&self.views[pane].tab) {
                                group.push(self.views[pane].tab);
                            }
                            group
                        })
                        .collect();
                    if self.explorer.generation == 0
                        && let Some(root) = session.root
                    {
                        self.project(root);
                    }
                }
                Event::Restore(Err(error)) if error.kind() != io::ErrorKind::NotFound => {
                    self.status = format!("Recovery: {error}");
                }
                Event::Recovery(Err(error)) => {
                    self.recovery_needed = true;
                    self.status = format!("Recovery: {error}");
                }
                Event::DiscoveredLanguage(language, command, managed) => {
                    self.languages.installations.insert(language, command);
                    if language == "rust" {
                        self.languages.managed = managed;
                    }
                }
                Event::Config(Ok(config)) => {
                    self.language_config_changed(&config);
                    if config.mode != self.config.mode {
                        self.mode = config.mode;
                        self.vim = Vim::Normal;
                    }
                    if config.sidebar != self.config.sidebar {
                        self.sidebar = config.sidebar;
                    }
                    self.config = config;
                    self.status = "Configuration reloaded".into();
                }
                event @ Event::Preferences(_) => {
                    self.config_time = file_time(&self.profile.config_path());
                    self.preferences_result(event);
                }
                Event::SettingsExported(result) => {
                    self.status = match result {
                        Ok(()) => "Settings exported".into(),
                        Err(error) => error.to_string(),
                    }
                }
                Event::Config(Err(error)) => self.status = format!("Configuration: {error}"),
                Event::Find {
                    request,
                    tab,
                    revision,
                    result,
                } if request == self.find_request
                    && self.tabs[self.active_tab()].id == tab
                    && self.document().revision() == revision =>
                {
                    if let Some(range) = result {
                        self.document_mut().set_selections(vec![Selection {
                            anchor: range.start,
                            head: range.end,
                        }]);
                        self.reveal();
                        self.recovery_needed = true;
                    } else {
                        self.status = format!("No match for “{}”", self.find);
                    }
                }
                _ => {}
            }
        }
        let now = Instant::now();
        if now >= self.config_due {
            self.config_due = now + Duration::from_secs(1);
            self.check_open_files();
            let modified = file_time(&self.profile.config_path());
            if modified != self.config_time {
                self.config_time = modified;
                self.job(Job::Config(self.profile.clone()));
            }
        }
        changed |= self.flush_format_saves(now);
        changed |= self.update_idle_saves(now);
        if now >= self.recovery_due {
            self.recovery_due = now + Duration::from_secs(self.config.recovery_seconds);
            self.recover();
            if self.recovery_enabled
                && self.config.auto_save
                && self.config.auto_save_delay_ms.is_none()
            {
                for index in 0..self.tabs.len() {
                    let doc = &self.tabs[index].document;
                    if doc.dirty() && doc.path().is_some() {
                        self.save_tab(index, None);
                    }
                }
            }
        }
        self.project_picker_update();
        self.language_update();
        changed | self.vim_hint_update(now) | self.services_update() | self.project_tools_update()
    }

    fn update_idle_saves(&mut self, now: Instant) -> bool {
        let Some(delay) = self
            .config
            .auto_save_delay_ms
            .filter(|_| self.recovery_enabled && self.config.auto_save)
        else {
            self.idle_saves.clear();
            return false;
        };
        let delay = Duration::from_millis(delay.min(86_400_000));
        let mut changed = false;
        for index in 0..self.tabs.len() {
            let tab = &self.tabs[index];
            if !tab.document.dirty() || tab.document.path().is_none() {
                self.idle_saves.remove(&tab.id);
                continue;
            }
            let revision = tab.document.revision();
            let entry = self
                .idle_saves
                .entry(tab.id)
                .or_insert((revision, Some(now + delay)));
            if entry.0 != revision {
                *entry = (revision, Some(now + delay));
            }
            if entry.1.is_some_and(|deadline| now >= deadline)
                && !self.saving.contains(&tab.id)
                && !self.format_saves.contains_key(&tab.id)
            {
                entry.1 = None;
                self.save_tab(index, None);
                changed = true;
            }
        }
        changed
    }

    fn flush_format_saves(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for index in 0..self.tabs.len() {
            let id = self.tabs[index].id;
            if self
                .format_saves
                .get(&id)
                .is_some_and(|deadline| now >= *deadline)
            {
                self.format_saves.remove(&id);
                self.save_tab_now(index, None);
                changed = true;
            }
        }
        changed
    }

    pub fn disable_recovery(&mut self) {
        self.recovery_enabled = false;
        self.config.auto_save = false;
    }

    fn recover(&mut self) {
        if !self.recovery_enabled || !self.recovery_needed {
            return;
        }
        let active = self.active_tab();
        let layout = SessionLayout {
            views: self
                .views
                .iter()
                .map(|view| SessionView {
                    tab: view.tab,
                    top: view.top,
                    left: view.left,
                })
                .collect(),
            pane: self.active,
            sidebar: Some(self.sidebar),
            focus: self.focus,
            workspace: self.layout.clone(),
            pinned: self
                .tabs
                .iter()
                .enumerate()
                .filter(|(_, tab)| tab.pinned)
                .map(|(i, _)| i)
                .collect(),
            groups: self.groups.clone(),
            recent_roots: self.recent_roots.clone(),
            languages: self
                .tabs
                .iter()
                .enumerate()
                .filter_map(|(i, tab)| tab.language.clone().map(|value| (i, value)))
                .collect(),
        };
        let snapshot = SessionSnapshot::capture(
            self.tabs.iter().map(|tab| &tab.document),
            active,
            self.root.clone(),
            layout,
        );
        self.job(Job::Recovery(self.profile.recovery_path(), snapshot));
        self.recovery_needed = false;
    }

    pub fn should_quit(&self) -> bool {
        self.quit_ready
    }

    pub fn shutdown(&mut self) {
        self.config.auto_save = false;
        self.format_saves
            .values_mut()
            .for_each(|deadline| *deadline = Instant::now());
        self.flush_format_saves(Instant::now());
        if self.busy() {
            let (done, wait) = std::sync::mpsc::channel();
            self.job(Job::Barrier(done));
            let _ = wait.recv();
        }
        self.update();
        self.recover();
        self.send.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    pub fn mode_name(&self) -> &'static str {
        match (self.mode, self.vim) {
            (Mode::Standard, _) => "STANDARD",
            (Mode::Emacs, _) => "EMACS",
            (Mode::Custom, _) => "CUSTOM",
            (Mode::Helix, Vim::Normal | Vim::Command) => "HELIX",
            (Mode::Helix, Vim::Visual) => "SELECT",
            (_, Vim::Normal) => "NORMAL",
            (_, Vim::Insert) => "INSERT",
            (_, Vim::Visual) => "VISUAL",
            (_, Vim::VisualLine) => "VISUAL LINE",
            (_, Vim::VisualBlock) => "VISUAL BLOCK",
            (_, Vim::Replace) => "REPLACE",
            (_, Vim::OperatorPending) => "OPERATOR",
            (_, Vim::Command) => "COMMAND",
        }
    }

    pub fn prompt(&mut self, kind: PromptKind) {
        if kind == PromptKind::Vim {
            self.modal.reset_history_cursor();
        }
        self.prompt = Some(Prompt {
            kind,
            text: String::new(),
            selected: 0,
            replace_on_input: false,
        });
    }

    pub fn terminal_confirmation_label(&self) -> String {
        self.project_command_label().map_or_else(
            || "Type run to execute".into(),
            |cmd| format!("Type run to execute {} in the terminal", cmd),
        )
    }

    pub fn argument_label(&self) -> String {
        self.argument_for.replace('-', " ").to_uppercase()
    }

    pub fn prompt_results(&self, limit: usize) -> Vec<(String, String)> {
        let Some(prompt) = &self.prompt else {
            return vec![];
        };
        let query = prompt.text.to_lowercase();
        let matching = |value: &str| {
            let text = value.to_lowercase();
            let mut letters = text.chars();
            query
                .chars()
                .all(|wanted| letters.by_ref().any(|c| c == wanted))
        };
        match prompt.kind {
            PromptKind::Vim => self.vim_ex_results(&prompt.text, limit),
            PromptKind::Themes => self.theme_results(limit),
            PromptKind::SettingValue => self.color_results(limit),
            PromptKind::VimHelp => self.vim_help_results(&prompt.text, limit),
            PromptKind::Commands => COMMANDS
                .iter()
                .filter(|(id, label, _)| matching(label) || matching(id))
                .take(limit)
                .map(|(id, label, key)| (format!("{label}    {key}"), (*id).into()))
                .collect(),
            PromptKind::Files => self
                .index
                .files
                .iter()
                .filter_map(|path| {
                    let displayed = self
                        .root
                        .as_ref()
                        .and_then(|root| path.strip_prefix(root).ok())
                        .unwrap_or(path)
                        .display()
                        .to_string();
                    matching(&displayed).then(|| (displayed, path.to_string_lossy().into_owned()))
                })
                .take(limit)
                .collect(),
            PromptKind::ProjectFolder => self.project_picker_results(limit),
            PromptKind::Workspaces => {
                let actions = std::iter::once(("Open project folder…", explorer::OPEN_PROJECT))
                    .chain(
                        self.root
                            .as_ref()
                            .map(|_| ("Close current project", explorer::CLOSE_PROJECT)),
                    );
                actions
                    .filter(|(label, _)| matching(label))
                    .map(|(label, action)| (label.into(), action.into()))
                    .chain(self.recent_roots.iter().filter_map(|path| {
                        let path = path.to_str()?;
                        matching(path).then(|| (path.into(), path.into()))
                    }))
                    .take(limit)
                    .collect()
            }
            PromptKind::Symbols => self.symbol_results(matching, limit),
            PromptKind::Languages => self.language_results(matching, limit),
            PromptKind::SearchResults => self.search_results(matching, limit),
            PromptKind::LocalHistory => self.history_results(limit),
            PromptKind::KeyCommands => self.key_commands(matching, limit),
            PromptKind::Leader => self.leader_results(matching, limit),
            PromptKind::Settings => {
                let values = self.config.settings_values();
                self.settings_indices(limit)
                    .into_iter()
                    .map(|index| {
                        let setting = &SETTINGS[index];
                        (
                            format!("{}  ·  {}", setting.name, setting.value(&values)),
                            index.to_string(),
                        )
                    })
                    .collect()
            }
            kind => self.service_results(kind, limit),
        }
    }

    pub fn choose_prompt_result(&mut self, index: usize) -> Option<Effect> {
        let prompt = self.prompt.as_mut()?;
        prompt.selected = index;
        let kind = prompt.kind;
        match kind {
            PromptKind::SettingValue if self.editing_color().is_some() => {
                if let Some((_, chosen)) = self.color_results(index + 1).get(index) {
                    self.set_preference_value(chosen);
                }
                None
            }
            PromptKind::Vim => {
                self.complete_vim_command(index);
                None
            }
            PromptKind::ProjectFolder
                if self
                    .project_picker_results(index + 1)
                    .get(index)
                    .is_some_and(|(label, _)| label != "Open this folder") =>
            {
                self.project_picker_tab();
                None
            }
            _ => self.accept_prompt(),
        }
    }

    fn complete_vim_command(&mut self, index: usize) {
        let Some((_, completion)) = self.prompt_results(index + 1).into_iter().nth(index) else {
            return;
        };
        if !completion.is_empty()
            && let Some(prompt) = &mut self.prompt
        {
            prompt.text = completion;
            prompt.selected = 0;
        }
    }

    fn accept_prompt(&mut self) -> Option<Effect> {
        let result = self.prompt_results(4000);
        let folder = self.project_picker_target();
        let is_color = self.editing_color().is_some();
        let prompt = self.prompt.take()?;
        let text = prompt.text.trim();
        match prompt.kind {
            PromptKind::Commands => {
                let command = text.split_once(' ').map_or(text, |(id, _)| id);
                let is_command = COMMANDS.iter().any(|item| item.0 == command);
                if is_command {
                    return self.command(text);
                }
                return result
                    .get(prompt.selected)
                    .and_then(|(_, id)| self.command(id));
            }
            PromptKind::Argument if !text.is_empty() => {
                return self.command(&format!("{} {text}", self.argument_for));
            }
            PromptKind::ProjectFolder => {
                if let Some(path) = folder {
                    self.project(path);
                }
            }
            PromptKind::Workspaces => {
                match result
                    .get(prompt.selected)
                    .map(|(_, target)| target.as_str())
                {
                    Some(explorer::OPEN_PROJECT) => self.open_project_picker(),
                    Some(explorer::CLOSE_PROJECT) => self.close_project(),
                    Some(path) => self.project(PathBuf::from(path)),
                    None => self.open_project_picker(),
                }
            }
            PromptKind::Symbols => {
                if let Some((_, offset)) = result.get(prompt.selected)
                    && let Ok(offset) = offset.parse()
                {
                    self.jump_to(offset);
                }
            }
            PromptKind::Leader => {
                return result
                    .get(prompt.selected)
                    .and_then(|(_, command)| self.command(command));
            }
            PromptKind::Settings => {
                if let Some((_, id)) = result.get(prompt.selected)
                    && let Ok(index) = id.parse()
                {
                    self.edit_setting(index);
                }
            }
            PromptKind::SettingValue => {
                let value = if is_color && (prompt.selected > 0 || text.is_empty()) {
                    result.get(prompt.selected).map_or(text, |(_, value)| value)
                } else {
                    text
                };
                self.set_preference_value(value);
            }
            PromptKind::Themes => {
                if let Some((_, key)) = result.get(prompt.selected) {
                    self.set_theme(key);
                }
            }
            PromptKind::Languages => {
                if let Some((_, id)) = result.get(prompt.selected) {
                    self.set_language(id);
                }
            }
            PromptKind::Trust if text == "trust" => self.set_project_trust(true),
            PromptKind::ProjectSearch => self.search_project(text.into(), None),
            PromptKind::ProjectFindReplace if !text.is_empty() => self.replacement_prompt(text),
            PromptKind::ProjectReplacement => self.replace_project(&prompt.text),
            PromptKind::RunProject => self.execute_project_tool(text),
            PromptKind::ConfirmGit => self.confirm_git(text),
            PromptKind::KeyCommands => {
                if let Some((_, id)) = result.get(prompt.selected) {
                    self.record_for_command(id);
                }
            }
            PromptKind::LocalHistory => {
                if let Some((_, id)) = result.get(prompt.selected)
                    && let Ok(index) = id.parse()
                {
                    self.view_history(index);
                }
            }
            PromptKind::SearchResults => {
                if let Some((_, id)) = result.get(prompt.selected)
                    && let Ok(index) = id.parse()
                {
                    self.open_search_result(index);
                }
            }
            PromptKind::Completion | PromptKind::Locations => {
                if let Some((_, original)) = result.get(prompt.selected) {
                    self.choose_service_result(prompt.kind, original);
                }
            }
            PromptKind::Files => {
                if let Some((_, name)) = result.get(prompt.selected) {
                    self.open(PathBuf::from(name));
                }
            }
            PromptKind::Open if !text.is_empty() => {
                let path = PathBuf::from(text);
                if path.is_dir() {
                    match absolute_path(&path) {
                        Ok(root) => self.project(root),
                        Err(error) => self.status = error.to_string(),
                    }
                } else {
                    self.open(path);
                }
            }
            PromptKind::Save if !text.is_empty() => self.save(Some(Path::new(text))),
            PromptKind::Find if !text.is_empty() => {
                self.find = text.into();
                self.find_next();
            }
            PromptKind::Vim => return self.vim_ex(text),
            PromptKind::VimSearch if !text.is_empty() => self.vim_find(text),
            PromptKind::VimHelp => {
                if let Some((label, _)) = result.get(prompt.selected) {
                    self.status = label.clone();
                }
            }
            _ => {}
        }
        None
    }

    pub fn command(&mut self, command: &str) -> Option<Effect> {
        let (id, argument) = command.split_once(' ').unwrap_or((command, ""));
        match id {
            "palette" => self.prompt(PromptKind::Commands),
            "open" if !argument.is_empty() => self.open(PathBuf::from(argument)),
            "open" => self.prompt(PromptKind::Open),
            "files" => self.prompt(PromptKind::Files),
            "save" if self.document().path().is_none() => self.prompt(PromptKind::Save),
            "save" => self.save(None),
            "save-as" => self.prompt(PromptKind::Save),
            "save-all" => {
                for index in 0..self.tabs.len() {
                    let doc = &self.tabs[index].document;
                    if doc.dirty() && doc.path().is_some() {
                        self.save_tab(index, None);
                    }
                }
            }
            "reload-file" => self.reload_from_disk(false),
            "markdown-preview" => self.open_markdown_preview(),
            "disk-diff" => self.reload_from_disk(true),
            "local-history" => self.list_local_history(),
            "restore-local-history" => self.apply_history(),
            "find" => self.prompt(PromptKind::Find),
            "next-match" => self.find_next(),
            "new" => self.show_text("Untitled", ""),
            "undo" => {
                if self.document_mut().undo() {
                    self.recovery_needed = true;
                    self.reveal();
                }
            }
            "redo" => {
                if self.document_mut().redo() {
                    self.recovery_needed = true;
                    self.reveal();
                }
            }
            "split" if self.views.len() > 1 && self.layout.split == SplitAxis::Vertical => {
                self.unsplit()
            }
            "split" => self.split(SplitAxis::Vertical),
            "split-down" if self.views.len() > 1 && self.layout.split == SplitAxis::Horizontal => {
                self.unsplit()
            }
            "split-down" => self.split(SplitAxis::Horizontal),
            "unsplit" => self.unsplit(),
            "pin-tab" => self.pin_tab(self.active_tab()),
            "move-tab" => {
                if self.views.len() == 2 {
                    self.move_tab(self.active, self.active_tab(), 1 - self.active);
                }
            }
            "workspaces" => self.prompt(PromptKind::Workspaces),
            "project-open" => self.open_project_picker(),
            "project-close" => self.close_project(),
            "explorer-up" => self.explorer_up(),
            "explorer-back" => self.explorer_history(true),
            "explorer-forward" => self.explorer_history(false),
            "project-panel" => self.show_side(SidePanel::Project),
            "settings" => {
                self.preferences.category = None;
                self.prompt(PromptKind::Settings);
            }
            "theme-picker" => self.open_theme_picker(),
            "appearance" | "appearance-colors" => {
                self.prompt(PromptKind::Settings);
                self.choose_settings_category(Some(if id == "appearance" {
                    "Appearance"
                } else {
                    "Colors"
                }));
            }
            "settings-toml" => self.open(self.profile.config_path()),
            "keybindings" => self.prompt(PromptKind::KeyCommands),
            "settings-import" if !argument.is_empty() => {
                self.job(Job::ImportSettings(self.profile.clone(), argument.into()))
            }
            "settings-export" if !argument.is_empty() => {
                self.job(Job::ExportSettings(self.profile.clone(), argument.into()))
            }
            "settings-import" | "settings-export" => {
                self.argument_for = id.to_owned();
                self.prompt(PromptKind::Argument);
            }
            "show-terminal" => self.show_terminal(),
            "toggle-outline" => {
                self.layout.outline = !self.layout.outline;
                self.workspace_changed();
            }
            "symbols" => self.prompt(PromptKind::Symbols),
            "language-mode" => self.prompt(PromptKind::Languages),
            "project-info" => self.project_overview(),
            "project-search" => self.prompt(PromptKind::ProjectSearch),
            "project-replace" => self.prompt(PromptKind::ProjectFindReplace),
            "apply-project-replace" => self.apply_project_replacement(),
            "project-run" => self.project_tool(false),
            "project-test" => self.project_tool(true),
            "conflict-ours" | "conflict-theirs" => self.resolve_markers(id == "conflict-theirs"),
            "git-commit" | "git-stash" | "git-switch" | "git-apply-stash" => {
                if argument.is_empty() {
                    self.argument_for = id.to_owned();
                    self.prompt(PromptKind::Argument);
                } else {
                    self.request_git(id, argument);
                }
            }
            "language-server" => self.language_server_information(),
            "lsp-restart" => self.restart_language_server(),
            "lsp-logs" => self.show_dock(DockPanel::Output),
            "lsp-pin" if !argument.is_empty() => self.pin_language_server(argument),
            "lsp-install" if !argument.is_empty() => self.install_language_server(argument),
            "lsp-install" | "lsp-pin" => {
                self.argument_for = id.to_owned();
                self.prompt(PromptKind::Argument);
            }
            "trust-project" => self.request_project_trust(),
            "untrust-project" => self.set_project_trust(false),
            "dock-problems" => self.show_dock(DockPanel::Problems),
            "dock-output" => self.show_dock(DockPanel::Output),
            "dock-debug" => self.show_dock(DockPanel::Debug),
            "dock-close" => self.hide_dock(),
            "focus-panel" => self.cycle_panel_focus(),
            "move-sidebar" => {
                self.layout.side_right = !self.layout.side_right;
                self.workspace_changed();
            }
            "grow-panel" => self.resize_focused(24),
            "shrink-panel" => self.resize_focused(-24),
            "switch-pane" => {
                self.active = (self.active + 1) % self.views.len();
                self.recovery_needed = true;
            }
            "next-tab" => self.next_tab(),
            "close" => self.close_at(self.active_tab()),
            "copy" => return Some(Effect::Copy(self.selected_text())),
            "cut" => {
                let text = self.selected_text();
                if !text.is_empty() {
                    self.replace("", false, false);
                }
                return Some(Effect::Copy(text));
            }
            "paste" => return Some(Effect::Paste),
            "select-all" => {
                let len = self.document().rope().len();
                self.document_mut().set_selections(vec![Selection {
                    anchor: 0,
                    head: len,
                }]);
            }
            "focus" => {
                self.focus = !self.focus;
                self.terminal_focus(false);
                self.recovery_needed = true;
            }
            "sidebar" => {
                self.sidebar = !self.sidebar;
                self.recovery_needed = true;
            }
            "fold" => self.fold(),
            "cursor-below" => self.add_cursor(1),
            "cursor-above" => self.add_cursor(-1),
            "standard" => self.mode = Mode::Standard,
            "vim-help" => self.prompt(PromptKind::VimHelp),
            "vim-tutor" => self.start_vim_tutor(),
            "vim" => {
                self.modal.cancel();
                self.mode = Mode::Vim;
                self.vim = Vim::Normal;
            }
            "emacs" => self.mode = Mode::Emacs,
            "custom" => self.mode = Mode::Custom,
            "helix" => {
                self.mode = Mode::Helix;
                self.vim = Vim::Normal;
            }
            "record" => self.toggle_record(),
            "replay" => return self.replay(),
            "zoom-in" => self.config.font_size = (self.config.font_size + 1).min(40),
            "zoom-out" => self.config.font_size = self.config.font_size.saturating_sub(1).max(9),
            "quit" => return Some(Effect::Quit),
            "rename" | "extension" | "ai-plan" | "ai-build" | "ai-analyze" | "debug-start"
            | "git-stage" | "git-unstage" | "debug-scopes" | "debug-variables"
                if argument.is_empty() =>
            {
                self.argument_for = id.to_owned();
                self.prompt(PromptKind::Argument);
            }
            "" => {}
            _ => {
                if !self.service_command(id, argument) {
                    self.status = format!("Unknown command: {id}");
                }
            }
        }
        None
    }

    pub fn close_at(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        if self.tabs[index].document.dirty() {
            self.status = "Save this tab before closing".into();
            return;
        }
        self.services.closed(self.tabs[index].id);
        self.history.disk.remove(&self.tabs[index].id);
        self.idle_saves.remove(&self.tabs[index].id);
        self.format_saves.remove(&self.tabs[index].id);
        self.tabs.remove(index);
        for group in &mut self.groups {
            group.retain(|&i| i != index);
            for i in group {
                if *i > index {
                    *i -= 1;
                }
            }
        }
        if self.tabs.is_empty() {
            self.tabs.push(Tab {
                id: 0,
                pinned: false,
                language: None,
                preview: None,
                document: Document::scratch("Untitled", ""),
            });
        }
        for (pane, view) in self.views.iter_mut().enumerate() {
            if view.tab > index {
                view.tab -= 1;
            } else if view.tab == index {
                *view = View {
                    tab: self.groups[pane]
                        .last()
                        .copied()
                        .unwrap_or_else(|| index.min(self.tabs.len() - 1)),
                    ..View::default()
                };
            }
        }
        for (group, view) in self.groups.iter_mut().zip(&self.views) {
            if !group.contains(&view.tab) {
                group.push(view.tab);
            }
        }
        self.reveal_tree_file();
        self.recovery_needed = true;
    }

    pub fn text(&mut self, text: &str) {
        self.vim_record_text(text);
        self.insert_text(text);
        self.check_vim_tutor();
    }

    fn insert_text(&mut self, text: &str) {
        if self.recording && !self.replaying && self.recorded.len() < 4096 {
            self.recorded.push(Input::Text(text.into()));
        }
        if let Some(prompt) = &mut self.prompt {
            if std::mem::take(&mut prompt.replace_on_input) {
                prompt.text.clear();
            }
            prompt.text.extend(text.chars().filter(|c| !c.is_control()));
            prompt.selected = 0;
        } else if self.terminal_focused() {
            self.terminal_bytes(text.as_bytes().to_vec());
        } else if self.mode == Mode::Vim && self.vim == Vim::Replace {
            self.vim_replace_text(text);
        } else if (!matches!(self.mode, Mode::Vim | Mode::Helix) || self.vim == Vim::Insert)
            && !self.insert_pair(text)
        {
            self.replace(text, false, false);
        }
    }

    pub fn paste(&mut self, text: &str) {
        if self.prompt.is_some() {
            self.text(text);
        } else if self.terminal_focused() {
            if let Some(terminal) = self.terminal()
                && let Err(error) = terminal.paste(text)
            {
                self.status = error.to_string();
            }
        } else {
            self.replace(text, false, false);
        }
    }

    pub fn key(&mut self, key: Key) -> (bool, Option<Effect>) {
        let chord = key.chord();
        self.vim_record_key(&key);
        let result = self.handle_key(key, &chord);
        self.check_vim_tutor();
        result
    }

    fn handle_key(&mut self, key: Key, chord: &str) -> (bool, Option<Effect>) {
        if self.recording
            && !self.replaying
            && !matches!(chord, "f8" | "f9")
            && self.recorded.len() < 4096
        {
            self.recorded.push(Input::Key(key.clone()));
        }
        let handled = |effect| (true, effect);
        if self
            .prompt
            .as_ref()
            .is_some_and(|prompt| prompt.kind == PromptKind::KeyRecord)
        {
            self.record_binding(&key);
            return handled(None);
        }
        if self.prompt.is_some() {
            if self
                .prompt
                .as_ref()
                .is_some_and(|p| p.kind == PromptKind::Leader)
                && let Some(command) = self.leader_key(&key)
            {
                self.prompt = None;
                return handled(self.command(command));
            }
            match chord {
                "escape" => {
                    self.prompt = None;
                    if self.vim == Vim::Command {
                        self.vim = Vim::Normal;
                    }
                }
                "ctrl+p" | "ctrl+n"
                    if self
                        .prompt
                        .as_ref()
                        .is_some_and(|p| p.kind == PromptKind::Vim) =>
                {
                    self.vim_ex_history(chord == "ctrl+p");
                }
                "tab"
                    if self
                        .prompt
                        .as_ref()
                        .is_some_and(|p| p.kind == PromptKind::ProjectFolder) =>
                {
                    self.project_picker_tab()
                }
                "tab"
                    if self
                        .prompt
                        .as_ref()
                        .is_some_and(|p| p.kind == PromptKind::Vim) =>
                {
                    self.complete_vim_command(self.prompt.as_ref().unwrap().selected);
                }
                "enter" => {
                    if let Some(prompt) = &self.prompt
                        && prompt.kind == PromptKind::Vim
                        && prompt.selected > 0
                    {
                        self.complete_vim_command(prompt.selected);
                    }
                    return handled(self.accept_prompt());
                }
                "backspace" => {
                    use unicode_segmentation::UnicodeSegmentation;
                    let prompt = self.prompt.as_mut().unwrap();
                    if std::mem::take(&mut prompt.replace_on_input) {
                        prompt.text.clear();
                    } else if let Some((index, _)) = prompt.text.grapheme_indices(true).next_back()
                    {
                        prompt.text.truncate(index);
                    }
                    prompt.selected = 0;
                }
                "up" => {
                    let p = self.prompt.as_mut().unwrap();
                    p.selected = p.selected.saturating_sub(1);
                }
                "down" => {
                    let length = self.prompt_results(4000).len();
                    let p = self.prompt.as_mut().unwrap();
                    p.selected = (p.selected + 1).min(length.saturating_sub(1));
                }
                "ctrl+a" => self.prompt.as_mut().unwrap().replace_on_input = true,
                "ctrl+v" => return handled(Some(Effect::Paste)),
                _ => return (false, None),
            }
            return handled(None);
        }
        if let Some(result) = self.panel_key(&key) {
            return handled(result);
        }
        if let Some(action) = self.bound_command(chord) {
            return handled(action.and_then(|command| self.command(&command)));
        }
        if let Some(result) = self.terminal_key(&key) {
            return result;
        }
        if self.mode == Mode::Emacs && self.emacs_key(chord) {
            return handled(None);
        }
        let command = match chord {
            "ctrl+shift+p" => "palette",
            "ctrl+p" => "files",
            "ctrl+o" if self.mode != Mode::Vim || self.vim == Vim::Insert => "open",
            "ctrl+n" => "new",
            "ctrl+s" => "save",
            "ctrl+shift+s" => "save-as",
            "ctrl+z" => "undo",
            "ctrl+shift+z" | "ctrl+y" => "redo",
            "ctrl+q" => "quit",
            "ctrl+tab" => "next-tab",
            "ctrl+w" if self.mode != Mode::Emacs => "close",
            "ctrl+f" if self.mode != Mode::Emacs => "find",
            "f3" => "next-match",
            "ctrl+\\" => "split",
            "ctrl+shift+\\" => "split-down",
            "ctrl+alt+o" => "workspaces",
            "ctrl+alt+shift+o" => "project-open",
            "ctrl+shift+o" => "symbols",
            "ctrl+shift+f" => "project-search",
            "ctrl+shift+h" => "project-replace",
            "ctrl+," => "settings",
            "shift+f6" => "focus-panel",
            "f6" => "switch-pane",
            "f11" => "focus",
            "ctrl+b" if self.mode != Mode::Emacs => "sidebar",
            "ctrl+l" => "fold",
            "ctrl+alt+down" => "cursor-below",
            "ctrl+alt+up" => "cursor-above",
            "ctrl+r"
                if self.mode == Mode::Vim && !matches!(self.vim, Vim::Insert | Vim::Replace) =>
            {
                "redo"
            }
            "f8" => "record",
            "f9" => "replay",
            "f1" => "palette",
            "ctrl+`" => "terminal",
            "f5" => "project-run",
            "f7" => "project-test",
            "f10" => "terminal-switch",
            "f12" => "terminal-focus",
            "ctrl+space" => "complete",
            "f2" => "definition",
            "shift+f2" => "references",
            "f4" => "rename",
            "ctrl+=" | "ctrl+shift++" => "zoom-in",
            "ctrl+-" => "zoom-out",
            _ => "",
        };
        if !command.is_empty() {
            return handled(self.command(command));
        }
        if matches!(self.mode, Mode::Vim | Mode::Helix)
            && self.vim == Vim::Normal
            && !self.vim_literal_key()
            && chord == "space"
        {
            self.prompt(PromptKind::Leader);
            return handled(None);
        }
        if self.mode == Mode::Helix
            && self.vim != Vim::Insert
            && let Some(effect) = self.helix_key(&key)
        {
            return handled(effect);
        }
        if self.mode == Mode::Vim
            && let Some(effect) = self.vim_key(&key)
        {
            return handled(effect);
        }

        match key.name.as_str() {
            "left" | "right" | "up" | "down" | "home" | "end" | "page-up" | "page-down" => {
                self.motion(&key.name, key.shift || self.vim_visual(), key.ctrl);
            }
            "escape" if matches!(self.mode, Mode::Vim | Mode::Helix) => {
                self.vim = Vim::Normal;
                self.modal.cancel();
            }
            "escape" => {
                let head = self.document().selections()[0].head;
                self.document_mut()
                    .set_selections(vec![Selection::caret(head)]);
                self.emacs_mark = false;
            }
            "backspace" if !self.vim_normal() => self.replace("", true, false),
            "delete" if !self.vim_normal() => self.replace("", false, true),
            "enter" if !self.vim_normal() => {
                self.smart_newline();
            }
            "tab" if !self.vim_normal() => {
                self.replace(&" ".repeat(self.config.tab_width as usize), false, false)
            }
            "c" | "x" if key.ctrl => {
                let text = self.selected_text();
                if key.name == "x" && !text.is_empty() {
                    self.replace("", false, false);
                }
                return handled(Some(Effect::Copy(text)));
            }
            "v" if key.ctrl => return handled(Some(Effect::Paste)),
            "a" if key.ctrl => {
                let len = self.document().rope().len();
                self.document_mut().set_selections(vec![Selection {
                    anchor: 0,
                    head: len,
                }]);
            }
            _ => return (false, None),
        }
        handled(None)
    }

    fn vim_normal(&self) -> bool {
        matches!(self.mode, Mode::Vim | Mode::Helix)
            && matches!(self.vim, Vim::Normal | Vim::OperatorPending)
    }
    fn vim_visual(&self) -> bool {
        matches!(self.mode, Mode::Vim | Mode::Helix)
            && matches!(self.vim, Vim::Visual | Vim::VisualLine | Vim::VisualBlock)
    }

    fn replace(&mut self, text: &str, backward: bool, forward: bool) {
        if self.tabs[self.active_tab()].preview.is_some() {
            return;
        }
        let doc = self.document_mut();
        let normalized;
        let text = if doc.newline() == "\r\n" && text.contains('\n') {
            normalized = text.replace("\r\n", "\n").replace('\n', "\r\n");
            &normalized
        } else {
            text
        };
        match doc.edit_selections(text, backward, forward) {
            Ok(true) => {
                self.recovery_needed = true;
                self.status.clear();
                self.vim_note_edit();
                self.reveal();
            }
            Ok(false) => {}
            Err(error) => self.status = error.to_string(),
        }
    }

    pub fn select_at(&mut self, pane: usize, offset: usize, extend: bool, multi: bool) {
        self.active = pane;
        let doc = self.document_mut();
        let mut selections = doc.selections().to_vec();
        let offset = doc.rope().boundary_before_or_at(offset);
        if extend {
            selections[0].head = offset;
        } else if multi {
            selections.push(Selection::caret(offset));
        } else {
            selections = vec![Selection::caret(offset)];
        }
        doc.set_selections(selections);
        self.recovery_needed = true;
    }

    pub fn scroll(&mut self, pane: usize, lines: isize) {
        let view = &mut self.views[pane];
        let count = self.tabs[view.tab].document.rope().lines();
        view.top = view
            .top
            .saturating_add_signed(lines)
            .min(count.saturating_sub(1));
        self.recovery_needed = true;
    }

    pub fn reveal(&mut self) {
        let doc = self.document();
        let caret = doc.selections()[0].head;
        let line = doc.rope().line_of(caret);
        let column = caret - doc.rope().line_start(line);
        let folds = doc.folds().to_vec();
        let view = &mut self.views[self.active];
        let height = self.height.max(1);
        let hidden: usize = folds
            .iter()
            .map(|fold| {
                line.saturating_add(1)
                    .min(fold.end)
                    .saturating_sub(view.top.max(fold.start + 1))
            })
            .sum();
        if line < view.top {
            view.top = line;
        }
        if line.saturating_sub(view.top).saturating_sub(hidden) >= height {
            view.top = line.saturating_sub(height - 1);
        }
        let width = self.width.max(12);
        if column < view.left {
            view.left = column;
        }
        if column >= view.left + width {
            view.left = column.saturating_sub(width / 2);
        }
    }

    pub fn selected_text(&self) -> String {
        let doc = self.document();
        doc.selections()
            .iter()
            .filter(|s| !s.range().is_empty())
            .map(|s| doc.rope().slice(s.range()))
            .collect::<Vec<_>>()
            .join(doc.newline())
    }

    fn toggle_record(&mut self) {
        if !self.recording {
            self.recorded.clear();
        }
        self.recording = !self.recording;
        self.status = if self.recording {
            "Recording macro".into()
        } else {
            format!("Recorded {} inputs", self.recorded.len())
        };
    }

    fn replay(&mut self) -> Option<Effect> {
        if self.replaying {
            return None;
        }
        self.replaying = true;
        let effect = self
            .recorded
            .clone()
            .into_iter()
            .find_map(|input| match input {
                Input::Key(key) => self.key(key).1,
                Input::Text(text) => {
                    self.text(&text);
                    None
                }
            });
        self.replaying = false;
        effect
    }

    pub fn apply_edits(&mut self, edits: Vec<Edit>) -> io::Result<bool> {
        if self.tabs[self.active_tab()].preview.is_some() {
            return Err(io::Error::other("Preview tabs are read-only"));
        }
        let applied = self.document_mut().apply(edits)?;
        if applied {
            self.recovery_needed = true;
            self.vim_note_edit();
            self.reveal();
        }
        Ok(applied)
    }
}

fn file_time(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

#[cfg(test)]
mod vim_suggestion_tests {
    use super::*;
    #[test]
    fn suggests_write_quit_and_preserves_command_arguments() {
        assert_eq!(
            vim_suggestions("wq", 8)
                .iter()
                .map(|(_, id)| id.as_str())
                .collect::<Vec<_>>(),
            ["wq"]
        );
        assert_eq!(vim_suggestions("e a file", 1)[0].1, "e a file");
        assert_eq!(vim_suggestions("42", 1)[0].1, "42");
        assert_eq!(vim_suggestions("", 100).len(), VIM_COMMANDS.len());
    }
}
