use crate::{Document, Edit, Editor, PromptKind, Selection};
use regex::RegexBuilder;
use similar::TextDiff;
use std::{
    io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

const MAX_FILE: u64 = 512 * 1024;
const MAX_INPUT: u64 = 96 * 1024 * 1024;

#[derive(Clone, Default)]
pub struct ProjectInfo {
    pub kinds: Vec<&'static str>,
    pub python: Option<PathBuf>,
    pub javascript: Option<&'static str>,
    pub run: Option<Vec<String>>,
    pub test: Option<Vec<String>>,
    pub format: Option<&'static str>,
    pub lint: Option<&'static str>,
    pub debug: Option<&'static str>,
}

impl ProjectInfo {
    pub fn inspect(root: &Path) -> Self {
        let has = |markers: &[&str]| markers.iter().any(|marker| root.join(marker).is_file());
        let mut info = Self::default();
        for (name, markers) in [
            ("Rust", &["Cargo.toml"][..]),
            ("JavaScript", &["package.json"]),
            ("Python", &["pyproject.toml", "requirements.txt"]),
            ("Go", &["go.mod"]),
            ("Maven", &["pom.xml"]),
            ("Gradle", &["build.gradle", "build.gradle.kts"]),
            ("CMake", &["CMakeLists.txt"]),
            ("Make", &["Makefile"]),
            ("Nix", &["flake.nix"]),
            (
                "Docker",
                &[
                    "Dockerfile",
                    "compose.yaml",
                    "compose.yml",
                    "docker-compose.yml",
                ],
            ),
        ] {
            if has(markers) {
                info.kinds.push(name);
            }
        }
        if std::fs::read_dir(root).ok().is_some_and(|entries| {
            entries.take(512).flatten().any(|entry| {
                matches!(
                    entry.path().extension().and_then(|ext| ext.to_str()),
                    Some("sln" | "slnx" | "csproj")
                )
            })
        }) {
            info.kinds.push(".NET");
        }
        if info.kinds.contains(&"Python") {
            info.python = [".venv", "venv", "env"]
                .into_iter()
                .map(|name| {
                    root.join(name).join(if cfg!(windows) {
                        "Scripts/python.exe"
                    } else {
                        "bin/python"
                    })
                })
                .find(|path| path.is_file());
        }
        if info.kinds.contains(&"JavaScript") {
            info.javascript = Some(if has(&["pnpm-lock.yaml"]) {
                "pnpm"
            } else if has(&["yarn.lock"]) {
                "yarn"
            } else if has(&["bun.lock", "bun.lockb"]) {
                "bun"
            } else {
                "npm"
            });
        }
        let args = |items: &[&str]| items.iter().map(|value| (*value).to_owned()).collect();
        if info.kinds.contains(&"Rust") {
            info.run = Some(args(&["cargo", "run"]));
            info.test = Some(args(&["cargo", "test"]));
            info.format = Some("rustfmt");
            info.lint = Some("cargo clippy");
            info.debug = Some("GDB DAP or LLDB DAP");
        } else if let Some(manager) = info.javascript {
            info.run = Some(args(&[manager, "run", "start"]));
            info.test = Some(args(&[manager, "run", "test"]));
            info.format = Some("Prettier");
            info.lint = Some("ESLint");
            info.debug = Some("Node.js debug adapter");
        } else if info.kinds.contains(&"Python") {
            let python = info
                .python
                .as_deref()
                .and_then(Path::to_str)
                .unwrap_or(if cfg!(windows) { "python" } else { "python3" });
            if has(&["main.py"]) {
                info.run = Some(args(&[python, "main.py"]));
            }
            info.test = Some(args(&[python, "-m", "pytest"]));
            info.format = Some("Ruff format");
            info.lint = Some("Ruff");
            info.debug = Some("debugpy");
        } else if info.kinds.contains(&"Go") {
            info.run = Some(args(&["go", "run", "."]));
            info.test = Some(args(&["go", "test", "./..."]));
            info.format = Some("gofmt");
            info.lint = Some("go vet");
            info.debug = Some("Delve DAP");
        } else if info.kinds.contains(&".NET") {
            info.run = Some(args(&["dotnet", "run"]));
            info.test = Some(args(&["dotnet", "test"]));
            info.format = Some("dotnet format");
            info.debug = Some("netcoredbg");
        } else if info.kinds.contains(&"Maven") {
            info.test = Some(args(&["mvn", "test"]));
            info.debug = Some("Java debug adapter");
        } else if info.kinds.contains(&"Gradle") {
            info.test = Some(args(&["gradle", "test"]));
            info.debug = Some("Java debug adapter");
        }
        info
    }
}

enum Output {
    Found(Vec<Match>, bool),
    Replacement(Vec<Replacement>, String, bool),
    Tool(i32, Vec<String>),
}
#[derive(Clone)]
struct Match {
    path: PathBuf,
    line: usize,
    column: usize,
    text: String,
}
struct Replacement {
    path: PathBuf,
    before: String,
    after: String,
    disk_document: Option<Document>,
}

#[derive(Default)]
pub(super) struct ProjectTools {
    receiver: Option<Receiver<io::Result<Output>>>,
    matches: Vec<Match>,
    replacement_find: Option<String>,
    staged: Option<Vec<Replacement>>,
    run: Option<Vec<String>>,
    pub info: ProjectInfo,
    active_root: Option<PathBuf>,
}

impl Editor {
    pub fn project_info(&self) -> &ProjectInfo {
        &self.project_tools.info
    }

    pub(super) fn project_overview(&mut self) {
        let Some(root) = &self.root else {
            self.status = "Open a workspace first".into();
            return;
        };
        let info = &self.project_tools.info;
        let mut text = format!(
            "{}\n{}\n",
            root.display(),
            if info.kinds.is_empty() {
                "Generic workspace".to_owned()
            } else {
                info.kinds.join(", ")
            }
        );
        if let Some(path) = &info.python {
            text.push_str(&format!("Python: {}\n", path.display()));
        }
        if let Some(manager) = info.javascript {
            text.push_str(&format!("Package manager: {manager}\n"));
        }
        if info.kinds.contains(&"Nix") {
            text.push_str(
                "Nix flake detected. Use a user-selected dev shell to resolve its tools.\n",
            );
        }
        for (label, value) in [
            ("Format", info.format),
            ("Lint", info.lint),
            ("Debug", info.debug),
        ] {
            if let Some(value) = value {
                text.push_str(&format!("{label}: {value}\n"));
            }
        }
        for (label, value) in [("Run", &info.run), ("Test", &info.test)] {
            if let Some(value) = value {
                text.push_str(&format!("{label}: {}\n", value.join(" ")));
            }
        }
        self.show_text("Workspace tools", &text);
    }

    pub(super) fn project_tool(&mut self, test: bool) {
        let command = if test {
            &self.project_tools.info.test
        } else {
            &self.project_tools.info.run
        };
        if let Some(command) = command.clone() {
            if !self
                .root
                .as_ref()
                .is_some_and(|root| self.config.trusted_projects.contains(root))
            {
                self.status =
                    "Trust this workspace before running detected project commands".into();
                return;
            }
            self.status = format!("Type run to execute {}", command.join(" "));
            self.project_tools.run = Some(command);
            self.prompt(PromptKind::RunProject);
        } else {
            self.status = "No command detected for this workspace".into();
        }
    }

    pub(super) fn execute_project_tool(&mut self, confirmation: &str) {
        let Some(args) = self
            .project_tools
            .run
            .take()
            .filter(|_| confirmation == "run")
        else {
            return;
        };
        let Some(root) = self.root.clone() else {
            return;
        };
        self.start_project_job(root.clone(), move || run_tool(&root, &args));
        self.show_dock(veyra_core::DockPanel::Output);
    }

    fn start_project_job(
        &mut self,
        root: PathBuf,
        run: impl FnOnce() -> io::Result<Output> + Send + 'static,
    ) {
        if self.project_tools.receiver.is_some() {
            self.status = "A workspace operation is already running".into();
            return;
        }
        let (send, receive) = mpsc::channel();
        self.project_tools.receiver = Some(receive);
        self.project_tools.active_root = Some(root);
        self.status = "Working…".into();
        std::thread::spawn(move || {
            let _ = send.send(run());
        });
    }

    pub(super) fn search_project(&mut self, pattern: String, replace: Option<String>) {
        let Some(root) = self.root.clone() else {
            self.status = "Open a workspace before searching".into();
            return;
        };
        if pattern.is_empty() {
            return;
        }
        let files = self.index.files.clone();
        let open = self
            .tabs
            .iter()
            .filter_map(|tab| {
                let doc = &tab.document;
                let path = doc.path()?;
                (path.starts_with(&root) && doc.rope().len() as u64 <= MAX_FILE)
                    .then(|| (path.to_owned(), doc.rope().clone()))
            })
            .collect::<std::collections::HashMap<_, _>>();
        let displayed_root = root.clone();
        self.start_project_job(root, move || {
            scan(&displayed_root, files, &open, &pattern, replace.as_deref())
        });
    }

    pub(super) fn replacement_prompt(&mut self, text: &str) {
        self.project_tools.replacement_find = Some(text.into());
        self.prompt(PromptKind::ProjectReplacement);
    }

    pub(super) fn replace_project(&mut self, text: &str) {
        if let Some(pattern) = self.project_tools.replacement_find.take() {
            self.search_project(pattern, Some(text.into()));
        }
    }

    pub(super) fn search_results(
        &self,
        matching: impl Fn(&str) -> bool,
        limit: usize,
    ) -> Vec<(String, String)> {
        self.project_tools
            .matches
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                let path = self
                    .root
                    .as_ref()
                    .and_then(|root| item.path.strip_prefix(root).ok())
                    .unwrap_or(&item.path);
                let line = format!("{}:{}  {}", path.display(), item.line + 1, item.text);
                matching(&line).then(|| (line, i.to_string()))
            })
            .take(limit)
            .collect()
    }

    pub(super) fn open_search_result(&mut self, index: usize) {
        if let Some(item) = self.project_tools.matches.get(index).cloned() {
            self.open_at(
                item.path,
                veyra_lsp::Position {
                    line: item.line,
                    character: item.column,
                },
            );
        }
    }

    pub(super) fn project_tools_update(&mut self) -> bool {
        let Some(receive) = &self.project_tools.receiver else {
            return false;
        };
        let event = match receive.try_recv() {
            Ok(event) => event,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(io::Error::other("Workspace operation ended unexpectedly"))
            }
        };
        self.project_tools.receiver = None;
        if self.project_tools.active_root.take() != self.root {
            return true;
        }
        match event {
            Ok(Output::Found(items, truncated)) => {
                self.status = format!(
                    "{} matches{}",
                    items.len(),
                    if truncated {
                        " · result limit reached"
                    } else {
                        ""
                    }
                );
                self.project_tools.matches = items;
                self.prompt(PromptKind::SearchResults);
            }
            Ok(Output::Replacement(edits, diff, truncated)) => {
                self.status = format!(
                    "{} files in preview{}",
                    edits.len(),
                    if truncated {
                        " · scan limit reached"
                    } else {
                        ""
                    }
                );
                self.project_tools.staged = Some(edits);
                self.show_text("Replace in project preview", &diff);
            }
            Ok(Output::Tool(code, lines)) => {
                self.dock_output.extend(lines);
                let extra = self.dock_output.len().saturating_sub(350);
                self.dock_output.drain(..extra);
                self.status = format!("Workspace command exited with {code}");
            }
            Err(error) => self.status = error.to_string(),
        }
        true
    }

    pub(super) fn apply_project_replacement(&mut self) {
        let Some(items) = self.project_tools.staged.take() else {
            self.status = "No replacement preview".into();
            return;
        };
        let count = items.len();
        let mut staged = Vec::new();
        for item in items {
            if !self
                .root
                .as_ref()
                .is_some_and(|root| item.path.starts_with(root))
            {
                self.status = "The replacement belongs to a different workspace".into();
                return;
            }
            let index = self
                .tabs
                .iter()
                .position(|tab| tab.document.path() == Some(item.path.as_path()));
            let Some(mut doc) = index
                .map(|i| self.tabs[i].document.clone())
                .or(item.disk_document)
            else {
                self.status = "A replacement target was closed. Generate a new preview.".into();
                return;
            };
            if item.before != doc.rope().slice(0..doc.rope().len()) {
                self.status = "A replacement target changed. Generate a new preview.".into();
                return;
            }
            if let Err(error) = doc.apply(vec![Edit {
                range: 0..item.before.len(),
                text: item.after,
            }]) {
                self.status = error.to_string();
                return;
            }
            doc.set_selections(vec![Selection::caret(0)]);
            staged.push((index, doc));
        }
        let active = self.active_tab();
        for (index, doc) in staged {
            if let Some(index) = index {
                self.tabs[index].document = doc;
            } else {
                self.insert_tab(doc);
            }
        }
        self.select_tab(active);
        self.workspace_changed();
        self.status = format!(
            "Replaced text in {} buffers. Save to persist changes.",
            count
        );
    }
}

fn scan(
    root: &Path,
    files: Vec<PathBuf>,
    open: &std::collections::HashMap<PathBuf, veyra_core::Rope>,
    pattern: &str,
    replacement: Option<&str>,
) -> io::Result<Output> {
    let regex = RegexBuilder::new(pattern)
        .size_limit(8 * 1024 * 1024)
        .build()
        .map_err(io::Error::other)?;
    let (mut matches, mut patches, mut diff) = (Vec::new(), Vec::new(), String::new());
    let mut total = 0;
    let mut truncated = false;
    for file in files {
        if total > MAX_INPUT
            || matches.len() >= 750
            || patches.len() >= 48
            || diff.len() > 2 * 1024 * 1024
        {
            truncated = true;
            break;
        }
        let text = if let Some(rope) = open.get(&file) {
            rope.slice(0..rope.len())
        } else {
            if !file.metadata().is_ok_and(|meta| meta.len() <= MAX_FILE) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            text
        };
        total += text.len() as u64;
        if text.contains('\0') {
            continue;
        }
        if let Some(replacement) = replacement {
            if !regex.is_match(&text) {
                continue;
            }
            let after = regex.replace_all(&text, replacement);
            if after == text || after.len() > MAX_FILE as usize * 2 {
                continue;
            }
            let name = file.strip_prefix(root).unwrap_or(&file).to_string_lossy();
            let patch = TextDiff::configure()
                .timeout(Duration::from_millis(70))
                .diff_lines(text.as_str(), after.as_ref())
                .unified_diff()
                .header(&name, &name)
                .to_string();
            let disk_document = if open.contains_key(&file) {
                None
            } else {
                let doc = Document::open(&file)?;
                if doc.rope().len() != text.len() || doc.rope().slice(0..text.len()) != text {
                    return Err(io::Error::other("A workspace file changed during preview"));
                }
                Some(doc)
            };
            diff.push_str(&patch);
            patches.push(Replacement {
                path: file,
                after: after.into_owned(),
                before: text,
                disk_document,
            });
        } else {
            for (line, text) in text.lines().enumerate() {
                if let Some(matched) = regex.find(text) {
                    let display = text.trim().chars().take(240).collect();
                    matches.push(Match {
                        path: file.clone(),
                        line,
                        column: text[..matched.start()].encode_utf16().count(),
                        text: display,
                    });
                    if matches.len() >= 750 {
                        break;
                    }
                }
            }
        }
    }
    Ok(if replacement.is_some() {
        Output::Replacement(patches, diff, truncated)
    } else {
        Output::Found(matches, truncated)
    })
}

fn run_tool(root: &Path, args: &[String]) -> io::Result<Output> {
    use std::{
        io::Read,
        process::{Command, Stdio},
    };
    let mut command = Command::new(&args[0]);
    command
        .current_dir(root)
        .args(&args[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn()?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let capture = |mut pipe: Box<dyn Read + Send>| -> Vec<String> {
        let mut bytes = Vec::new();
        let _ = pipe.by_ref().take(256 * 1024).read_to_end(&mut bytes);
        let _ = io::copy(&mut pipe, &mut io::sink());
        String::from_utf8_lossy(&bytes)
            .lines()
            .take(200)
            .map(str::to_owned)
            .collect()
    };
    let stdout = std::thread::spawn(move || capture(Box::new(stdout)));
    let stderr = std::thread::spawn(move || capture(Box::new(stderr)));
    let deadline = Instant::now() + Duration::from_secs(180);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("Workspace command timed out"));
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    let mut output = stdout.join().unwrap_or_default();
    output.extend(stderr.join().unwrap_or_default());
    Ok(Output::Tool(status.code().unwrap_or(-1), output))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previews_project_replacements_without_modifying_files() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("source.txt");
        std::fs::write(&file, "first token_12 and token_34\n").unwrap();
        let result = scan(
            root.path(),
            vec![file.clone()],
            &Default::default(),
            r"token_(\d+)",
            Some("item_$1"),
        )
        .unwrap();
        let Output::Replacement(edits, diff, false) = result else {
            panic!("expected replacement preview")
        };
        assert_eq!(edits[0].after, "first item_12 and item_34\n");
        assert!(edits[0].disk_document.is_some());
        assert!(diff.contains("+first item_12"));
        assert_eq!(
            std::fs::read_to_string(file).unwrap(),
            "first token_12 and token_34\n"
        );
    }
}
