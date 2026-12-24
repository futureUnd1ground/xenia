mod appearance;
pub use appearance::{
    Appearance, ColorOverrides, Density, FileIcons, IconStyle, LineNumbers, ThemeName, hex_color,
};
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
    pub auto_save_delay_ms: Option<u64>,
    pub format_on_save: bool,
    pub local_history: bool,
    pub sidebar: bool,
    pub sidebar_width: u16,
    pub terminal_rows: u16,
    pub vim_hint_delay_ms: u64,
    pub vim_hints: bool,
    pub vim_hints_russian: bool,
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
            auto_save_delay_ms: None,
            format_on_save: false,
            local_history: true,
            sidebar: true,
            sidebar_width: 234,
            terminal_rows: 10,
            vim_hint_delay_ms: 350,
            vim_hints: true,
            vim_hints_russian: false,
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
        let base = match std::env::var_os("XENIA_HOME").or_else(|| std::env::var_os("VEYRA_HOME")) {
            Some(path) => path.into(),
            None => {
                let parent = config_home().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::NotFound, "set XENIA_HOME to a profile root")
                })?;
                let (new, old) = if cfg!(any(target_os = "windows", target_os = "macos")) {
                    ("Xenia", "Veyra")
                } else {
                    ("xenia", "veyra")
                };
                migrate_profile(&parent.join(old), &parent.join(new), name)?;
                parent.join(new)
            }
        };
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
        config.appearance.line_padding = config.appearance.line_padding.min(16);
        Ok(config)
    }

    pub fn settings_values(&self) -> toml::Value {
        toml::Value::try_from(self).unwrap_or_else(|_| toml::Value::Table(Default::default()))
    }
}

fn config_home() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    return std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    return std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|p| p.join("Library/Application Support"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|p| p.join(".config"))
        })
}

/// Reuse the on-disk formats and atomically move a legacy directory on its first use.
fn migrate_profile(old: &std::path::Path, new: &std::path::Path, name: &str) -> io::Result<()> {
    use std::fs;

    if !old.try_exists()? {
        return Ok(());
    }
    let (source, target) = if new.try_exists()? {
        (
            old.join("profiles").join(name),
            new.join("profiles").join(name),
        )
    } else {
        (old.to_owned(), new.to_owned())
    };

    // Treat a dangling symlink as an occupied destination too.
    match target.symlink_metadata() {
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    if !source.try_exists()? {
        return Ok(());
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    match fs::rename(&source, &target) {
        Ok(()) => Ok(()),
        Err(_) if target.try_exists()? => Ok(()), // Another process migrated it.
        Err(error) => Err(io::Error::new(
            error.kind(),
            format!(
                "Cannot migrate {} to {}: {error}",
                source.display(),
                target.display()
            ),
        )),
    }
}

#[cfg(test)]
mod migration_tests {
    use super::*;
    use std::fs;

    #[test]
    fn migrates_profiles_and_preserves_a_conflicting_destination() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let old = temp.path().join("veyra");
        let new = temp.path().join("xenia");
        let legacy = old.join("profiles/default");
        fs::create_dir_all(legacy.join("history"))?;
        fs::write(legacy.join("recovery"), "unsaved")?;
        fs::write(legacy.join("history/version"), "saved")?;
        fs::write(legacy.join("config.toml"), "mode = \"vim\"")?;
        migrate_profile(&old, &new, "default")?;
        let current = new.join("profiles/default");
        migrate_profile(&old, &new, "default")?;
        assert_eq!(
            fs::read_to_string(current.join("history/version"))?,
            "saved"
        );
        assert_eq!(fs::read_to_string(current.join("recovery"))?, "unsaved");
        assert_eq!(
            Config::parse(&fs::read_to_string(current.join("config.toml"))?)?.mode,
            Mode::Vim
        );

        fs::create_dir_all(&legacy)?;
        fs::write(legacy.join("recovery"), "other unsaved")?;
        migrate_profile(&old, &new, "default")?;
        assert_eq!(
            fs::read_to_string(legacy.join("recovery"))?,
            "other unsaved"
        );
        let work = old.join("profiles/work");
        fs::create_dir_all(&work)?;
        fs::write(work.join("config.toml"), "font_size = 21")?;
        migrate_profile(&old, &new, "work")?;
        assert_eq!(
            fs::read_to_string(new.join("profiles/work/config.toml"))?,
            "font_size = 21"
        );
        Ok(())
    }
}
