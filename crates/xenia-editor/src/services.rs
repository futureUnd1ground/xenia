use crate::language::{ServerState, language_group};
use crate::{DockPanel, Editor, Effect, Key, PanelFocus, PromptKind, Rope, Selection, SidePanel};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io,
    ops::Range,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender, SyncSender, TrySendError},
    time::{Duration, Instant},
};
use xenia_ai::{Context, Mode as AiMode, Proposal, Response};
use xenia_core::{Change, Edit};
use xenia_dap::Debugger;
use xenia_lsp::{
    Client, Position, TextEdit,
    syntax::{Parser, Span, Symbol},
};
use xenia_terminal::Terminal;

type ClientKey = (PathBuf, String, Vec<String>);

#[derive(Clone, Debug)]
pub enum Task {
    Complete,
    Definition,
    References,
    Rename(String),
    Format(u8),
    FormatOnSave(u8, Instant),
    Hover,
}

#[derive(Clone)]
struct Target {
    tab: u64,
    revision: u64,
    uri: String,
}

struct Request {
    root: PathBuf,
    path: PathBuf,
    language: String,
    command: Vec<String>,
    tab: u64,
    revision: u64,
    rope: Rope,
    head: usize,
    change: Option<Change>,
    task: Option<Task>,
}

enum Job {
    Lsp(Request),
    Close(u64),
    StopLanguageServers,
    DidSave(u64),
    DebugStart {
        command: Vec<String>,
        root: PathBuf,
        program: PathBuf,
        breaks: HashMap<PathBuf, Vec<usize>>,
    },
    DebugBreak(PathBuf, Vec<usize>),
    DebugCommand(&'static str, Option<u64>),
}

enum Event {
    TerminalStarted(String, Box<io::Result<Terminal>>),
    Message(String),
    Output(String, String),
    Proposal(Proposal, String),
    FinishedProposal,
    LanguageState(PathBuf, String, ServerState),
    LanguageLog(String),
    ServerInstalled(io::Result<String>),
    WorkspaceEdits(Target, Vec<WorkspaceEdit>),
    Syntax(SyntaxKey, Vec<Span>, Option<Vec<Symbol>>),
    DebugOutput(String),
    Git(PathBuf, String, Vec<xenia_git::Change>),
    Extensions(Vec<(String, String)>),
    Diagnostics(String, Option<u64>, Vec<Value>),
    Reply(Target, Task, Value),
    DebugLocation(PathBuf, Position),
}

#[derive(Clone, PartialEq, Eq)]
struct SyntaxKey {
    tab: u64,
    revision: u64,
    range: Range<usize>,
    language: &'static str,
}

struct WorkspaceEdit {
    path: PathBuf,
    expected: Option<(u64, u64)>,
    disk_doc: Option<xenia_core::Document>,
    edits: Vec<TextEdit>,
}

struct SyntaxJob {
    key: SyntaxKey,
    rope: Rope,
    change: Option<Change>,
}

#[derive(Clone)]
pub struct Problem {
    pub path: PathBuf,
    pub position: Position,
    pub severity: u64,
    pub message: String,
}

pub struct Services {
    send: SyncSender<Job>,
    report: Sender<Event>,
    receive: Receiver<Event>,
    syntax_tx: SyncSender<SyntaxJob>,
    syntax_requests: HashMap<u64, SyntaxKey>,
    syntax_cache: HashMap<u64, (SyntaxKey, Vec<Span>)>,
    symbols: HashMap<u64, (u64, Vec<Symbol>)>,
    problems: Vec<Problem>,
    git: Vec<xenia_git::Change>,
    branch: String,
    extensions: Vec<(String, String)>,
    last_lsp: HashMap<u64, (u64, PathBuf, PathBuf, String)>,
    lsp_attempt: HashMap<u64, Instant>,
    diagnostics: HashMap<String, (Option<u64>, Vec<Value>)>,
    completion: Vec<(String, Vec<Edit>)>,
    completion_target: Option<Target>,
    locations: Vec<(String, PathBuf, Position)>,
    jump: Option<(PathBuf, Position)>,
    proposal: Option<Proposal>,
    breaks: HashMap<PathBuf, Vec<usize>>,
    terminal: Option<Terminal>,
    task_terminal: Option<(String, Terminal)>,
    task_selected: bool,
    task_starting: bool,
    pub terminal_focused: bool,
    background: bool,
}

impl Services {
    pub fn new(background: bool) -> Self {
        let (send, input) = mpsc::sync_channel(64);
        let (report, receive) = mpsc::channel();
        let reply = report.clone();
        std::thread::spawn(move || transport(input, reply));
        let (syntax_tx, syntax_rx) = mpsc::sync_channel(2);
        let reply = report.clone();
        std::thread::spawn(move || syntax(syntax_rx, reply));
        Self {
            send,
            report,
            receive,
            syntax_tx,
            syntax_requests: HashMap::new(),
            syntax_cache: HashMap::new(),
            symbols: HashMap::new(),
            problems: vec![],
            git: vec![],
            branch: String::new(),
            extensions: vec![],
            last_lsp: HashMap::new(),
            lsp_attempt: HashMap::new(),
            diagnostics: HashMap::new(),
            completion: vec![],
            completion_target: None,
            locations: vec![],
            jump: None,
            proposal: None,
            breaks: HashMap::new(),
            terminal: None,
            task_terminal: None,
            task_selected: false,
            task_starting: false,
            terminal_focused: false,
            background,
        }
    }

    fn send(&self, job: Job) -> io::Result<()> {
        self.send.try_send(job).map_err(|error| {
            io::Error::other(match error {
                TrySendError::Full(_) => "language worker busy",
                TrySendError::Disconnected(_) => "language worker unavailable",
            })
        })
    }

    pub fn closed(&mut self, tab: u64) {
        let _ = self.send(Job::Close(tab));
        self.last_lsp.remove(&tab);
        self.lsp_attempt.remove(&tab);
        self.syntax_cache.remove(&tab);
        self.symbols.remove(&tab);
        self.syntax_requests.remove(&tab);
    }

    pub fn highlights(&self, tab: u64, revision: u64) -> &[Span] {
        self.syntax_cache
            .get(&tab)
            .filter(|(key, _)| key.revision == revision)
            .map_or(&[], |(_, spans)| spans.as_slice())
    }

    pub fn diagnostic_lines(&self, doc: &xenia_core::Document) -> HashSet<usize> {
        let Some((_, items)) = doc
            .path()
            .and_then(|path| xenia_lsp::uri(path).ok())
            .and_then(|uri| self.diagnostics.get(&uri))
            .filter(|(rev, _)| rev.is_none_or(|rev| rev == doc.revision()))
        else {
            return HashSet::new();
        };
        items
            .iter()
            .filter_map(|item| {
                item["range"]["start"]["line"]
                    .as_u64()
                    .map(|line| line as usize)
            })
            .collect()
    }
}

impl Editor {
    pub fn terminal(&self) -> Option<&Terminal> {
        if self.services.task_selected {
            self.services
                .task_terminal
                .as_ref()
                .map(|(_, terminal)| terminal)
        } else {
            self.services.terminal.as_ref()
        }
    }

    fn terminal_mut(&mut self) -> Option<&mut Terminal> {
        if self.services.task_selected {
            self.services
                .task_terminal
                .as_mut()
                .map(|(_, terminal)| terminal)
        } else {
            self.services.terminal.as_mut()
        }
    }

    pub fn terminal_task_available(&self) -> bool {
        self.services.task_terminal.is_some() || self.services.task_starting
    }

    pub fn terminal_task_selected(&self) -> bool {
        self.services.task_selected
    }

    pub fn terminal_status(&self) -> String {
        if !self.services.task_selected {
            return if self.terminal().and_then(Terminal::exit_status).is_some() {
                "Shell exited · use Shell to reopen".into()
            } else {
                String::new()
            };
        }
        if self.services.task_starting {
            return "Starting project command…".into();
        }
        self.services
            .task_terminal
            .as_ref()
            .map_or_else(String::new, |(label, terminal)| {
                let state = match terminal.exit_status() {
                    Some(status) if status.success() => "exit 0".into(),
                    Some(status) => status
                        .signal()
                        .map_or_else(|| format!("exit {}", status.exit_code()), str::to_owned),
                    None => "running · Ctrl+C to interrupt".into(),
                };
                format!("{label} · {state}")
            })
    }

    pub fn terminal_focused(&self) -> bool {
        self.services.terminal_focused
    }

    pub fn terminal_focus(&mut self, focused: bool) {
        self.services.terminal_focused = focused
            && self
                .terminal()
                .is_some_and(|terminal| terminal.exit_status().is_none());
    }

    pub fn terminal_scrollback(&mut self, rows: isize) {
        if let Some(terminal) = self.terminal_mut() {
            terminal.scrollback(rows);
        }
    }

    pub fn terminal_size(&mut self, rows: u16, cols: u16) {
        if let Some(terminal) = self.terminal_mut() {
            terminal.resize(rows.clamp(2, 200), cols.clamp(16, 500));
        }
    }
    pub fn spans(&self, pane: usize) -> &[Span] {
        let tab = &self.tabs[self.views[pane].tab];
        self.services.highlights(tab.id, tab.document.revision())
    }

    pub fn symbols(&self, pane: usize) -> &[Symbol] {
        let tab = &self.tabs[self.views[pane].tab];
        self.services
            .symbols
            .get(&tab.id)
            .filter(|(revision, _)| *revision == tab.document.revision())
            .map_or(&[], |(_, items)| items)
    }

    pub(super) fn symbol_results(
        &self,
        matching: impl Fn(&str) -> bool,
        limit: usize,
    ) -> Vec<(String, String)> {
        self.symbols(self.active)
            .iter()
            .filter(|item| matching(&item.name))
            .take(limit)
            .map(|symbol| {
                (
                    format!("{}   {}", symbol.name, symbol.line + 1),
                    symbol.offset.to_string(),
                )
            })
            .collect()
    }

    pub fn problems(&self) -> &[Problem] {
        &self.services.problems
    }
    pub fn jump_to_problem(&mut self, index: usize) {
        if let Some(problem) = self.services.problems.get(index).cloned() {
            self.open_at(problem.path, problem.position);
        }
    }

    pub fn branch(&self) -> &str {
        &self.services.branch
    }
    pub fn git_changes(&self) -> &[xenia_git::Change] {
        &self.services.git
    }
    pub fn extension_items(&self) -> &[(String, String)] {
        &self.services.extensions
    }

    pub fn open_terminal(&mut self) {
        self.services.task_selected = false;
        if self
            .services
            .terminal
            .as_ref()
            .is_none_or(|terminal| terminal.exit_status().is_some())
        {
            let result = self
                .workspace_root()
                .and_then(|root| Terminal::open(&root, self.config.terminal_rows, 100));
            match result {
                Ok(terminal) => self.services.terminal = Some(terminal),
                Err(error) => {
                    self.status = error.to_string();
                    return;
                }
            }
        }
        self.reveal_terminal();
    }

    fn reveal_terminal(&mut self) {
        self.focus = false;
        self.show_dock(DockPanel::Terminal);
        self.panel_focus = PanelFocus::Dock;
        self.terminal_focus(true);
    }

    pub fn show_terminal(&mut self) {
        if self.services.task_selected && self.terminal_task_available() {
            self.reveal_terminal();
        } else {
            self.open_terminal();
        }
    }

    fn show_task_terminal(&mut self) {
        if self.terminal_task_available() {
            self.services.task_selected = true;
            self.reveal_terminal();
        } else {
            self.status = "Run a project command first".into();
        }
    }

    pub(super) fn run_in_terminal(&mut self, root: &Path, args: &[String], label: String) {
        if self.services.task_starting
            || self
                .services
                .task_terminal
                .as_ref()
                .is_some_and(|(_, terminal)| terminal.exit_status().is_none())
        {
            self.show_task_terminal();
            self.status = "A project command is running. Press Ctrl+C in Task to interrupt.".into();
            return;
        }
        self.status = format!("Starting {label}…");
        self.services.task_starting = true;
        self.show_task_terminal();
        self.terminal_focus(false);
        let root = root.to_path_buf();
        let args = args.to_vec();
        let rows = self.config.terminal_rows;
        let report = self.services.report.clone();
        std::thread::spawn(move || {
            let result = Terminal::run(&root, rows, 100, &args);
            let _ = report.send(Event::TerminalStarted(label, Box::new(result)));
        });
    }

    pub fn diagnostic_lines(&self, pane: usize) -> HashSet<usize> {
        self.services
            .diagnostic_lines(&self.tabs[self.views[pane].tab].document)
    }

    pub(super) fn service_results(&self, kind: PromptKind, limit: usize) -> Vec<(String, String)> {
        let filter = self
            .prompt
            .as_ref()
            .map_or(String::new(), |p| p.text.to_lowercase());
        match kind {
            PromptKind::Completion => self
                .services
                .completion
                .iter()
                .enumerate()
                .filter(|(_, (label, _))| label.to_lowercase().contains(&filter))
                .take(limit)
                .map(|(i, (label, _))| (label.clone(), i.to_string()))
                .collect(),
            PromptKind::Locations => self
                .services
                .locations
                .iter()
                .enumerate()
                .filter(|(_, (label, _, _))| label.to_lowercase().contains(&filter))
                .take(limit)
                .map(|(i, (label, _, _))| (label.clone(), i.to_string()))
                .collect(),
            _ => vec![],
        }
    }

    pub(super) fn choose_service_result(&mut self, kind: PromptKind, original: &str) {
        let Ok(index) = original.parse::<usize>() else {
            return;
        };
        match kind {
            PromptKind::Completion => {
                let Some(target) = self.services.completion_target.take() else {
                    return;
                };
                if !self.matches_target(&target) {
                    self.status = "Completion is stale".into();
                    return;
                }
                if let Some((_, edits)) = self.services.completion.get(index).cloned() {
                    let result = self.apply_edits(edits);
                    self.service_status(result.map(|_| ()));
                }
            }
            PromptKind::Locations => {
                if let Some((_, path, pos)) = self.services.locations.get(index).cloned() {
                    self.open_at(path, pos);
                }
            }
            _ => {}
        }
    }

    pub(super) fn install_language_server(&mut self, version: &str) {
        if self.config.lsp_offline {
            self.status = "The server manager is offline".into();
            return;
        }
        let registry = self.profile.rust_analyzer_path();
        let version = version.to_owned();
        let report = self.services.report.clone();
        self.status = format!("Downloading rust-analyzer {version}…");
        std::thread::spawn(move || {
            let result = xenia_lsp::install::install(&registry, &version);
            let _ = report.send(Event::ServerInstalled(result));
        });
    }

    pub(super) fn invalidate_language(&mut self, tab: u64) {
        self.services.closed(tab);
    }

    pub(super) fn stop_language_servers(&mut self) {
        self.services.last_lsp.clear();
        self.services.lsp_attempt.clear();
        self.services.problems.clear();
        self.services.diagnostics.clear();
        let _ = self.services.send(Job::StopLanguageServers);
    }

    pub(super) fn notify_saved(&self, tab: u64) {
        let _ = self.services.send(Job::DidSave(tab));
    }

    fn lsp_request(&self, task: Option<Task>) -> io::Result<Request> {
        self.lsp_request_for(self.active_tab(), task)
    }

    pub(super) fn start_format_save(&mut self, index: usize) -> bool {
        let deadline = Instant::now() + Duration::from_secs(2);
        let task = Task::FormatOnSave(self.config.tab_width, deadline);
        if self
            .lsp_request_for(index, Some(task))
            .and_then(|request| self.services.send(Job::Lsp(request)))
            .is_err()
        {
            return false;
        }
        self.format_saves.insert(self.tabs[index].id, deadline);
        self.status = "Formatting before save…".into();
        true
    }

    fn lsp_request_for(&self, index: usize, task: Option<Task>) -> io::Result<Request> {
        let tab = &self.tabs[index];
        let path = tab
            .document
            .path()
            .ok_or_else(|| io::Error::other("save the current document first"))?;
        let root = self
            .root
            .clone()
            .or_else(|| path.parent().map(Path::to_owned))
            .ok_or_else(|| io::Error::other("open a project first"))?;
        let language = self.tab_language(index).id;
        if !path.starts_with(&root) || !self.config.trusted_projects.contains(&root) {
            return Err(io::Error::other(
                "Trust this project before starting language tooling",
            ));
        }
        if let Some(ServerState::Failed(error)) = self
            .languages
            .server
            .get(&(root.clone(), language_group(language).into()))
        {
            return Err(io::Error::other(format!(
                "{error}. Use Restart project language server to retry."
            )));
        }
        let command = self
            .config
            .servers
            .get(language)
            .filter(|c| !c.is_empty())
            .cloned()
            .or_else(|| {
                self.managed_for(language, &root)
                    .map(|path| vec![path.to_string_lossy().into_owned()])
            })
            .or_else(|| {
                self.languages
                    .installations
                    .get(language)
                    .and_then(Clone::clone)
            })
            .ok_or_else(|| {
                let server = xenia_lsp::catalog::server_for(language);
                io::Error::other(server.map_or_else(
                    || format!("No server configured for {language}"),
                    |server| {
                        format!(
                            "{} missing or still being located. See Language server information.",
                            server.name
                        )
                    },
                ))
            })?;
        if tab.document.rope().len() > 8 * 1024 * 1024 {
            return Err(io::Error::other(
                "language services are limited to documents up to 8 MiB",
            ));
        }
        Ok(Request {
            path: path.into(),
            root,
            language: language.into(),
            command,
            tab: tab.id,
            revision: tab.document.revision(),
            rope: tab.document.rope().clone(),
            head: tab.document.selections()[0].head,
            change: tab.document.change().cloned(),
            task,
        })
    }

    fn service_status<T>(&mut self, result: io::Result<T>) {
        if let Err(error) = result {
            self.status = error.to_string();
        }
    }

    pub(super) fn service_command(&mut self, id: &str, argument: &str) -> bool {
        let task = match id {
            "complete" => Some(Task::Complete),
            "definition" => Some(Task::Definition),
            "references" => Some(Task::References),
            "hover" => Some(Task::Hover),
            "format" => Some(Task::Format(self.config.tab_width)),
            "rename" if !argument.is_empty() => Some(Task::Rename(argument.into())),
            _ => None,
        };
        if let Some(task) = task {
            let result = self
                .lsp_request(Some(task))
                .and_then(|request| self.services.send(Job::Lsp(request)));
            self.service_status(result);
            return true;
        }
        let result = match id {
            "terminal" => {
                if self.layout.dock == Some(DockPanel::Terminal) {
                    self.hide_dock();
                } else {
                    self.show_terminal();
                }
                Ok(())
            }
            "terminal-focus" => {
                if self.terminal_focused() {
                    self.panel_focus = crate::PanelFocus::Editor;
                    self.terminal_focus(false);
                } else {
                    self.show_terminal();
                }
                Ok(())
            }
            "terminal-shell" => {
                self.open_terminal();
                Ok(())
            }
            "terminal-task" => {
                self.show_task_terminal();
                Ok(())
            }
            "terminal-switch" => {
                if self.terminal_task_selected() || !self.terminal_task_available() {
                    self.open_terminal();
                } else {
                    self.show_task_terminal();
                }
                Ok(())
            }
            "git-status" | "git-diff" | "git-staged" | "git-stage" | "git-unstage"
            | "git-history" | "git-file-history" | "git-blame" | "git-branches" | "git-stashes" => {
                if id == "git-status" {
                    self.show_side(SidePanel::Git);
                }
                self.run_git(id, argument);
                Ok(())
            }
            "extensions" => {
                self.show_side(SidePanel::Extensions);
                let registry = self.profile.plugins_path();
                let report = self.services.report.clone();
                std::thread::spawn(move || {
                    let event = match xenia_plugin::list(&registry) {
                        Ok(items) => Event::Extensions(
                            items
                                .into_iter()
                                .map(|(item, _)| (item.id, item.version))
                                .collect(),
                        ),
                        Err(error) => Event::Message(error.to_string()),
                    };
                    let _ = report.send(event);
                });
                Ok(())
            }
            "extension" if !argument.is_empty() => self.run_proposal(id, argument),
            "ai-plan" | "ai-build" | "ai-analyze" if !argument.is_empty() => {
                self.run_proposal(id, argument)
            }
            "apply-proposal" => self.apply_proposal(),
            "diagnostics" => {
                let diagnostics = self
                    .document()
                    .path()
                    .and_then(|path| xenia_lsp::uri(path).ok())
                    .and_then(|uri| self.services.diagnostics.get(&uri));
                let text = diagnostics
                    .map(|(_, items)| {
                        items
                            .iter()
                            .map(|item| {
                                let line = item["range"]["start"]["line"].as_u64().unwrap_or(0) + 1;
                                format!("{}  {}", line, item["message"].as_str().unwrap_or(""))
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default();
                if text.is_empty() {
                    self.status = "No diagnostics for this file".into();
                } else {
                    self.show_text("Diagnostics", &text);
                }
                Ok(())
            }
            "debug-start" if !argument.is_empty() => self.workspace_root().and_then(|root| {
                let program = PathBuf::from(argument);
                let program = if program.is_absolute() {
                    program
                } else {
                    root.join(program)
                };
                let command = self
                    .config
                    .adapters
                    .get("default")
                    .filter(|c| !c.is_empty())
                    .cloned()
                    .ok_or_else(|| {
                        io::Error::other("configure [adapters].default for this profile")
                    })?;
                self.services.send(Job::DebugStart {
                    root,
                    command,
                    program,
                    breaks: self.services.breaks.clone(),
                })
            }),
            "debug-break" => self.toggle_breakpoint(),
            "debug-next" => self.services.send(Job::DebugCommand("next", None)),
            "debug-in" => self.services.send(Job::DebugCommand("stepIn", None)),
            "debug-out" => self.services.send(Job::DebugCommand("stepOut", None)),
            "debug-continue" => self.services.send(Job::DebugCommand("continue", None)),
            "debug-stack" => self.services.send(Job::DebugCommand("stackTrace", None)),
            "debug-stop" => self.services.send(Job::DebugCommand("disconnect", None)),
            "debug-scopes" | "debug-variables" if !argument.is_empty() => {
                let command = if id == "debug-scopes" {
                    "scopes"
                } else {
                    "variables"
                };
                argument
                    .parse()
                    .map_err(io::Error::other)
                    .and_then(|arg| self.services.send(Job::DebugCommand(command, Some(arg))))
            }
            _ => return false,
        };
        self.service_status(result);
        true
    }

    fn workspace_root(&self) -> io::Result<PathBuf> {
        self.root
            .clone()
            .map(Ok)
            .unwrap_or_else(std::env::current_dir)
    }

    pub(super) fn clear_project_services(&mut self) {
        self.stop_language_servers();
        self.languages.server.clear();
        self.services.git.clear();
        self.services.branch.clear();
        self.project_tools.info = Default::default();
    }

    pub(super) fn refresh_git(&mut self) {
        if self.root.is_some() {
            self.run_git("git-probe", "");
        }
    }

    pub(super) fn request_git(&mut self, id: &str, argument: &str) {
        self.status = format!("Type confirm to run {id} {argument}");
        let Ok(root) = self.workspace_root() else {
            return;
        };
        self.git_confirmation = Some((root, id.into(), argument.into()));
        self.prompt(PromptKind::ConfirmGit);
    }

    pub(super) fn confirm_git(&mut self, input: &str) {
        if let Some((root, id, arg)) = self.git_confirmation.take().filter(|_| input == "confirm")
            && self.workspace_root().is_ok_and(|active| active == root)
        {
            self.run_git(&id, &arg);
        }
    }

    pub(super) fn resolve_markers(&mut self, incoming: bool) {
        let doc = self.document();
        let rope = doc.rope();
        let cursor = rope.line_of(doc.selections()[0].head);
        let marker = |line: usize| {
            let span = rope.line_range(line);
            let end = rope.boundary_before_or_at(span.end.min(span.start + 14));
            rope.slice(span.start..end)
        };
        let start = (cursor.saturating_sub(1000)..=cursor)
            .rev()
            .find(|&line| marker(line).starts_with("<<<<<<<"));
        let start = start.or_else(|| {
            (cursor..rope.lines().min(cursor + 1000))
                .find(|&line| marker(line).starts_with("<<<<<<<"))
        });
        let Some(start) = start else {
            self.status = "No merge conflict near cursor".into();
            return;
        };
        let mut splitter = None;
        let mut ancestor = None;
        let mut finish = None;
        for line in start + 1..rope.lines().min(start + 3000) {
            let label = marker(line);
            if label.starts_with("<<<<<<<") {
                break;
            }
            if label.starts_with("|||||||") {
                ancestor = Some(line);
            }
            if label.starts_with("=======") {
                splitter = Some(line);
            }
            if label.starts_with(">>>>>>>") {
                finish = Some(line);
                break;
            }
        }
        let (Some(middle), Some(end)) = (splitter, finish) else {
            self.status = "Incomplete merge conflict markers".into();
            return;
        };
        let (from, to) = if incoming {
            (middle + 1, end)
        } else {
            (start + 1, ancestor.unwrap_or(middle))
        };
        let text = rope.slice(rope.line_start(from)..rope.line_start(to));
        let edit = Edit {
            range: rope.line_start(start)..rope.line_start(end + 1),
            text,
        };
        let result = self.apply_edits(vec![edit]);
        self.service_status(result);
    }

    fn run_git(&mut self, id: &str, argument: &str) {
        let root = self.workspace_root();
        let id = id.to_owned();
        let argument = argument.to_owned();
        let reported_file = self.document().path().map(Path::to_owned);
        let head = self
            .document()
            .rope()
            .line_of(self.document().selections()[0].head)
            + 1;
        let report = self.services.report.clone();
        std::thread::spawn(move || {
            let result = root
                .and_then(|path| xenia_git::root(&path))
                .and_then(|root| {
                    let arg = (!argument.is_empty()).then_some(argument.as_str());
                    match id.as_str() {
                        "git-status" | "git-probe" => xenia_git::status(&root)
                            .map(|(branch, items)| Event::Git(root, branch, items)),
                        "git-stage" | "git-unstage" | "git-commit" | "git-stash" | "git-switch"
                        | "git-apply-stash" => {
                            match id.as_str() {
                                "git-stage" | "git-unstage" => {
                                    xenia_git::stage(&root, &argument, id == "git-stage")?
                                }
                                "git-commit" => {
                                    xenia_git::commit(&root, &argument)?;
                                }
                                "git-stash" => {
                                    xenia_git::stash(&root, &argument)?;
                                }
                                "git-switch" => {
                                    xenia_git::switch(&root, &argument)?;
                                }
                                _ => {
                                    let index =
                                        argument.parse::<usize>().map_err(io::Error::other)?;
                                    xenia_git::apply_stash(&root, index)?;
                                }
                            }
                            let (branch, items) = xenia_git::status(&root)?;
                            Ok(Event::Git(root, branch, items))
                        }
                        "git-history" => xenia_git::history(&root, None)
                            .map(|text| Event::Output("Git history".into(), text)),
                        "git-file-history" | "git-blame" => {
                            let path = reported_file
                                .as_deref()
                                .and_then(|path| path.strip_prefix(&root).ok())
                                .and_then(Path::to_str)
                                .ok_or_else(|| io::Error::other("Open a file in the repository"))?;
                            if id == "git-blame" {
                                xenia_git::blame(&root, path, head, head)
                                    .map(|text| Event::Output("Git blame".into(), text))
                            } else {
                                xenia_git::history(&root, Some(path))
                                    .map(|text| Event::Output("File history".into(), text))
                            }
                        }
                        "git-branches" => xenia_git::branches(&root)
                            .map(|text| Event::Output("Git branches".into(), text)),
                        "git-stashes" => xenia_git::stashes(&root)
                            .map(|text| Event::Output("Git stashes".into(), text)),
                        _ => xenia_git::diff(&root, arg, id == "git-staged")
                            .map(|text| Event::Output("Git diff".into(), text)),
                    }
                });
            match result {
                Ok(event) => {
                    let _ = report.send(event);
                }
                Err(error) if id != "git-probe" => {
                    let _ = report.send(Event::Message(error.to_string()));
                }
                Err(_) => {}
            }
        });
    }

    fn run_proposal(&mut self, id: &str, argument: &str) -> io::Result<()> {
        if self.services.background {
            return Err(io::Error::other(
                "an extension or AI request is already running",
            ));
        }
        let tab = &self.tabs[self.active_tab()];
        let doc = &tab.document;
        let mode = match id {
            "ai-plan" => AiMode::Plan,
            "ai-build" => AiMode::Build,
            _ => AiMode::Analyze,
        };
        let build = mode == AiMode::Build || id == "extension";
        if build && doc.rope().len() > xenia_ai::CONTEXT_LIMIT {
            return Err(io::Error::other(
                "edit proposals are limited to documents up to 96 KiB",
            ));
        }
        let end = doc.rope().boundary_before_or_at(xenia_ai::CONTEXT_LIMIT);
        let before = doc.rope().slice(0..end);
        let filename = doc.title().to_owned();
        let context = Context {
            file: filename.clone(),
            text: before.clone(),
            open_files: self
                .tabs
                .iter()
                .map(|tab| tab.document.title().to_owned())
                .take(128)
                .collect(),
            root: self
                .root
                .as_ref()
                .map_or(String::new(), |path| path.display().to_string()),
        };
        let (tab_id, revision) = (tab.id, doc.revision());
        let registry = self.profile.plugins_path();
        let (endpoint, model) = (
            self.config.ai_endpoint.clone(),
            self.config.ai_model.clone(),
        );
        let is_extension = id == "extension";
        let argument = argument.to_owned();
        let report = self.services.report.clone();
        self.services.background = true;
        self.status = if is_extension {
            "Running extension…".into()
        } else {
            "Waiting for local model…".into()
        };
        std::thread::spawn(move || {
            let response = if is_extension {
                xenia_plugin::run(&registry, &argument, Some(&context.text)).map(|output| {
                    match output.replacement {
                        Some(replacement) => Response::Proposal {
                            summary: output.message,
                            replacement,
                        },
                        None => Response::Text(output.message),
                    }
                })
            } else {
                xenia_ai::query(&endpoint, &model, mode, &argument, &context)
            };
            let event = match response {
                Ok(Response::Text(text)) => Event::Output(
                    if is_extension {
                        "Extension result".into()
                    } else {
                        format!("AI {mode:?}")
                    },
                    text,
                ),
                Ok(Response::Proposal {
                    summary,
                    replacement,
                }) => {
                    let proposal = Proposal {
                        tab: tab_id,
                        revision,
                        before,
                        after: replacement,
                        summary,
                    };
                    let diff = proposal.diff(&filename);
                    Event::Proposal(proposal, diff)
                }
                Err(error) => Event::Message(error.to_string()),
            };
            let _ = report.send(event);
            let _ = report.send(Event::FinishedProposal);
        });
        Ok(())
    }

    fn apply_proposal(&mut self) -> io::Result<()> {
        let proposal = self
            .services
            .proposal
            .as_ref()
            .ok_or_else(|| io::Error::other("no pending proposal"))?;
        let tab = self
            .tabs
            .iter()
            .position(|tab| tab.id == proposal.tab)
            .ok_or_else(|| io::Error::other("the proposed document is closed"))?;
        let edit = proposal.edit(self.tabs[tab].id, &self.tabs[tab].document)?;
        self.select_tab(tab);
        self.apply_edits(vec![edit])?;
        self.services.proposal = None;
        self.status = "Proposal applied. Save to write it to disk.".into();
        Ok(())
    }

    fn toggle_breakpoint(&mut self) -> io::Result<()> {
        let doc = self.document();
        let path = doc
            .path()
            .ok_or_else(|| io::Error::other("save the source file first"))?
            .to_owned();
        let line = doc.rope().line_of(doc.selections()[0].head) + 1;
        let lines = self.services.breaks.entry(path.clone()).or_default();
        if let Some(index) = lines.iter().position(|&n| n == line) {
            lines.remove(index);
            self.status = format!("Removed breakpoint at {line}");
        } else {
            lines.push(line);
            lines.sort_unstable();
            self.status = format!("Breakpoint at {line}");
        }
        let lines = lines.clone();
        self.services.send(Job::DebugBreak(path, lines))
    }

    fn matches_target(&self, target: &Target) -> bool {
        let tab = &self.tabs[self.active_tab()];
        Self::tab_matches_target(tab, target)
    }

    fn tab_matches_target(tab: &crate::Tab, target: &Target) -> bool {
        tab.id == target.tab
            && tab.document.revision() == target.revision
            && tab
                .document
                .path()
                .and_then(|path| xenia_lsp::uri(path).ok())
                .as_ref()
                == Some(&target.uri)
    }

    pub(super) fn open_at(&mut self, path: PathBuf, pos: Position) {
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.document.path() == Some(path.as_path()))
        {
            self.select_tab(index);
            self.complete_jump(path, pos);
        } else {
            self.services.jump = Some((path.clone(), pos));
            self.open(path);
        }
    }

    fn complete_jump(&mut self, _path: PathBuf, pos: Position) {
        let offset = pos
            .offset(self.document().rope())
            .unwrap_or_else(|| self.document().rope().line_start(pos.line));
        self.document_mut()
            .set_selections(vec![Selection::caret(offset)]);
        self.reveal();
    }

    pub(super) fn terminal_key(&mut self, key: &Key) -> Option<(bool, Option<Effect>)> {
        if !self.services.terminal_focused {
            return None;
        }
        if matches!(
            key.chord().as_str(),
            "f5" | "f7"
                | "f10"
                | "f12"
                | "ctrl+`"
                | "ctrl+shift+p"
                | "ctrl+alt+shift+o"
                | "ctrl+alt+o"
                | "ctrl+q"
                | "f1"
        ) {
            return None;
        }
        if key.chord() == "ctrl+shift+v" {
            return Some((true, Some(Effect::Paste)));
        }
        let sequence = match key.name.as_str() {
            "backspace" => "\x7f",
            "delete" => "\x1b[3~",
            "escape" => "\x1b",
            "enter" => "\r",
            "tab" => "\t",
            "left" => "\x1b[D",
            "right" => "\x1b[C",
            "up" => "\x1b[A",
            "down" => "\x1b[B",
            "home" => "\x1b[H",
            "end" => "\x1b[F",
            "page-up" => "\x1b[5~",
            "page-down" => "\x1b[6~",
            _ => "",
        };
        if !sequence.is_empty() {
            self.terminal_bytes(sequence.as_bytes().to_vec());
            return Some((true, None));
        }
        if key.ctrl {
            let name = key.name.as_bytes();
            if name.len() == 1 && name[0].is_ascii_lowercase() {
                self.terminal_bytes(vec![name[0] - b'a' + 1]);
                return Some((true, None));
            }
        }
        Some((false, None))
    }

    pub(super) fn terminal_bytes(&mut self, bytes: Vec<u8>) {
        if let Some(terminal) = self.terminal() {
            self.service_status(terminal.send(bytes));
        }
    }

    pub(super) fn services_update(&mut self) -> bool {
        let mut changed = self.services.terminal.as_mut().is_some_and(Terminal::poll);
        changed |= self
            .services
            .task_terminal
            .as_mut()
            .is_some_and(|(_, terminal)| terminal.poll());
        if self.terminal_focused() && self.terminal().and_then(Terminal::exit_status).is_some() {
            self.terminal_focus(false);
            self.panel_focus = crate::PanelFocus::Editor;
            changed = true;
        }
        if let Some((path, pos)) = self.services.jump.take() {
            if self.document().path() == Some(path.as_path()) {
                self.complete_jump(path, pos);
                changed = true;
            } else if self.pending_open > 0 {
                self.services.jump = Some((path, pos));
            }
        }
        while let Ok(event) = self.services.receive.try_recv() {
            changed = true;
            match event {
                Event::TerminalStarted(label, result) => {
                    self.services.task_starting = false;
                    match *result {
                        Ok(terminal) => {
                            if self.status == format!("Starting {label}…") {
                                self.status.clear();
                            }
                            self.services.task_terminal = Some((label, terminal));
                            if self.services.task_selected
                                && self.panel_focus == crate::PanelFocus::Dock
                                && self.layout.dock == Some(DockPanel::Terminal)
                            {
                                self.terminal_focus(true);
                            }
                        }
                        Err(error) => {
                            self.status = format!("Could not start {label}: {error}");
                            if self.services.task_terminal.is_none() {
                                self.services.task_selected = false;
                            }
                        }
                    }
                }
                Event::FinishedProposal => self.services.background = false,
                Event::LanguageState(root, language, state) => {
                    if self.config.trusted_projects.contains(&root) {
                        self.languages.server.insert((root, language), state);
                    }
                }
                Event::LanguageLog(text) => push_log(&mut self.dock_output, &text),
                Event::ServerInstalled(result) => match result {
                    Ok(version) => {
                        self.restart_language_server();
                        self.status = format!("Installed rust-analyzer {version}");
                    }
                    Err(error) => self.status = error.to_string(),
                },
                Event::Message(text) => {
                    push_log(&mut self.dock_output, &text);
                    self.status = text;
                }
                Event::DebugOutput(text) => push_log(&mut self.debug_output, &text),
                Event::Git(root, branch, changes) => {
                    if self
                        .root
                        .as_ref()
                        .is_some_and(|project| project.starts_with(&root))
                    {
                        self.services.branch = branch;
                        self.services.git = changes;
                    }
                }
                Event::Extensions(items) => self.services.extensions = items,
                Event::Output(title, text) => {
                    self.show_text(&title, &text);
                    self.status.clear();
                }
                Event::Proposal(proposal, diff) => {
                    self.services.proposal = Some(proposal);
                    self.show_text("Proposed diff", &diff);
                    self.status = "Review the diff, then run Apply proposal".into();
                }
                Event::Diagnostics(uri, version, values) => {
                    if let Some(path) = xenia_lsp::path(&uri) {
                        self.services
                            .problems
                            .retain(|problem| problem.path != path);
                        let room = 2000usize.saturating_sub(self.services.problems.len());
                        self.services
                            .problems
                            .extend(values.iter().take(room).filter_map(|value| {
                                Some(Problem {
                                    path: path.clone(),
                                    position: serde_json::from_value(
                                        value["range"]["start"].clone(),
                                    )
                                    .ok()?,
                                    severity: value["severity"].as_u64().unwrap_or(3),
                                    message: value["message"].as_str()?.to_owned(),
                                })
                            }));
                    }
                    self.services.diagnostics.insert(uri, (version, values));
                }
                Event::Syntax(key, spans, symbols) => {
                    if let Some(symbols) = symbols {
                        self.services
                            .symbols
                            .insert(key.tab, (key.revision, symbols));
                    }
                    self.services.syntax_cache.insert(key.tab, (key, spans));
                }
                Event::Reply(target, task, value) => self.lsp_reply(target, task, value),
                Event::WorkspaceEdits(target, edits) => {
                    let result = self.apply_workspace_edits(&target, edits);
                    self.service_status(result);
                }
                Event::DebugLocation(path, position) => self.open_at(path, position),
            }
        }
        self.schedule_syntax();
        if let Ok(request) = self.lsp_request(None) {
            let signature = (
                request.revision,
                request.path.clone(),
                request.root.clone(),
                request.language.clone(),
            );
            let tab = request.tab;
            if self.services.last_lsp.get(&tab) != Some(&signature)
                && self
                    .services
                    .lsp_attempt
                    .get(&tab)
                    .is_none_or(|at| at.elapsed() >= Duration::from_millis(95))
                && self.services.send(Job::Lsp(request)).is_ok()
            {
                self.services.last_lsp.insert(tab, signature);
                self.services.lsp_attempt.insert(tab, Instant::now());
            }
        }
        changed
    }

    fn schedule_syntax(&mut self) {
        let mut seen = HashSet::new();
        for index in
            std::iter::once(self.active).chain((0..self.views.len()).filter(|&i| i != self.active))
        {
            let view = &self.views[index];
            let tab = &self.tabs[view.tab];
            if !seen.insert(tab.id) {
                continue;
            }
            let doc = &tab.document;
            let language = self.language_info(index).id;
            if language == "plaintext" {
                continue;
            }
            if doc.rope().len() > 4 * 1024 * 1024 {
                continue;
            }
            let start_line = view.top / 64 * 64;
            let start = doc.rope().line_start(start_line);
            let end = doc
                .rope()
                .line_start(start_line + self.height.max(64) + 96)
                .min(start + 256 * 1024);
            let key = SyntaxKey {
                tab: tab.id,
                revision: doc.revision(),
                range: start..end,
                language,
            };
            if self.services.syntax_requests.get(&tab.id) == Some(&key) {
                continue;
            }
            let job = SyntaxJob {
                key: key.clone(),
                rope: doc.rope().clone(),
                change: doc.change().cloned(),
            };
            if self.services.syntax_tx.try_send(job).is_ok() {
                self.services.syntax_requests.insert(tab.id, key);
            }
        }
    }

    fn lsp_reply(&mut self, target: Target, task: Task, value: Value) {
        if let Task::FormatOnSave(_, deadline) = task {
            if self.format_saves.get(&target.tab) != Some(&deadline) {
                return;
            }
            self.format_saves.remove(&target.tab);
            if let Some(index) = self.tabs.iter().position(|tab| tab.id == target.tab) {
                let tab = &mut self.tabs[index];
                let edits = &value["result"];
                if Self::tab_matches_target(tab, &target)
                    && !edits.is_null()
                    && parse_edits(edits, tab.document.rope())
                        .and_then(|edits| tab.document.apply(edits))
                        .unwrap_or(false)
                {
                    self.recovery_needed = true;
                    if index == self.active_tab() {
                        self.reveal();
                    }
                }
                self.save_tab_now(index, None);
            }
            return;
        }
        if !self.matches_target(&target) {
            self.status = "Ignored a response for an earlier revision".into();
            return;
        }
        if let Some(error) = value.get("error") {
            self.status = error["message"]
                .as_str()
                .unwrap_or("Language server request failed")
                .into();
            return;
        }
        let value = &value["result"];
        match task {
            Task::Definition | Task::References => {
                let locations = if let Some(list) = value.as_array() {
                    list.clone()
                } else if value.is_null() {
                    vec![]
                } else {
                    vec![value.clone()]
                };
                self.services.locations = locations.iter().filter_map(location).collect();
                match self.services.locations.as_slice() {
                    [] => self.status = "No locations found".into(),
                    [(_, path, pos)] if matches!(task, Task::Definition) => {
                        self.open_at(path.clone(), *pos)
                    }
                    _ => self.prompt(PromptKind::Locations),
                }
            }
            Task::Hover => {
                let content = &value["contents"];
                let text = hover_text(content);
                if text.is_empty() {
                    self.status = "No hover information".into();
                } else {
                    self.show_text("Symbol information", &text);
                }
            }
            Task::Format(_) => {
                if value.is_null() {
                    return;
                }
                let result = parse_edits(value, self.document().rope())
                    .and_then(|edits| self.apply_edits(edits));
                self.service_status(result);
            }
            Task::FormatOnSave(..) => unreachable!(),
            Task::Rename(_) => {
                let result = self.prepare_workspace_edits(target, value);
                self.service_status(result);
            }
            Task::Complete => {
                let list = value.as_array().or_else(|| value["items"].as_array());
                let doc = self.document();
                let head = doc.selections()[0].head;
                let prefix = word_prefix(doc.rope(), head);
                let items = list
                    .into_iter()
                    .flatten()
                    .take(4000)
                    .filter_map(|item| {
                        if item["insertTextFormat"].as_u64() == Some(2) {
                            return None;
                        }
                        let label = item["label"].as_str()?.to_owned();
                        let mut edits = Vec::new();
                        if let Some(value) = item.get("textEdit") {
                            let value = if value.get("range").is_none() {
                                json!({"range":value["replace"],"newText":value["newText"]})
                            } else {
                                value.clone()
                            };
                            let edit: TextEdit = serde_json::from_value(value).ok()?;
                            edits.push(edit.into_edit(doc.rope())?);
                        } else {
                            edits.push(Edit {
                                range: prefix..head,
                                text: item["insertText"].as_str().unwrap_or(&label).into(),
                            });
                        }
                        if let Some(additional) = item.get("additionalTextEdits") {
                            edits.extend(parse_edits(additional, doc.rope()).ok()?);
                        }
                        Some((label, edits))
                    })
                    .collect::<Vec<_>>();
                self.services.completion = items;
                if self.services.completion.is_empty() {
                    self.status = "No completions available".into();
                } else {
                    self.services.completion_target = Some(target);
                    self.prompt(PromptKind::Completion);
                }
            }
        }
    }

    fn prepare_workspace_edits(&mut self, target: Target, value: &Value) -> io::Result<()> {
        let root = self.workspace_root()?;
        let mut by_path: HashMap<PathBuf, (Option<u64>, Vec<TextEdit>)> = HashMap::new();
        let mut push = |uri: &str, version: Option<u64>, edit: &Value| -> io::Result<()> {
            let path = xenia_lsp::path(uri)
                .ok_or_else(|| io::Error::other("workspace edit has a non-file URI"))?;
            if !path.starts_with(&root) {
                return Err(io::Error::other(
                    "workspace edit targets a file outside the project",
                ));
            }
            let mut edits =
                serde_json::from_value::<Vec<TextEdit>>(edit.clone()).map_err(io::Error::other)?;
            let entry = by_path.entry(path).or_default();
            if entry.0.is_some() && version.is_some() && entry.0 != version {
                return Err(io::Error::other("workspace edit mixes document revisions"));
            }
            entry.0 = version.or(entry.0);
            entry.1.append(&mut edits);
            Ok(())
        };
        if let Some(changes) = value["changes"].as_object() {
            for (uri, change) in changes {
                push(uri, None, change)?;
            }
        }
        if let Some(changes) = value["documentChanges"].as_array() {
            for change in changes {
                let uri = change["textDocument"]["uri"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("workspace edit contains a file operation"))?;
                push(
                    uri,
                    change["textDocument"]["version"].as_u64(),
                    &change["edits"],
                )?;
            }
        }
        if by_path.len() > 128 {
            return Err(io::Error::other("workspace edit exceeds 128 files"));
        }
        let mut workspace = Vec::new();
        for (path, (version, edits)) in by_path {
            let opened = self
                .tabs
                .iter()
                .find(|tab| tab.document.path() == Some(path.as_path()));
            if let Some(version) = version
                && opened.is_none_or(|tab| tab.document.revision() != version)
            {
                return Err(io::Error::other(
                    "workspace edit targets an earlier document revision",
                ));
            }
            workspace.push(WorkspaceEdit {
                path,
                expected: opened.map(|tab| (tab.id, tab.document.revision())),
                disk_doc: None,
                edits,
            });
        }
        let report = self.services.report.clone();
        std::thread::spawn(move || {
            let loaded = workspace.iter_mut().try_for_each(|edit| -> io::Result<()> {
                if edit.expected.is_none() {
                    let path = std::fs::canonicalize(&edit.path)?;
                    if !path.starts_with(&root) {
                        return Err(io::Error::other(
                            "workspace edit resolves outside the project",
                        ));
                    }
                    if std::fs::metadata(&path)?.len() > 8 * 1024 * 1024 {
                        return Err(io::Error::other("workspace edit targets a large file"));
                    }
                    edit.disk_doc = Some(xenia_core::Document::open(&path)?);
                    edit.path = path;
                }
                Ok(())
            });
            let _ = report.send(match loaded {
                Ok(()) => Event::WorkspaceEdits(target, workspace),
                Err(error) => Event::Message(error.to_string()),
            });
        });
        Ok(())
    }

    fn apply_workspace_edits(
        &mut self,
        target: &Target,
        edits: Vec<WorkspaceEdit>,
    ) -> io::Result<()> {
        if !self.matches_target(target) {
            return Err(io::Error::other("workspace edit is stale"));
        }
        let mut staged = Vec::new();
        let mut paths = HashSet::new();
        for edit in edits {
            if !paths.insert(edit.path.clone()) {
                return Err(io::Error::other("workspace edit repeats a file"));
            }
            let existing = self
                .tabs
                .iter()
                .position(|tab| tab.document.path() == Some(edit.path.as_path()));
            let mut doc = match (edit.expected, existing, edit.disk_doc) {
                (Some((id, revision)), Some(index), _)
                    if self.tabs[index].id == id
                        && self.tabs[index].document.revision() == revision =>
                {
                    self.tabs[index].document.clone()
                }
                (None, None, Some(doc)) => doc,
                _ => {
                    return Err(io::Error::other(
                        "a workspace edit target changed; retry rename",
                    ));
                }
            };
            let edits = edit
                .edits
                .into_iter()
                .map(|edit| {
                    edit.into_edit(doc.rope()).ok_or_else(|| {
                        io::Error::other("workspace edit has an invalid UTF-16 range")
                    })
                })
                .collect::<io::Result<Vec<_>>>()?;
            if doc.apply(edits)? {
                staged.push((existing, doc));
            }
        }
        let count = staged.len();
        let active = self.active_tab();
        for (existing, doc) in staged {
            if let Some(index) = existing {
                self.tabs[index].document = doc;
            } else {
                self.insert_tab(doc);
            }
        }
        self.select_tab(active);
        self.status = format!("Rename updated {count} documents. Save to persist them.");
        Ok(())
    }
}

fn parse_edits(value: &Value, rope: &Rope) -> io::Result<Vec<Edit>> {
    let edits: Vec<TextEdit> = serde_json::from_value(value.clone()).map_err(io::Error::other)?;
    edits
        .into_iter()
        .map(|edit| {
            edit.into_edit(rope)
                .ok_or_else(|| io::Error::other("server returned an invalid UTF-16 range"))
        })
        .collect()
}

fn word_prefix(rope: &Rope, mut head: usize) -> usize {
    while head > 0 {
        let previous = rope.prev_grapheme(head);
        let text = rope.slice(previous..head);
        if !text.chars().all(|c| c.is_alphanumeric() || c == '_') {
            break;
        }
        head = previous;
    }
    head
}

fn location(item: &Value) -> Option<(String, PathBuf, Position)> {
    let uri = item["targetUri"]
        .as_str()
        .or_else(|| item["uri"].as_str())?;
    let path = xenia_lsp::path(uri)?;
    let position: Position = serde_json::from_value(
        item["targetSelectionRange"]["start"]
            .as_object()
            .map_or_else(
                || item["range"]["start"].clone(),
                |v| Value::Object(v.clone()),
            ),
    )
    .ok()?;
    Some((
        format!(
            "{}:{}:{}",
            path.display(),
            position.line + 1,
            position.character + 1
        ),
        path,
        position,
    ))
}

fn hover_text(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        text.into()
    } else if let Some(text) = content["value"].as_str() {
        text.into()
    } else if let Some(values) = content.as_array() {
        values
            .iter()
            .map(hover_text)
            .collect::<Vec<_>>()
            .join("\n\n")
    } else {
        String::new()
    }
}

type ParserCache = HashMap<(u64, &'static str), (Option<Parser>, Option<u64>)>;
fn syntax(input: Receiver<SyntaxJob>, report: Sender<Event>) {
    let mut parsers = ParserCache::new();
    while let Ok(job) = input.recv() {
        if parsers.len() > 12 {
            parsers.clear();
        }
        let (parser, revision) = parsers
            .entry((job.key.tab, job.key.language))
            .or_insert_with(|| (Parser::new(job.key.language), None));
        let mut symbols = None;
        let spans = if let Some(parser) = parser {
            if *revision != Some(job.key.revision) {
                let change = job
                    .change
                    .filter(|_| revision.is_some_and(|old| old + 1 == job.key.revision));
                *revision = parser
                    .parse(job.rope, change)
                    .ok()
                    .map(|_| job.key.revision);
                symbols = Some(parser.symbols());
            }
            parser.spans(job.key.range.clone())
        } else {
            vec![]
        };
        if report.send(Event::Syntax(job.key, spans, symbols)).is_err() {
            break;
        }
    }
}

fn transport(input: Receiver<Job>, report: Sender<Event>) {
    let mut clients: HashMap<ClientKey, Client> = HashMap::new();
    let mut pending = HashMap::<(ClientKey, u64), (Target, Task)>::new();
    let mut files = HashMap::<u64, (ClientKey, String)>::new();
    let mut debugger: Option<DebugSession> = None;
    loop {
        let delay = if clients.is_empty() && debugger.is_none() {
            Duration::from_secs(2)
        } else {
            Duration::from_millis(20)
        };
        let result = match input.recv_timeout(delay) {
            Ok(Job::Lsp(request)) => {
                serve(request, &mut clients, &mut pending, &mut files, &report)
            }
            Ok(Job::StopLanguageServers) => {
                clients.clear();
                files.clear();
                pending.clear();
                Ok(())
            }
            Ok(Job::DidSave(tab)) => {
                if let Some((key, uri)) = files.get(&tab)
                    && let Some(client) = clients.get_mut(key)
                {
                    let _ = client.save(uri);
                }
                Ok(())
            }
            Ok(Job::Close(tab)) => {
                if let Some((key, uri)) = files.remove(&tab)
                    && let Some(client) = clients.get_mut(&key)
                {
                    let _ = client.close(&uri);
                }
                Ok(())
            }
            Ok(Job::DebugStart {
                command,
                root,
                program,
                breaks,
            }) => Debugger::start(&command, &root).map(|client| {
                debugger = Some(DebugSession {
                    client,
                    root,
                    program,
                    breaks,
                    stopping: false,
                });
            }),
            Ok(Job::DebugBreak(path, lines)) => {
                if let Some(debug) = &mut debugger {
                    debug.client.breakpoints(&path, &lines).map(|_| ())
                } else {
                    Ok(())
                }
            }
            Ok(Job::DebugCommand(command, argument)) => debugger
                .as_mut()
                .ok_or_else(|| io::Error::other("start a debug session first"))
                .and_then(|session| session.command(command, argument)),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(()),
        };
        if let Err(error) = result {
            let _ = report.send(Event::Message(error.to_string()));
        }
        clients.retain(|key, client| {
            for _ in 0..8 {
                let Some(line) = client.log_line() else {
                    break;
                };
                let _ = report.send(Event::LanguageLog(format!("{}: {line}", key.1)));
            }
            for _ in 0..96 {
                match client.poll() {
                    Ok(Some(message)) => {
                        if message["method"] == "textDocument/publishDiagnostics" {
                            let params = &message["params"];
                            if let Some(uri) = params["uri"].as_str() {
                                let _ = report.send(Event::Diagnostics(
                                    uri.into(),
                                    params["version"].as_u64(),
                                    params["diagnostics"]
                                        .as_array()
                                        .cloned()
                                        .unwrap_or_default(),
                                ));
                            }
                        } else if let Some(id) = message["id"].as_u64()
                            && let Some((target, task)) = pending.remove(&(key.clone(), id))
                        {
                            let _ = report.send(Event::Reply(target, task, message));
                        } else if message["method"] == "xenia/ready" {
                            let version = message["version"].as_str().map(str::to_owned);
                            let _ = report.send(Event::LanguageState(
                                key.0.clone(),
                                key.1.clone(),
                                ServerState::Ready(version),
                            ));
                            let _ = report.send(Event::LanguageLog(format!(
                                "{} language server ready",
                                key.1
                            )));
                        } else if message["method"] == "window/logMessage"
                            && let Some(text) = message["params"]["message"].as_str()
                        {
                            let _ = report.send(Event::LanguageLog(format!("{}: {text}", key.1)));
                        }
                    }
                    Ok(None) => break,
                    Err(error) => {
                        pending.retain(|(client, _), _| client != key);
                        let _ = report.send(Event::LanguageState(
                            key.0.clone(),
                            key.1.clone(),
                            ServerState::Failed(error.to_string()),
                        ));
                        let _ = report.send(Event::LanguageLog(format!("{}: {error}", key.1)));
                        return false;
                    }
                }
            }
            true
        });
        if let Some(session) = &mut debugger {
            match session.poll(&report) {
                Ok(true) => {}
                Ok(false) => debugger = None,
                Err(error) => {
                    debugger = None;
                    let _ = report.send(Event::Message(format!("DAP: {error}")));
                }
            }
        }
    }
}

fn serve(
    request: Request,
    clients: &mut HashMap<ClientKey, Client>,
    pending: &mut HashMap<(ClientKey, u64), (Target, Task)>,
    files: &mut HashMap<u64, (ClientKey, String)>,
    report: &Sender<Event>,
) -> io::Result<()> {
    let language = &request.language;
    let key = (
        request.root,
        language_group(language).into(),
        request.command,
    );
    let uri = xenia_lsp::uri(&request.path)?;
    if let Some((old_key, old_uri)) = files.get(&request.tab)
        && (old_key != &key || old_uri != &uri)
        && let Some(client) = clients.get_mut(old_key)
    {
        let _ = client.close(old_uri);
    }
    if !clients.contains_key(&key) {
        match Client::launch(&key.2, &key.0) {
            Ok(client) => {
                clients.insert(key.clone(), client);
                let _ = report.send(Event::LanguageState(
                    key.0.clone(),
                    key.1.clone(),
                    ServerState::Starting,
                ));
            }
            Err(error) => {
                let _ = report.send(Event::LanguageState(
                    key.0.clone(),
                    key.1.clone(),
                    ServerState::Failed(error.to_string()),
                ));
                return Err(error);
            }
        }
    }
    let client = clients.get_mut(&key).unwrap();
    client.sync(
        &uri,
        language,
        request.revision,
        &request.rope,
        request.change,
    )?;
    files.insert(request.tab, (key.clone(), uri.clone()));
    let Some(task) = request.task else {
        return Ok(());
    };
    let position = Position::from_offset(&request.rope, request.head);
    let mut params = json!({"textDocument":{"uri":uri},"position":position});
    let method = match &task {
        Task::Complete => "textDocument/completion",
        Task::Definition => "textDocument/definition",
        Task::References => {
            params["context"] = json!({"includeDeclaration":true});
            "textDocument/references"
        }
        Task::Hover => "textDocument/hover",
        Task::Rename(name) => {
            params["newName"] = name.as_str().into();
            "textDocument/rename"
        }
        Task::Format(width) | Task::FormatOnSave(width, _) => {
            params =
                json!({"textDocument":{"uri":uri},"options":{"tabSize":width,"insertSpaces":true}});
            "textDocument/formatting"
        }
    };
    let id = client.request(method, params)?;
    pending.insert(
        (key, id),
        (
            Target {
                tab: request.tab,
                revision: request.revision,
                uri,
            },
            task,
        ),
    );
    Ok(())
}

struct DebugSession {
    client: Debugger,
    root: PathBuf,
    program: PathBuf,
    breaks: HashMap<PathBuf, Vec<usize>>,
    stopping: bool,
}

impl DebugSession {
    fn command(&mut self, command: &str, argument: Option<u64>) -> io::Result<()> {
        match command {
            "disconnect" => {
                self.client
                    .request(command, json!({"terminateDebuggee":true}))?;
                self.stopping = true;
            }
            "scopes" => {
                self.client.request(command, json!({"frameId":argument}))?;
            }
            "variables" => {
                self.client
                    .request(command, json!({"variablesReference":argument}))?;
            }
            _ => {
                self.client.step(command)?;
            }
        }
        Ok(())
    }

    fn poll(&mut self, report: &Sender<Event>) -> io::Result<bool> {
        for _ in 0..96 {
            let Some(message) = self.client.poll()? else {
                break;
            };
            if message["type"] == "response" && message["success"] == false {
                let _ = report.send(Event::Message(format!(
                    "DAP {}: {}",
                    message["command"], message["message"]
                )));
                continue;
            }
            let body = &message["body"];
            match (
                message["type"].as_str(),
                message["event"].as_str(),
                message["command"].as_str(),
            ) {
                (Some("response"), _, Some("initialize")) => {
                    self.client.launch(&self.program, &self.root, &[])?;
                }
                (Some("event"), Some("initialized"), _) => {
                    for (path, lines) in &self.breaks {
                        self.client.breakpoints(path, lines)?;
                    }
                    self.client.request("configurationDone", json!({}))?;
                    let _ = report.send(Event::Message("Debugger initialized".into()));
                }
                (Some("event"), Some("stopped"), _) => {
                    self.client.step("stackTrace")?;
                    let _ = report.send(Event::Message(format!(
                        "Debugger stopped: {}",
                        body["reason"].as_str().unwrap_or("")
                    )));
                }
                (Some("response"), _, Some("stackTrace")) => {
                    if let Some(frames) = body["stackFrames"].as_array() {
                        let text = frames
                            .iter()
                            .map(|frame| {
                                format!(
                                    "{}  {}  {}:{}",
                                    frame["id"],
                                    frame["name"],
                                    frame["source"]["path"].as_str().unwrap_or(""),
                                    frame["line"]
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        if let Some(frame) = frames.first()
                            && let Some(path) = frame["source"]["path"].as_str()
                        {
                            let line =
                                frame["line"].as_u64().unwrap_or(1).saturating_sub(1) as usize;
                            let _ = report.send(Event::DebugLocation(
                                PathBuf::from(path),
                                Position { line, character: 0 },
                            ));
                        }
                        let _ = report.send(Event::Output("Debug stack".into(), text));
                    }
                }
                (Some("response"), _, Some("scopes" | "variables")) => {
                    let _ = report.send(Event::Output(
                        "Debug variables".into(),
                        serde_json::to_string_pretty(body)?,
                    ));
                }
                (Some("response"), _, Some("disconnect")) => return Ok(false),
                (Some("event"), Some("terminated" | "exited"), _) => {
                    let _ = report.send(Event::Message("Debug session finished".into()));
                    return Ok(false);
                }
                (Some("event"), Some("output"), _) => {
                    if let Some(text) = body["output"].as_str() {
                        let _ = report.send(Event::DebugOutput(text.into()));
                    }
                }
                _ => {}
            }
        }
        Ok(true)
    }
}

fn push_log(log: &mut Vec<String>, text: &str) {
    log.extend(text.lines().take(350).map(str::to_owned));
    let extra = log.len().saturating_sub(350);
    if extra > 0 {
        log.drain(..extra);
    }
}
