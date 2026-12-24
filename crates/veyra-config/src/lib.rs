mod settings;
use serde::{Deserialize, Serialize};
pub use settings::{Kind as SettingKind, SETTINGS, Setting};
use std::{collections::BTreeMap, io, path::PathBuf};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub mode: Mode,
    pub appearance: Appearance,
    pub indent_guides: bool,
    pub bracket_pairs: bool,
    pub smart_enter: bool,
    pub auto_pairs: bool,
    pub font_size: u16,
    pub tab_width: u8,
    pub recovery_seconds: u64,
    pub auto_save: bool,
    pub local_history: bool,
    pub sidebar: bool,
    pub sidebar_width: u16,
    pub terminal_rows: u16,
    pub keymap: BTreeMap<String, String>,
    pub servers: BTreeMap<String, Vec<String>>,
    pub trusted_projects: Vec<PathBuf>,
    pub lsp_offline: bool,
    pub rust_analyzer_versions: BTreeMap<String, String>,
    pub adapters: BTreeMap<String, Vec<String>>,
    pub ai_model: String,
    pub ai_endpoint: String,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Standard,
    Vim,
    Helix,
    Emacs,
    Custom,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ThemeName {
    #[default]
    Graphite,
    Slate,
    Paper,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    pub theme: ThemeName,
    pub accent: String,
    pub interface_font: String,
    pub editor_font: String,
    pub interface_size: u16,
    pub ligatures: bool,
    pub reduced_motion: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: ThemeName::Graphite,
            accent: String::new(),
            interface_font: "system-ui".into(),
            editor_font: "JetBrains Mono, Fira Code, Monospace".into(),
            interface_size: 13,
            ligatures: true,
            reduced_motion: false,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: Mode::Standard,
            appearance: Appearance::default(),
            indent_guides: true,
            bracket_pairs: true,
            smart_enter: true,
            auto_pairs: true,
            font_size: 15,
            tab_width: 4,
            recovery_seconds: 12,
            auto_save: false,
            local_history: true,
            sidebar: true,
            sidebar_width: 234,
            terminal_rows: 10,
            keymap: BTreeMap::new(),
            servers: BTreeMap::new(),
            trusted_projects: vec![],
            lsp_offline: false,
            rust_analyzer_versions: BTreeMap::new(),
            adapters: BTreeMap::new(),
            ai_model: String::new(),
            ai_endpoint: "http://127.0.0.1:11434".into(),
        }
    }
}

#[derive(Clone)]
pub struct Profile {
    pub directory: PathBuf,
}

impl Profile {
    pub fn named(name: &str) -> io::Result<Self> {
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid profile name",
            ));
        }
        let base = std::env::var_os("VEYRA_HOME")
            .map(PathBuf::from)
            .or_else(config_home)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "set VEYRA_HOME to a profile directory",
                )
            })?;
        Ok(Self {
            directory: base.join("profiles").join(name),
        })
    }

    pub fn config_path(&self) -> PathBuf {
        self.directory.join("config.toml")
    }
    pub fn history_path(&self) -> PathBuf {
        self.directory.join("history")
    }

    pub fn recovery_path(&self) -> PathBuf {
        self.directory.join("recovery")
    }
    pub fn rust_analyzer_path(&self) -> PathBuf {
        self.directory
            .join("language-servers")
            .join("rust-analyzer")
    }

    pub fn plugins_path(&self) -> PathBuf {
        self.directory.join("extensions")
    }

    pub fn load(&self) -> io::Result<Config> {
        Config::parse(&self.config_text()?)
    }
}

impl Config {
    pub fn parse(text: &str) -> io::Result<Self> {
        let mut config: Config = toml::from_str(text).map_err(io::Error::other)?;
        config.font_size = config.font_size.clamp(9, 40);
        config.tab_width = config.tab_width.clamp(1, 16);
        config.recovery_seconds = config.recovery_seconds.clamp(2, 600);
        config.sidebar_width = config.sidebar_width.clamp(145, 600);
        config.terminal_rows = config.terminal_rows.clamp(4, 40);
        config.appearance.interface_size = config.appearance.interface_size.clamp(11, 20);
        Ok(config)
    }

    pub fn settings_values(&self) -> toml::Value {
        toml::Value::try_from(self).unwrap_or_else(|_| toml::Value::Table(Default::default()))
    }
}

fn config_home() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    return std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("Veyra"));
    #[cfg(target_os = "macos")]
    return std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|p| p.join("Library/Application Support/Veyra"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|p| p.join(".config"))
        })
        .map(|p| p.join("veyra"))
}
