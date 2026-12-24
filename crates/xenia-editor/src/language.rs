use crate::{Config, Editor, Job, PromptKind};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use xenia_lsp::{catalog, languages};

#[derive(Clone, Debug)]
pub enum ServerState {
    None,
    Untrusted,
    Discovering,
    Missing,
    Available,
    Starting,
    Ready(Option<String>),
    Failed(String),
}

impl ServerState {
    pub fn label(&self) -> &'static str {
        match self {
            Self::None => "",
            Self::Untrusted => "LSP: trust required",
            Self::Discovering => "LSP: locating",
            Self::Missing => "LSP: missing",
            Self::Available => "LSP: available",
            Self::Starting => "LSP: connecting",
            Self::Ready(_) => "LSP ready",
            Self::Failed(_) => "LSP: failed",
        }
    }
}

#[derive(Default)]
pub(super) struct Languages {
    pub installations: HashMap<&'static str, Option<Vec<String>>>,
    pub managed: Vec<(String, PathBuf)>,
    pub queued: HashSet<&'static str>,
    pub server: HashMap<(PathBuf, String), ServerState>,
}

impl Editor {
    pub fn language_info(&self, pane: usize) -> &'static languages::Language {
        self.tab_language(self.views[pane].tab)
    }

    pub(super) fn tab_language(&self, tab: usize) -> &'static languages::Language {
        let tab = &self.tabs[tab];
        tab.language
            .as_deref()
            .and_then(languages::by_id)
            .unwrap_or_else(|| languages::detect(tab.document.path(), Some(tab.document.rope())))
    }

    pub fn language_server_state(&self) -> ServerState {
        let language = self.language_info(self.active).id;
        let server = catalog::server_for(language);
        if self.document().path().is_none()
            || (server.is_none() && !self.config.servers.contains_key(language))
        {
            return ServerState::None;
        }
        let Some(root) = &self.root else {
            return ServerState::None;
        };
        if !self.config.trusted_projects.contains(root) {
            return ServerState::Untrusted;
        }
        if let Some(state) = self
            .languages
            .server
            .get(&(root.clone(), language_group(language).into()))
        {
            return state.clone();
        }
        if self.config.servers.contains_key(language) || self.managed_for(language, root).is_some()
        {
            return ServerState::Available;
        }
        match self.languages.installations.get(language) {
            Some(Some(_)) => ServerState::Available,
            Some(None) => ServerState::Missing,
            None => ServerState::Discovering,
        }
    }

    pub(super) fn language_update(&mut self) {
        let language = self.language_info(self.active).id;
        if catalog::server_for(language).is_some()
            && !self.languages.installations.contains_key(language)
            && self.languages.queued.insert(language)
        {
            self.job(Job::DiscoverLanguage(
                language,
                self.profile.rust_analyzer_path(),
            ));
        }
    }

    pub(super) fn language_config_changed(&mut self, config: &Config) {
        if self.config.servers != config.servers
            || self.config.trusted_projects != config.trusted_projects
            || self.config.rust_analyzer_versions != config.rust_analyzer_versions
        {
            self.stop_language_servers();
            self.languages.server.clear();
        }
    }

    pub(super) fn request_project_trust(&mut self) {
        if let Some(root) = self.root.clone() {
            self.trust_target = Some(root);
            self.prompt(PromptKind::Trust);
            self.status =
                "Language servers can run project build tools. Type trust to confirm.".into();
        } else {
            self.status = "Open a workspace before enabling language tooling".into();
        }
    }

    pub(super) fn set_project_trust(&mut self, trusted: bool) {
        let path = if trusted {
            self.trust_target
                .take()
                .filter(|target| self.root.as_ref() == Some(target))
        } else {
            self.root.clone()
        };
        if let Some(path) = path {
            self.job(Job::Trust(self.profile.clone(), path, trusted));
        }
    }

    pub(super) fn language_results(
        &self,
        matching: impl Fn(&str) -> bool,
        limit: usize,
    ) -> Vec<(String, String)> {
        std::iter::once(("auto", "Automatic detection"))
            .chain(std::iter::once((
                languages::PLAIN.id,
                languages::PLAIN.name,
            )))
            .chain(
                languages::LANGUAGES
                    .iter()
                    .map(|language| (language.id, language.name)),
            )
            .filter(|(id, name)| matching(id) || matching(name))
            .take(limit)
            .map(|(id, name)| (name.into(), id.into()))
            .collect()
    }

    pub(super) fn set_language(&mut self, id: &str) {
        let index = self.active_tab();
        let tab = &mut self.tabs[index];
        tab.language = languages::by_id(id).map(|language| language.id.to_owned());
        let id = tab.id;
        self.invalidate_language(id);
        self.workspace_changed();
    }

    pub(super) fn managed_for(
        &self,
        language: &str,
        root: &std::path::Path,
    ) -> Option<&std::path::Path> {
        if language != "rust" {
            return None;
        }
        let pinned = root
            .to_str()
            .and_then(|path| self.config.rust_analyzer_versions.get(path));
        let (_, path) = self
            .languages
            .managed
            .iter()
            .find(|(version, _)| pinned.is_none_or(|value| version == value))?;
        Some(path)
    }

    pub(super) fn pin_language_server(&mut self, value: &str) {
        let Some(root) = self.root.clone() else {
            self.status = "Open a workspace before selecting a server version".into();
            return;
        };
        let version = (value != "system").then(|| value.to_owned());
        if let Some(version) = &version
            && !self.languages.managed.iter().any(|(tag, _)| tag == version)
        {
            self.status = "Install this rust-analyzer release before selecting it".into();
            return;
        }
        // A system selection is stored explicitly so other workspaces can continue to use managed releases.
        self.job(Job::PinServer(
            self.profile.clone(),
            root,
            version.or_else(|| Some("system".into())),
        ));
    }

    pub(super) fn restart_language_server(&mut self) {
        self.languages.installations.clear();
        self.languages.queued.clear();
        self.languages.managed.clear();
        self.languages.server.clear();
        self.stop_language_servers();
        self.status = "Restarting language tooling…".into();
    }

    pub(super) fn language_server_information(&mut self) {
        let language = self.language_info(self.active);
        let state = self.language_server_state();
        let mut text = format!("{}\n{}\n", language.name, state.label());
        if let Some(server) = catalog::server_for(language.id) {
            text.push_str(&format!(
                "\n{}\n{}\n{}\n{}\n",
                server.name, server.prerequisites, server.platforms, server.upstream
            ));
            if let Some(Some(command)) = self.languages.installations.get(language.id) {
                text.push_str(&format!("\nExecutable: {}\n", command[0]));
            }
            text.push_str(
                "\nUse Trust project language tooling to enable a server for this workspace.\n",
            );
        }
        if language.id == "rust" {
            text.push_str(
                "\nInstall managed rust-analyzer: enter latest or a release date YYYY-MM-DD.\n",
            );
            for (version, _) in &self.languages.managed {
                text.push_str(&format!("Managed release: {version}\n"));
            }
        }
        match state {
            ServerState::Ready(Some(version)) => {
                text.push_str(&format!("\nRunning version: {version}\n"))
            }
            ServerState::Failed(error) => text.push_str(&format!("\n{error}\n")),
            _ => {}
        }
        self.show_text("Language server", &text);
    }
}

pub(super) fn language_group(language: &str) -> &str {
    catalog::server_for(language).map_or(language, |server| server.id)
}
