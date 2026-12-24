use crate::{Config, Profile};
use std::{fs, io, io::Write as _, path::Path};
use toml_edit::{DocumentMut, Item, Table, Value};

#[derive(Clone, Copy)]
pub enum Kind {
    Toggle,
    Number(i64, i64),
    Text,
    Choice(&'static [&'static str]),
}

pub struct Setting {
    pub key: &'static str,
    pub category: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub kind: Kind,
}

macro_rules! setting {
    ($key:literal, $category:literal, $name:literal, $description:literal, $kind:expr) => {
        Setting {
            key: $key,
            category: $category,
            name: $name,
            description: $description,
            kind: $kind,
        }
    };
}

pub const SETTINGS: &[Setting] = &[
    setting!(
        "local_history",
        "Privacy",
        "Local file history",
        "Keep recent saved versions of small files in this profile.",
        Kind::Toggle
    ),
    setting!(
        "lsp_offline",
        "Languages",
        "Offline server manager",
        "Use local servers and disable managed package downloads.",
        Kind::Toggle
    ),
    setting!(
        "mode",
        "General",
        "Editing mode",
        "Select the default keyboard profile.",
        Kind::Choice(&["standard", "vim", "helix", "emacs", "custom"])
    ),
    setting!(
        "auto_save",
        "General",
        "Save changes automatically",
        "Write modified files on the recovery interval.",
        Kind::Toggle
    ),
    setting!(
        "appearance.theme",
        "Appearance",
        "Color theme",
        "Graphite, Slate, or Paper. Previewed as soon as the value changes.",
        Kind::Choice(&["graphite", "slate", "paper"])
    ),
    setting!(
        "appearance.accent",
        "Appearance",
        "Accent color",
        "A six-digit hex color such as #B9CB94. An empty value follows the theme.",
        Kind::Text
    ),
    setting!(
        "appearance.interface_font",
        "Appearance",
        "Interface font",
        "Pango font family used in toolbars, tabs, and project views.",
        Kind::Text
    ),
    setting!(
        "appearance.interface_size",
        "Appearance",
        "Interface size",
        "Text size in logical pixels.",
        Kind::Number(11, 20)
    ),
    setting!(
        "appearance.editor_font",
        "Appearance",
        "Editor font",
        "Monospace family or a comma-separated fallback list.",
        Kind::Text
    ),
    setting!(
        "font_size",
        "Appearance",
        "Editor size",
        "Code and terminal text size in logical pixels.",
        Kind::Number(9, 40)
    ),
    setting!(
        "appearance.ligatures",
        "Appearance",
        "Code ligatures",
        "Use contextual ligatures where the editor font supports them.",
        Kind::Toggle
    ),
    setting!(
        "appearance.reduced_motion",
        "Performance",
        "Reduce motion",
        "Use immediate transitions and a steady cursor.",
        Kind::Toggle
    ),
    setting!(
        "tab_width",
        "Editor",
        "Tab width",
        "Number of display columns per tab stop.",
        Kind::Number(1, 16)
    ),
    setting!(
        "indent_guides",
        "Editor",
        "Indent guides",
        "Show vertical guides at indentation stops.",
        Kind::Toggle
    ),
    setting!(
        "bracket_pairs",
        "Editor",
        "Bracket colors",
        "Distinguish nested bracket pairs by color.",
        Kind::Toggle
    ),
    setting!(
        "auto_pairs",
        "Editor",
        "Close brackets and quotes",
        "Insert the matching character when typing an opener.",
        Kind::Toggle
    ),
    setting!(
        "smart_enter",
        "Editor",
        "Keep indentation with Enter",
        "Carry indentation to the next line, including block indentation.",
        Kind::Toggle
    ),
    setting!(
        "terminal_rows",
        "Terminal",
        "Terminal rows",
        "Default number of rows when opening the terminal.",
        Kind::Number(4, 40)
    ),
    setting!(
        "ai_model",
        "AI",
        "Local model",
        "Model name exposed by your local Ollama-compatible endpoint.",
        Kind::Text
    ),
    setting!(
        "ai_endpoint",
        "AI",
        "Local endpoint",
        "Loopback HTTP address of the model server.",
        Kind::Text
    ),
    setting!(
        "recovery_seconds",
        "Privacy",
        "Recovery interval",
        "Seconds between local session recovery writes.",
        Kind::Number(2, 600)
    ),
    setting!(
        "sidebar_width",
        "Advanced",
        "Default sidebar width",
        "Logical width before resizing in a workspace.",
        Kind::Number(145, 600)
    ),
];

impl Setting {
    pub fn value(&self, config: &toml::Value) -> String {
        self.key
            .split('.')
            .try_fold(config, |table, key| table.get(key))
            .map(|value| {
                value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned)
            })
            .unwrap_or_default()
    }

    fn parse(&self, text: &str) -> io::Result<Value> {
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Invalid value for {}", self.name),
            )
        };
        match self.kind {
            Kind::Toggle => text.parse::<bool>().map(Value::from).map_err(|_| invalid()),
            Kind::Number(min, max) => text
                .parse::<i64>()
                .ok()
                .filter(|v| (min..=max).contains(v))
                .map(Value::from)
                .ok_or_else(invalid),
            Kind::Choice(choices) => choices
                .contains(&text)
                .then(|| Value::from(text))
                .ok_or_else(invalid),
            Kind::Text if self.key == "appearance.accent" && !text.is_empty() => text
                .strip_prefix('#')
                .filter(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit()))
                .map(|_| Value::from(text))
                .ok_or_else(invalid),
            Kind::Text => Ok(Value::from(text)),
        }
    }
}

impl Profile {
    pub fn replace_setting(&self, index: usize, value: Option<&str>) -> io::Result<Config> {
        let spec = SETTINGS
            .get(index)
            .ok_or_else(|| io::Error::other("Unknown setting"))?;
        let source = self.config_text()?;
        let mut document = source.parse::<DocumentMut>().map_err(io::Error::other)?;
        let value = value.map(|text| spec.parse(text)).transpose()?;
        if let Some((parent, key)) = spec.key.split_once('.') {
            if document.get(parent).is_none() {
                document[parent] = Item::Table(Table::new());
            }
            let table = document[parent]
                .as_table_like_mut()
                .ok_or_else(|| io::Error::other("Invalid settings table"))?;
            if let Some(value) = value {
                table.insert(key, Item::Value(value));
            } else {
                table.remove(key);
            }
        } else if let Some(value) = value {
            document[spec.key] = Item::Value(value);
        } else {
            document.remove(spec.key);
        }
        let text = document.to_string();
        let config = Config::parse(&text)?;
        fs::create_dir_all(&self.directory)?;
        write_config(&self.config_path(), &text)?;
        Ok(config)
    }

    pub fn set_trust(&self, root: &Path, trusted: bool) -> io::Result<Config> {
        let root = root.canonicalize()?;
        let source = self.config_text()?;
        let mut document = source.parse::<DocumentMut>().map_err(io::Error::other)?;
        let mut config = Config::parse(&source)?;
        config.trusted_projects.retain(|path| path != &root);
        if trusted {
            config.trusted_projects.push(root);
        }
        let mut array = toml_edit::Array::new();
        for path in &config.trusted_projects {
            array.push(
                path.to_str().ok_or_else(|| {
                    io::Error::other("Workspace path is not representable in TOML")
                })?,
            );
        }
        document["trusted_projects"] = toml_edit::value(array);
        fs::create_dir_all(&self.directory)?;
        write_config(&self.config_path(), &document.to_string())?;
        Ok(config)
    }

    pub fn pin_rust_analyzer(&self, project: &Path, version: Option<&str>) -> io::Result<Config> {
        let root = project.canonicalize()?;
        let key = root
            .to_str()
            .ok_or_else(|| io::Error::other("Workspace path is not representable in TOML"))?;
        let mut document = self
            .config_text()?
            .parse::<DocumentMut>()
            .map_err(io::Error::other)?;
        let name = "rust_analyzer_versions";
        if document.get(name).is_none() {
            document[name] = Item::Table(Table::new());
        }
        let table = document[name]
            .as_table_like_mut()
            .ok_or_else(|| io::Error::other("Invalid rust-analyzer versions table"))?;
        if let Some(version) = version {
            table.insert(key, toml_edit::value(version));
        } else {
            table.remove(key);
        }
        let text = document.to_string();
        let config = Config::parse(&text)?;
        fs::create_dir_all(&self.directory)?;
        write_config(&self.config_path(), &text)?;
        Ok(config)
    }

    pub fn bind(&self, sequence: &str, action: &str) -> io::Result<Config> {
        let mut document = self
            .config_text()?
            .parse::<DocumentMut>()
            .map_err(io::Error::other)?;
        if document.get("keymap").is_none() {
            document["keymap"] = Item::Table(Table::new());
        }
        let table = document["keymap"]
            .as_table_like_mut()
            .ok_or_else(|| io::Error::other("Invalid keymap table"))?;
        let conflicts = table
            .iter()
            .filter(|(key, _)| {
                key.starts_with(&format!("{sequence} ")) || sequence.starts_with(&format!("{key} "))
            })
            .map(|(key, _)| key.to_owned())
            .collect::<Vec<_>>();
        for conflict in conflicts {
            table.remove(&conflict);
        }
        table.insert(sequence, toml_edit::value(action));
        let text = document.to_string();
        let config = Config::parse(&text)?;
        fs::create_dir_all(&self.directory)?;
        write_config(&self.config_path(), &text)?;
        Ok(config)
    }

    pub fn config_text(&self) -> io::Result<String> {
        match fs::read_to_string(self.config_path()) {
            Ok(text) => Ok(text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
            Err(error) => Err(error),
        }
    }

    pub fn export(&self, path: &Path) -> io::Result<()> {
        let text = self.config_text()?;
        let content = if text.is_empty() {
            toml::to_string_pretty(&Config::default()).map_err(io::Error::other)?
        } else {
            text
        };
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)?
            .write_all(content.as_bytes())
    }

    pub fn import(&self, path: &Path) -> io::Result<Config> {
        let new = fs::read_to_string(path)?;
        let config = Config::parse(&new)?;
        let current = self.config_text()?;
        fs::create_dir_all(&self.directory)?;
        if !current.is_empty() {
            let mut backup = tempfile::Builder::new()
                .prefix("settings-backup-")
                .suffix(".toml")
                .tempfile_in(&self.directory)?;
            backup.write_all(current.as_bytes())?;
            backup.keep()?;
        }
        write_config(&self.config_path(), &new)?;
        Ok(config)
    }
}

fn write_config(path: &Path, text: &str) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Expected a settings directory"))?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(text.as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_comments_and_preserves_bindings_while_changing_the_theme() {
        let home = tempfile::tempdir().unwrap();
        let profile = Profile {
            directory: home.path().to_owned(),
        };
        fs::write(
            profile.config_path(),
            "# This belongs to the user\n[keymap]\n\"ctrl+b\" = \"sidebar\"\n",
        )
        .unwrap();
        let theme = SETTINGS
            .iter()
            .position(|item| item.key == "appearance.theme")
            .unwrap();
        profile.replace_setting(theme, Some("paper")).unwrap();
        let actual = profile.config_text().unwrap();
        assert!(actual.contains("# This belongs to the user"));
        assert_eq!(profile.load().unwrap().keymap["ctrl+b"], "sidebar");
        profile.set_trust(home.path(), true).unwrap();
        assert_eq!(
            profile.load().unwrap().trusted_projects,
            vec![home.path().canonicalize().unwrap()]
        );
    }
}
