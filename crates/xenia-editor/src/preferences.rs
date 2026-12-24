use crate::{Editor, Event, Job, PromptKind};
use std::borrow::Cow;
use xenia_config::{Appearance, ThemeName, hex_color};

pub use xenia_config::{SETTINGS, Setting, SettingKind};

const COLOR_SWATCHES: &[(&str, &str)] = &[
    ("Moss", "#B9CB94"),
    ("Ocean", "#72B7EB"),
    ("Lilac", "#C8ABF5"),
    ("Coral", "#F28F86"),
    ("Gold", "#E6BE75"),
    ("Teal", "#74CBB9"),
    ("Rose", "#DF95B5"),
    ("Tangerine", "#EA9E72"),
    ("Snow", "#F4F4F5"),
    ("Silver", "#A9B0BB"),
    ("Graphite", "#23262B"),
    ("Midnight", "#141922"),
];

#[derive(Default)]
pub struct Preferences {
    pub category: Option<&'static str>,
    pub editing: Option<usize>,
}

impl Editor {
    pub fn settings_indices(&self, limit: usize) -> Vec<usize> {
        let query = self
            .prompt
            .as_ref()
            .map_or(String::new(), |prompt| prompt.text.to_lowercase());
        SETTINGS
            .iter()
            .enumerate()
            .filter(|(_, setting)| {
                self.preferences
                    .category
                    .is_none_or(|category| category == setting.category)
                    && query.split_whitespace().all(|term| {
                        [
                            setting.name,
                            setting.key,
                            setting.category,
                            setting.description,
                        ]
                        .iter()
                        .any(|text| text.to_lowercase().contains(term))
                    })
            })
            .take(limit)
            .map(|(i, _)| i)
            .collect()
    }

    pub fn choose_settings_category(&mut self, category: Option<&'static str>) {
        self.preferences.category = category;
        if let Some(prompt) = &mut self.prompt {
            prompt.selected = 0;
        }
    }

    pub fn reset_setting(&mut self, index: usize) {
        self.job(Job::Setting(self.profile.clone(), index, None));
    }

    pub fn edit_setting(&mut self, index: usize) {
        let Some(setting) = SETTINGS.get(index) else {
            return;
        };
        if setting.key == "appearance.theme" {
            self.open_theme_picker();
            return;
        }
        let current = setting.value(&self.config.settings_values());
        let next = match setting.kind {
            SettingKind::Toggle => Some((current != "true").to_string()),
            SettingKind::Choice(choices) => {
                let position = choices.iter().position(|&item| item == current);
                Some(choices[position.map_or(0, |i| (i + 1) % choices.len())].into())
            }
            SettingKind::Number(..) | SettingKind::Text | SettingKind::Color => None,
        };
        if let Some(value) = next {
            self.job(Job::Setting(self.profile.clone(), index, Some(value)));
            if self.prompt.is_none() {
                self.prompt(PromptKind::Settings);
            }
        } else {
            self.preferences.editing = Some(index);
            self.prompt(PromptKind::SettingValue);
            if let Some(prompt) = &mut self.prompt {
                prompt.text = current;
                prompt.replace_on_input = true;
            }
        }
    }

    pub(super) fn open_theme_picker(&mut self) {
        self.prompt(PromptKind::Themes);
        let selected = ThemeName::ALL
            .iter()
            .position(|theme| *theme == self.config.appearance.theme)
            .unwrap_or_default();
        self.prompt.as_mut().unwrap().selected = selected;
    }

    pub fn preview_theme(&self) -> ThemeName {
        let active = self.config.appearance.theme;
        let Some(prompt) = &self.prompt else {
            return active;
        };
        if prompt.kind != PromptKind::Themes {
            return active;
        }
        self.theme_results(prompt.selected + 1)
            .get(prompt.selected)
            .and_then(|(_, key)| ThemeName::from_key(key))
            .unwrap_or(active)
    }

    pub(super) fn theme_results(&self, limit: usize) -> Vec<(String, String)> {
        let query = self
            .prompt
            .as_ref()
            .map_or("", |prompt| prompt.text.trim())
            .to_lowercase();
        ThemeName::ALL
            .iter()
            .filter(|theme| {
                theme.key().contains(&query) || theme.label().to_lowercase().contains(&query)
            })
            .take(limit)
            .map(|theme| (theme.label().into(), theme.key().into()))
            .collect()
    }

    pub(super) fn set_theme(&mut self, key: &str) {
        if let Some(theme) = ThemeName::from_key(key)
            && let Some(index) = SETTINGS
                .iter()
                .position(|spec| spec.key == "appearance.theme")
        {
            self.job(Job::Setting(
                self.profile.clone(),
                index,
                Some(theme.key().into()),
            ));
        }
    }

    pub fn editing_color(&self) -> Option<&'static Setting> {
        (self.prompt.as_ref()?.kind == PromptKind::SettingValue)
            .then_some(self.preferences.editing)
            .flatten()
            .and_then(|index| SETTINGS.get(index))
            .filter(|item| matches!(item.kind, SettingKind::Color))
    }

    pub(super) fn color_results(&self, limit: usize) -> Vec<(String, String)> {
        if self.editing_color().is_none() {
            return Vec::new();
        }
        let text = self.prompt.as_ref().unwrap().text.trim();
        let typed = (!text.is_empty() && hex_color(text).is_some())
            .then(|| (format!("Use {text}"), text.to_owned()));
        typed
            .into_iter()
            .chain(std::iter::once(("Follow theme".into(), String::new())))
            .chain(
                COLOR_SWATCHES
                    .iter()
                    .map(|(name, hex)| (format!("{name}  {hex}"), (*hex).into())),
            )
            .take(limit)
            .collect()
    }

    pub fn render_appearance(&self) -> Cow<'_, Appearance> {
        let current = &self.config.appearance;
        let Some(setting) = self.editing_color() else {
            return Cow::Borrowed(current);
        };
        let prompt = self.prompt.as_ref().unwrap();
        let value = if prompt.selected == 0 && !prompt.text.trim().is_empty() {
            if hex_color(prompt.text.trim()).is_none() {
                return Cow::Borrowed(current);
            }
            prompt.text.trim().to_owned()
        } else {
            let Some((_, value)) = self.color_results(prompt.selected + 1).pop() else {
                return Cow::Borrowed(current);
            };
            value
        };
        let mut preview = current.clone();
        preview.preview_color(setting.key, &value);
        Cow::Owned(preview)
    }

    pub(super) fn set_preference_value(&mut self, text: &str) {
        if let Some(index) = self.preferences.editing.take() {
            self.job(Job::Setting(self.profile.clone(), index, Some(text.into())));
        }
        self.prompt(PromptKind::Settings);
    }

    pub(super) fn preferences_result(&mut self, event: Event) {
        match event {
            Event::Preferences(Ok(config)) => {
                self.language_config_changed(&config);
                if config.mode != self.config.mode {
                    self.mode = config.mode;
                }
                if config.sidebar != self.config.sidebar {
                    self.sidebar = config.sidebar;
                }
                self.config = config;
                self.status = "Settings saved".into();
            }
            Event::Preferences(Err(error)) => self.status = error.to_string(),
            _ => {}
        }
    }
}
