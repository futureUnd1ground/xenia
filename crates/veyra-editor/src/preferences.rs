use crate::{Editor, Event, Job, PromptKind};

pub use veyra_config::{SETTINGS, Setting, SettingKind};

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
        let current = setting.value(&self.config.settings_values());
        let next = match setting.kind {
            SettingKind::Toggle => Some((current != "true").to_string()),
            SettingKind::Choice(choices) => {
                let position = choices.iter().position(|&item| item == current);
                Some(choices[position.map_or(0, |i| (i + 1) % choices.len())].into())
            }
            SettingKind::Number(..) | SettingKind::Text => None,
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
