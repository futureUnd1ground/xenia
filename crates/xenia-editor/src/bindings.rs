use crate::{COMMANDS, Editor, Job, Key, Mode, PromptKind, Vim};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Bindings {
    pending: Vec<String>,
    due: Option<Instant>,
    target: Option<String>,
    recording: Vec<String>,
    warning: bool,
}

impl Editor {
    pub(super) fn key_commands(
        &self,
        matching: impl Fn(&str) -> bool,
        limit: usize,
    ) -> Vec<(String, String)> {
        COMMANDS
            .iter()
            .filter(|(id, name, key)| matching(id) || matching(name) || matching(key))
            .take(limit)
            .map(|(id, name, default)| {
                let key = self
                    .config
                    .keymap
                    .iter()
                    .find(|(_, value)| value == id)
                    .map_or(*default, |(key, _)| key);
                (format!("{name}    {key}"), (*id).into())
            })
            .collect()
    }

    pub(super) fn record_for_command(&mut self, command: &str) {
        self.bindings.target = Some(command.into());
        self.bindings.recording.clear();
        self.bindings.warning = false;
        self.status = format!("Recording shortcut for {command}. Enter saves it.");
        self.prompt(PromptKind::KeyRecord);
    }

    pub(super) fn record_binding(&mut self, key: &Key) {
        let chord = key.chord();
        match chord.as_str() {
            "escape" => {
                self.bindings.target = None;
                self.prompt(PromptKind::KeyCommands);
                return;
            }
            "enter" => {
                let Some(target) = self.bindings.target.clone() else {
                    return;
                };
                let sequence = self.bindings.recording.join(" ");
                if sequence.is_empty() {
                    return;
                }
                let conflicts = self
                    .config
                    .keymap
                    .iter()
                    .find(|(existing, action)| {
                        action.as_str() != target
                            && (existing.as_str() == sequence
                                || existing.starts_with(&format!("{sequence} "))
                                || sequence.starts_with(&format!("{existing} ")))
                    })
                    .map(|(key, action)| format!("{key} → {action}"))
                    .or_else(|| {
                        COMMANDS
                            .iter()
                            .find(|(id, _, default)| {
                                *id != target
                                    && !default.is_empty()
                                    && default
                                        .to_lowercase()
                                        .replace('↑', "up")
                                        .replace('↓', "down")
                                        == sequence
                            })
                            .map(|(id, _, key)| format!("{key} → {id}"))
                    });
                if let Some(conflict) = conflicts
                    && !self.bindings.warning
                {
                    self.status =
                        format!("Conflict with {conflict}. Press Enter again to override.");
                    self.bindings.warning = true;
                    return;
                }
                self.job(Job::Bind(self.profile.clone(), sequence, target));
                self.prompt(PromptKind::KeyCommands);
                return;
            }
            "backspace" => {
                self.bindings.recording.pop();
            }
            _ if matches!(
                key.name.as_str(),
                "shift_l"
                    | "shift_r"
                    | "control_l"
                    | "control_r"
                    | "alt_l"
                    | "alt_r"
                    | "super_l"
                    | "super_r"
            ) =>
            {
                return;
            }
            _ if self.bindings.recording.len() < 4 => self.bindings.recording.push(chord),
            _ => {}
        }
        self.bindings.warning = false;
        if let Some(prompt) = &mut self.prompt {
            prompt.text = self.bindings.recording.join(" ");
        }
    }

    pub(super) fn binding_pending(&self) -> Option<String> {
        (self.bindings.due.is_some_and(|due| Instant::now() < due)
            && !self.bindings.pending.is_empty())
        .then(|| self.bindings.pending.join(" "))
    }

    pub(super) fn binding_hint_ready(&self, now: Instant, delay: Duration) -> bool {
        !self.bindings.pending.is_empty()
            && self.bindings.due.is_some_and(|due| {
                now < due && now.saturating_duration_since(due - Duration::from_secs(2)) >= delay
            })
    }

    pub(super) fn binding_continuations(&self) -> Vec<(String, &'static str)> {
        let Some(sequence) = self.binding_pending() else {
            return Vec::new();
        };
        let prefix = format!("{sequence} ");
        let contextual = format!("{}:{prefix}", self.binding_context());
        self.config
            .keymap
            .iter()
            .filter_map(|(keys, command)| {
                let suffix = keys
                    .strip_prefix(&contextual)
                    .or_else(|| keys.strip_prefix(&prefix))?;
                let label = COMMANDS.iter().find(|row| row.0 == command)?.1;
                Some((suffix.to_owned(), label))
            })
            .take(8)
            .collect()
    }

    fn binding_context(&self) -> &'static str {
        if self.terminal_focused() {
            "terminal"
        } else if matches!(self.mode, Mode::Vim | Mode::Helix) && self.vim == Vim::Normal {
            "normal"
        } else if matches!(self.vim, Vim::Visual | Vim::VisualLine | Vim::VisualBlock) {
            "select"
        } else {
            "editor"
        }
    }

    pub(super) fn bound_command(&mut self, chord: &str) -> Option<Option<String>> {
        if self.config.keymap.is_empty() {
            return None;
        }
        let context = self.binding_context();
        if self.bindings.due.is_some_and(|due| Instant::now() >= due) {
            self.bindings.pending.clear();
        }
        self.bindings.pending.push(chord.to_owned());
        let sequence = self.bindings.pending.join(" ");
        let prefix = format!("{sequence} ");
        let contextual = format!("{context}:{sequence}");
        let contextual_prefix = format!("{contextual} ");
        let command = self
            .config
            .keymap
            .get(&contextual)
            .or_else(|| self.config.keymap.get(&sequence));
        if let Some(command) = command {
            self.bindings.pending.clear();
            return Some(Some(command.clone()));
        }
        if self
            .config
            .keymap
            .keys()
            .any(|key| key.starts_with(&prefix) || key.starts_with(&contextual_prefix))
        {
            self.bindings.due = Some(Instant::now() + Duration::from_secs(2));
            self.status = format!("Waiting for next key: {sequence}");
            return Some(None);
        }
        self.bindings.pending.clear();
        None
    }
}
