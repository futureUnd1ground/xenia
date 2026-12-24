use super::*;
use xenia_editor::{SETTINGS, SettingKind};

const CATEGORIES: &[&str] = &[
    "General",
    "Appearance",
    "Colors",
    "Editor",
    "Languages",
    "Keybindings",
    "Vim",
    "Terminal",
    "Git",
    "Debugger",
    "Extensions",
    "AI",
    "Performance",
    "Privacy",
    "Advanced",
];

impl App {
    pub(super) fn settings(&mut self, frame: &Frame, width: f32, height: f32) {
        let Some(prompt) = &self.editor.prompt else {
            return;
        };
        let t = frame.theme;
        let w = (width - 30.).min(890.);
        let h = (height - 28.).min(594.);
        let x = ((width - w) * 0.5).floor();
        let y = ((height - h) * 0.5).floor();
        let box_ = area(x, y, w, h);
        let nav_width = if w > 530. { 153. } else { 0. };
        let content = area(x + nav_width, y + 76., w - nav_width, h - 76.);
        self.hits.push(Hit {
            rect: area(0., 0., width, height),
            action: HitAction::Dismiss,
        });
        frame
            .paint
            .alpha_rect(area(0., 0., width, height), t.background, 0.52);
        frame.paint.rect(x - 1., y - 1., w + 2., h + 2., t.border);
        frame.paint.surface(box_, t.panel);
        frame.paint.clip(box_);
        frame.ui(600);
        frame.paint.text(x + 15., y + 10., "Settings", t.text);
        frame.ui(400);
        let search = area(content.x + 14., y + 41., content.w - 28., 27.);
        frame.paint.surface(search, t.background);
        frame
            .paint
            .icon(Icon::Find, search.x + 6., search.y + 5., t.faint);
        let query = if prompt.text.is_empty() {
            "Search settings".to_owned()
        } else {
            format!("{}▏", prompt.text)
        };
        frame.label(
            search.x + 29.,
            search.y + 4.,
            search.w - 39.,
            &query,
            if prompt.text.is_empty() {
                t.faint
            } else {
                t.text
            },
        );
        frame.line(x, content.y - 1., w);
        if nav_width > 0. {
            frame.vertical(content.x, content.y, content.h);
            for (i, category) in std::iter::once(None)
                .chain(CATEGORIES.iter().map(|name| Some(*name)))
                .enumerate()
            {
                let row = area(x + 3., content.y + 4. + i as f32 * 25., nav_width - 7., 24.);
                if row.bottom() > box_.bottom() {
                    break;
                }
                let active = self.editor.preferences.category == category;
                if active || row.contains(self.pointer) {
                    frame
                        .paint
                        .surface(row, if active { t.selection } else { t.hover });
                }
                frame.label(
                    row.x + 9.,
                    row.y + 4.,
                    row.w - 15.,
                    category.unwrap_or("All settings"),
                    if active { t.text } else { t.muted },
                );
                self.hits.push(Hit {
                    rect: row,
                    action: HitAction::SettingsCategory(category),
                });
            }
        }
        let row_height = (frame.metrics.item + 37.).max(54.);
        let visible = ((content.h - 16.) / row_height).max(1.) as usize;
        let start = prompt.selected.saturating_sub(visible.saturating_sub(1));
        let settings = self.editor.settings_indices(start + visible);
        let values = self.editor.config.settings_values();
        for (i, index) in settings.iter().copied().enumerate().skip(start) {
            let item = &SETTINGS[index];
            let row = area(
                content.x + 9.,
                content.y + 6. + (i - start) as f32 * row_height,
                content.w - 18.,
                row_height,
            );
            if i == prompt.selected || row.contains(self.pointer) {
                frame.paint.surface(row, t.hover);
            }
            frame.ui(600);
            frame.label(row.x + 9., row.y + 7., row.w - 175., item.name, t.text);
            frame.ui(400);
            frame.label(
                row.x + 9.,
                row.y + 32.,
                row.w - 18.,
                item.description,
                t.muted,
            );
            frame.line(row.x + 3., row.bottom() - 1., row.w - 6.);
            self.hits.push(Hit {
                rect: row,
                action: HitAction::Prompt(i),
            });
            let value = item.value(&values);
            let pill = area(row.right() - 142., row.y + 5., 104., 23.);
            frame.paint.surface(pill, t.background);
            let display = match item.kind {
                _ if item.key == "appearance.theme" => xenia_editor::ThemeName::from_key(&value)
                    .map_or(value.as_str(), |theme| theme.label()),
                SettingKind::Toggle if value == "true" => "On",
                SettingKind::Toggle => "Off",
                _ if value.is_empty() => "Default",
                _ => &value,
            };
            let swatch = if matches!(item.kind, SettingKind::Color) {
                t.setting_color(item.key)
            } else {
                None
            };
            if let Some(color) = swatch {
                frame
                    .paint
                    .rect(pill.x + 5., pill.y + 5., 13., 13., t.border);
                frame.paint.rect(pill.x + 6., pill.y + 6., 11., 11., color);
            }
            let inset = if swatch.is_some() { 23. } else { 6. };
            frame.label(
                pill.x + inset,
                pill.y + 3.,
                pill.w - inset - 6.,
                display,
                t.accent,
            );
            let button = area(row.right() - 34., row.y + 4., 28., 24.);
            if button.contains(self.pointer) {
                frame.paint.surface(button, t.raised);
            }
            frame.paint.text(button.x + 8., button.y + 2., "↺", t.muted);
            self.hits.push(Hit {
                rect: button,
                action: HitAction::SettingReset(index),
            });
        }
        if settings.is_empty() {
            if prompt.text.is_empty() {
                let (label, action) = match self.editor.preferences.category {
                    Some("Languages") => (
                        "Configure language servers in profile TOML",
                        "settings-toml",
                    ),
                    Some("Keybindings" | "Vim") => {
                        ("Open profile TOML to edit keybindings", "settings-toml")
                    }
                    Some("Git") => ("Open Source Control", "git-status"),
                    Some("Debugger") => ("Open Debug Console", "dock-debug"),
                    Some("Extensions") => ("Browse installed extensions", "extensions"),
                    _ => ("Open profile TOML", "settings-toml"),
                };
                frame.label(
                    content.x + 18.,
                    content.y + 13.,
                    content.w - 34.,
                    label,
                    t.accent,
                );
                self.hits.push(Hit {
                    rect: area(content.x + 12., content.y + 7., content.w - 24., 30.),
                    action: HitAction::Command(action),
                });
            } else {
                frame.label(
                    content.x + 18.,
                    content.y + 13.,
                    content.w - 34.,
                    "No settings match the search",
                    t.faint,
                );
            }
        }
        frame.paint.pop();
        self.button(
            frame,
            area(box_.right() - 34., box_.y + 5., 27., 26.),
            Icon::Close,
            HitAction::Dismiss,
            false,
        );
        unsafe {
            gtk_im_context_set_cursor_location(
                self.im,
                &ImRect {
                    x: (search.x + 29. + frame.paint.measure(&query).0.min(search.w - 40.)) as i32,
                    y: (search.y + 4.) as i32,
                    w: 1,
                    h: 20,
                },
            );
        }
    }
}
