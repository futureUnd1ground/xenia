mod editors;
mod panels;
mod settings;

use crate::{App, Hit, HitAction, Resize, icons::Icon, native::*, paint::Paint};
use std::ffi::CString;
use xenia_editor::{DockPanel, Editor, PanelFocus, PromptKind, SidePanel, SplitAxis};
use xenia_render::{Color, Theme, clean};

pub(super) const RAIL: f32 = 42.0;
pub(super) const GUTTER: f32 = 55.0;

struct Metrics {
    header: f32,
    tab: f32,
    breadcrumb: f32,
    item: f32,
    status: f32,
}

impl Metrics {
    fn new(appearance: &xenia_editor::Appearance) -> Self {
        use xenia_editor::Density;
        let padding = match appearance.density {
            Density::Compact => -3.,
            Density::Standard => 0.,
            Density::Roomy => 6.,
        };
        let font = f32::from(appearance.interface_size.saturating_sub(13));
        Self {
            header: 39. + padding + font,
            tab: 32. + padding + font,
            breadcrumb: 26. + padding + font,
            item: 24. + padding + font,
            status: 25. + (padding / 2.).floor() + font,
        }
    }
}

pub(super) struct Frame {
    pub paint: Paint,
    pub theme: Theme,
    metrics: Metrics,
    ui: CString,
    mono: CString,
    ui_size: f32,
    code_size: f32,
}

impl Frame {
    fn new(snapshot: Ptr, widget: Ptr, editor: &Editor) -> Self {
        let appearance = editor.render_appearance();
        Self {
            paint: Paint::new(snapshot, widget, appearance.icons),
            theme: Theme::with_preset(&appearance, editor.preview_theme()),
            metrics: Metrics::new(&appearance),
            ui: CString::new(appearance.interface_font.as_str()).unwrap_or_else(|_| c"Sans".into()),
            mono: CString::new(appearance.editor_font.as_str())
                .unwrap_or_else(|_| c"Monospace".into()),
            ui_size: f32::from(appearance.interface_size),
            code_size: f32::from(editor.config.font_size),
        }
    }

    pub fn ui(&self, weight: i32) {
        self.paint.font(&self.ui, self.ui_size, weight);
    }
    pub fn code_font(&self) {
        self.paint.font(&self.mono, self.code_size, 400);
    }
    pub fn small_code(&self) {
        self.paint.font(&self.mono, self.ui_size, 400);
    }
    pub fn line(&self, x: f32, y: f32, w: f32) {
        self.paint.rect(x, y, w, 1.0, self.theme.border);
    }
    pub fn vertical(&self, x: f32, y: f32, h: f32) {
        self.paint.rect(x, y, 1.0, h, self.theme.border);
    }
    pub fn label(&self, x: f32, y: f32, w: f32, text: &str, color: Color) {
        if w > 0.0 {
            self.paint.bounded(x, y, w, &clean(text), color);
        }
    }

    pub fn icon(&self, icon: Icon, rect: Rect, color: Color) {
        self.paint.icon(
            icon,
            rect.x + (rect.w - 16.0) / 2.0,
            rect.y + (rect.h - 16.0) / 2.0,
            color,
        );
    }
}

pub(super) const fn area(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub(super) fn right(self) -> f32 {
        self.x + self.w
    }
    pub(super) fn bottom(self) -> f32 {
        self.y + self.h
    }
    pub(super) fn contains(self, point: (f32, f32)) -> bool {
        self.x <= point.0 && point.0 < self.right() && self.y <= point.1 && point.1 < self.bottom()
    }
}

impl App {
    pub fn draw(&mut self, snapshot: Ptr, width: f32, height: f32) {
        self.hits.clear();
        self.caret_drawn = false;
        let frame = Frame::new(snapshot, self.widget, &self.editor);
        let theme = frame.theme;
        frame.paint.rect(0., 0., width, height, theme.background);
        if width < 140. || height < 80. {
            return;
        }
        let chrome = !self.editor.focus;
        let y = if chrome { frame.metrics.header } else { 0. };
        let rail = if chrome { RAIL } else { 0. };
        let bottom = height - frame.metrics.status;
        let dock = self.editor.layout.dock.filter(|_| chrome);
        let dock_h = if dock.is_some() {
            f32::from(self.editor.layout.dock_height.unwrap_or(202))
                .min((bottom - y - 100.).max(0.))
        } else {
            0.
        };
        let body = area(rail, y, width - rail, bottom - y - dock_h);
        let sidebar = if chrome && width >= 580. && self.editor.sidebar {
            self.sidebar_width.min(body.w * 0.31)
        } else {
            0.
        };
        let outline = if chrome && width >= 1030. && self.editor.layout.outline {
            f32::from(self.editor.layout.outline_width).min(body.w * 0.26)
        } else {
            0.
        };
        let right = self.editor.layout.side_right;
        let mut editor_bounds = body;
        if sidebar >= 1. {
            let x = if right {
                body.right() - sidebar
            } else {
                body.x
            };
            self.sidebar(&frame, area(x, body.y, sidebar, body.h));
            let handle = if right { x } else { x + sidebar };
            self.register(
                area(handle - 3., body.y, 6., body.h),
                HitAction::Resize(Resize::Sidebar),
            );
            if !right {
                editor_bounds.x += sidebar;
            }
            editor_bounds.w -= sidebar;
        }
        if outline > 0. {
            let x = if right {
                editor_bounds.x
            } else {
                editor_bounds.right() - outline
            };
            self.outline(&frame, area(x, body.y, outline, body.h));
            let handle = if right { x + outline } else { x };
            self.register(
                area(handle - 3., body.y, 6., body.h),
                HitAction::Resize(Resize::Outline),
            );
            if right {
                editor_bounds.x += outline;
            }
            editor_bounds.w -= outline;
        }
        self.editor_bounds = editor_bounds;
        frame.code_font();
        let (cell_width, font_height) = frame.paint.measure("M");
        self.cell_width = cell_width.max(1.0);
        self.row_height =
            (font_height + f32::from(self.editor.config.appearance.line_padding)).max(15.);
        let count = self.editor.views.len();
        let axis = self.editor.layout.split;
        let ratio = self.editor.layout.split_ratio;
        let (span, secondary) = match axis {
            SplitAxis::Vertical => (editor_bounds.w, editor_bounds.h),
            SplitAxis::Horizontal => (editor_bounds.h, editor_bounds.w),
        };
        let split = (span * ratio).round();
        for pane in 0..count {
            let (start, length) = if count == 1 {
                (0., span)
            } else if pane == 0 {
                (0., split)
            } else {
                (split, span - split)
            };
            let bounds = match axis {
                SplitAxis::Vertical => {
                    area(editor_bounds.x + start, editor_bounds.y, length, secondary)
                }
                SplitAxis::Horizontal => {
                    area(editor_bounds.x, editor_bounds.y + start, secondary, length)
                }
            };
            self.pane_bounds[pane] = bounds;
            self.editor_pane(&frame, bounds, pane, chrome, font_height);
        }
        if !self.caret_drawn {
            self.caret_motion = None;
        }
        if count == 2 {
            match axis {
                SplitAxis::Vertical => {
                    let x = editor_bounds.x + split;
                    frame.vertical(x, body.y, body.h);
                    self.register(
                        area(x - 3., body.y, 6., body.h),
                        HitAction::Resize(Resize::Split),
                    );
                }
                SplitAxis::Horizontal => {
                    let y = editor_bounds.y + split;
                    frame.line(editor_bounds.x, y, editor_bounds.w);
                    self.register(
                        area(editor_bounds.x, y - 3., editor_bounds.w, 6.),
                        HitAction::Resize(Resize::Split),
                    );
                }
            }
        }
        if let Some(dock) = dock.filter(|_| dock_h >= 35.) {
            self.dock(
                &frame,
                area(rail, bottom - dock_h, width - rail, dock_h),
                dock,
            );
        }
        if chrome {
            self.header(&frame, width);
            self.rail(
                &frame,
                area(
                    0.,
                    frame.metrics.header,
                    rail,
                    bottom - frame.metrics.header,
                ),
            );
        }
        self.status(&frame, area(0., bottom, width, frame.metrics.status));
        self.which_key(&frame, width, bottom);
        if self
            .editor
            .prompt
            .as_ref()
            .is_some_and(|prompt| prompt.kind == PromptKind::Settings)
        {
            self.settings(&frame, width, height);
        } else {
            self.palette(&frame, width, height);
        }
        self.context_menu(&frame, width, height);
    }

    pub(super) fn register(&mut self, rect: Rect, action: HitAction) {
        if rect.w <= 0. || rect.h <= 0. {
            return;
        }
        self.hits.push(Hit { rect, action });
    }

    fn button(&mut self, frame: &Frame, rect: Rect, icon: Icon, action: HitAction, selected: bool) {
        let hovered = rect.contains(self.pointer);
        if selected || hovered {
            frame.paint.surface(
                rect,
                if selected {
                    frame.theme.line
                } else {
                    frame.theme.hover
                },
            );
        }
        frame.icon(
            icon,
            rect,
            if selected {
                frame.theme.accent
            } else if hovered {
                frame.theme.text
            } else {
                frame.theme.muted
            },
        );
        self.register(rect, action);
    }

    fn header(&mut self, frame: &Frame, width: f32) {
        let t = frame.theme;
        frame
            .paint
            .rect(0., 0., width, frame.metrics.header, t.title);
        frame.line(0., frame.metrics.header - 1., width);
        frame.paint.icon(Icon::Mark, 13., 11., t.accent);
        frame.ui(600);
        frame.paint.text(35., 10., "Xenia", t.text);
        frame.vertical(81., 11., 16.);
        frame.ui(400);
        let project = self
            .editor
            .root
            .as_deref()
            .and_then(|path| path.file_name())
            .map_or_else(
                || "Open workspace".into(),
                |name| name.to_string_lossy().into_owned(),
            );
        let search_w = (width * 0.33).clamp(170., 445.);
        let search_x = ((width - search_w) * 0.5).max(240.);
        let label_w = (search_x - 137.).clamp(60., 250.);
        frame.paint.icon(Icon::Folder, 93., 11., t.muted);
        frame.label(114., 10., label_w, &project, t.text);
        let name_w = frame.paint.measure(&project).0.min(label_w);
        let option_x = 119. + name_w;
        frame.paint.icon(Icon::Down, option_x, 11., t.faint);
        self.register(
            area(87., 4., option_x - 62., 30.),
            HitAction::Command("workspaces"),
        );
        if width >= 620. {
            let search = area(search_x, 6., search_w.min(width - search_x - 120.), 27.);
            frame.paint.surface(
                search,
                if search.contains(self.pointer) {
                    t.hover
                } else {
                    t.raised
                },
            );
            frame.line(search.x, search.bottom() - 1., search.w);
            frame.paint.icon(Icon::Find, search.x + 8., 11., t.muted);
            frame.label(
                search.x + 30.,
                10.,
                search.w - 111.,
                "Search commands",
                t.muted,
            );
            frame
                .paint
                .text(search.right() - 84., 10., "Ctrl+Shift+P", t.faint);
            self.register(search, HitAction::Command("palette"));
        }
        for (i, (icon, action, selected)) in [
            (
                Icon::Split,
                HitAction::Command("split"),
                self.editor.views.len() > 1,
            ),
            (
                Icon::Outline,
                HitAction::Command("toggle-outline"),
                self.editor.layout.outline,
            ),
            (
                Icon::Dock,
                HitAction::Command(if self.editor.layout.dock.is_some() {
                    "dock-close"
                } else {
                    "terminal"
                }),
                self.editor.layout.dock.is_some(),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(
                frame,
                area(width - 100. + i as f32 * 31., 5., 29., 29.),
                icon,
                action,
                selected,
            );
        }
    }

    fn rail(&mut self, frame: &Frame, rect: Rect) {
        frame.paint.surface(rect, frame.theme.title);
        frame.vertical(rect.right() - 1., rect.y, rect.h);
        let side = self.editor.layout.side;
        for (i, (icon, panel, cmd)) in [
            (Icon::Project, Some(SidePanel::Project), "project-panel"),
            (Icon::Find, None, "files"),
            (Icon::Branch, Some(SidePanel::Git), "git-status"),
            (Icon::Blocks, Some(SidePanel::Extensions), "extensions"),
            (Icon::Terminal, None, "terminal"),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = area(4., rect.y + 5. + i as f32 * 33., 33., 31.);
            let active = if cmd == "terminal" {
                self.editor.layout.dock == Some(DockPanel::Terminal)
            } else {
                self.editor.sidebar && panel == Some(side)
            };
            self.button(frame, rect, icon, HitAction::Command(cmd), active);
            if active {
                frame
                    .paint
                    .rect(rect.x, rect.y + 5., 2., rect.h - 10., frame.theme.accent);
            }
        }
        self.button(
            frame,
            area(4., rect.bottom() - 36., 33., 30.),
            Icon::Gear,
            HitAction::Command("settings"),
            false,
        );
    }

    fn status(&mut self, frame: &Frame, rect: Rect) {
        let t = frame.theme;
        frame.paint.surface(rect, t.title);
        frame.line(rect.x, rect.y, rect.w);
        frame.ui(400);
        let mut x = 12.;
        let mode = self.editor.mode_name();
        let display = match mode {
            "STANDARD" => "Standard",
            "EMACS" => "Emacs",
            _ => mode,
        };
        frame.paint.text(x, rect.y + 4., display, t.accent);
        x += frame.paint.measure(display).0 + 24.;
        let pending = self.editor.vim_pending_keys();
        if !pending.is_empty() {
            frame.label(x, rect.y + 4., 120., &pending, t.accent);
            x += frame.paint.measure(&pending).0.min(120.) + 16.;
        }
        if rect.w > 610. && !self.editor.branch().is_empty() {
            frame.paint.icon(Icon::Branch, x, rect.y + 4., t.muted);
            let branch = self.editor.branch();
            frame.label(x + 21., rect.y + 4., 115., branch, t.muted);
            x += 30. + frame.paint.measure(branch).0.min(115.);
        }
        let doc = self.editor.document();
        let cursor = doc.selections()[0].head;
        let line = doc.rope().line_of(cursor);
        let column = doc
            .rope()
            .slice(
                doc.rope().boundary_before_or_at(
                    cursor.saturating_sub(8192).max(doc.rope().line_start(line)),
                )..cursor,
            )
            .chars()
            .count()
            + 1;
        let mode = self.editor.language_info(self.editor.active).name;
        let meta = format!(
            "{mode}    Ln {}, Col {}    UTF-8   {}",
            line + 1,
            column,
            if doc.newline() == "\r\n" {
                "CRLF"
            } else {
                "LF"
            }
        );
        let meta_w = frame.paint.measure(&meta).0;
        frame.label(
            (rect.right() - meta_w - 13.).max(x),
            rect.y + 4.,
            meta_w,
            &meta,
            t.muted,
        );
        let state = self.editor.language_server_state();
        let server = state.label();
        if !server.is_empty() && rect.w > 765. {
            let foreground = if matches!(state, xenia_editor::ServerState::Ready(_)) {
                t.accent
            } else {
                t.muted
            };
            frame.paint.text(x, rect.y + 4., server, foreground);
            let section = frame.paint.measure(server).0 + 19.;
            self.register(
                area(x - 4., rect.y, section, rect.h),
                HitAction::Command("language-server"),
            );
            x += section;
        }
        if !self.editor.status.is_empty() {
            frame.label(
                x,
                rect.y + 4.,
                rect.w - x - meta_w - 34.,
                &self.editor.status,
                t.muted,
            );
        }
    }

    fn which_key(&self, frame: &Frame, width: f32, bottom: f32) {
        let hints = self.editor.vim_hints();
        if hints.is_empty() {
            return;
        }
        let t = frame.theme;
        let width = width.min(310.);
        let count = hints.len().min(((bottom - 26.) / 21.).max(0.) as usize);
        let height = 12. + count as f32 * 21.;
        let y = bottom - height - 4.;
        frame.paint.rect(8., y, width, height, t.border);
        frame
            .paint
            .rect(9., y + 1., width - 2., height - 2., t.panel);
        frame.ui(400);
        for (index, (key, label)) in hints.iter().take(count).enumerate() {
            let y = y + 5. + index as f32 * 21.;
            frame.label(18., y, 58., key, t.accent);
            frame.label(82., y, width - 84., label, t.text);
        }
    }

    fn context_menu(&mut self, frame: &Frame, width: f32, height: f32) {
        let Some(menu) = &self.context else { return };
        let t = frame.theme;
        let h = menu.items.len() as f32 * 25. + 8.;
        let w = 175.;
        let x = menu.x.min(width - w - 4.).max(0.);
        let y = menu.y.min(height - h - 4.).max(0.);
        self.hits.push(Hit {
            rect: area(0., 0., width, height),
            action: HitAction::Dismiss,
        });
        frame.paint.rect(x - 1., y - 1., w + 2., h + 2., t.border);
        frame.paint.rect(x, y, w, h, t.panel);
        frame.ui(400);
        for (i, (label, _)) in menu.items.iter().enumerate() {
            let row = area(x + 4., y + 4. + i as f32 * 25., w - 8., 25.);
            if i == menu.selected || row.contains(self.pointer) {
                frame.paint.surface(row, t.hover);
            }
            frame.label(row.x + 7., row.y + 3., row.w - 14., label, t.text);
            self.hits.push(Hit {
                rect: row,
                action: HitAction::Context(i),
            });
        }
    }

    fn palette(&mut self, frame: &Frame, width: f32, height: f32) {
        let Some(prompt) = &self.editor.prompt else {
            return;
        };
        let t = frame.theme;
        let w = (width - 30.).min(540.);
        let x = ((width - w) / 2.).floor();
        let y = (height * 0.13).floor();
        let max = ((height - y - 80.) / 28.).clamp(0., 10.) as usize;
        let start = prompt.selected.saturating_sub(max.saturating_sub(1));
        let items = self.editor.prompt_results(start + max);
        let h = 63. + (items.len().saturating_sub(start) as f32 * 28.);
        self.hits.push(Hit {
            rect: area(0., 0., width, height),
            action: HitAction::Dismiss,
        });
        frame
            .paint
            .alpha_rect(area(0., 0., width, height), t.background, 0.42);
        frame.paint.rect(x - 1., y - 1., w + 2., h + 2., t.border);
        frame.paint.rect(x, y, w, h, t.panel);
        frame.ui(600);
        let argument = self.editor.argument_label();
        let confirmation = self.editor.terminal_confirmation_label();
        let title = match prompt.kind {
            PromptKind::Commands => "Commands",
            PromptKind::Open => "Open path",
            PromptKind::Save => "Save as",
            PromptKind::Files => "Project files",
            PromptKind::Find => "Find text",
            PromptKind::VimSearch => "Vim search",
            PromptKind::VimHelp => "Vim commands and keys",
            PromptKind::Vim => "Vim command · Tab completes",
            PromptKind::Argument => &argument,
            PromptKind::Completion => "Completions",
            PromptKind::Locations => "Locations",
            PromptKind::Workspaces => "Projects",
            PromptKind::ProjectFolder => "Open project folder · Tab browses",
            PromptKind::Symbols => "Document symbols",
            PromptKind::Leader => "Space commands",
            PromptKind::Settings => "Settings",
            PromptKind::Themes => "Choose theme · arrows preview, Enter applies",
            PromptKind::SettingValue => self
                .editor
                .preferences
                .editing
                .and_then(|i| xenia_editor::SETTINGS.get(i))
                .map_or("Edit setting", |setting| setting.name),
            PromptKind::Languages => "Document language",
            PromptKind::Trust => "Type trust to allow this workspace to run language tooling",
            PromptKind::ProjectSearch | PromptKind::ProjectFindReplace => "Workspace regex",
            PromptKind::ProjectReplacement => "Replace with",
            PromptKind::SearchResults => "Workspace matches",
            PromptKind::RunProject => &confirmation,
            PromptKind::ConfirmGit => "Type confirm to execute the Git operation",
            PromptKind::LocalHistory => "Local file history",
            PromptKind::KeyCommands => "Keyboard shortcuts",
            PromptKind::KeyRecord => "Press keys, then Enter to save",
        };
        frame.label(x + 13., y + 7., w - 26., title, t.text);
        frame
            .paint
            .rect(x + 7., y + 29., w - 14., 28., t.background);
        frame.paint.icon(Icon::Find, x + 15., y + 35., t.faint);
        let value = format!("{}{}▏", prompt.text, self.preedit);
        frame.ui(400);
        if prompt.replace_on_input {
            frame.paint.rect(
                x + 38.,
                y + 31.,
                frame.paint.measure(&value).0.min(w - 56.),
                23.,
                t.selection,
            );
        }
        frame.label(x + 38., y + 34., w - 55., &value, t.text);
        unsafe {
            gtk_im_context_set_cursor_location(
                self.im,
                &ImRect {
                    x: (x + 38. + frame.paint.measure(&value).0.min(w - 56.)) as i32,
                    y: (y + 34.) as i32,
                    w: 1,
                    h: 20,
                },
            );
        }
        for (i, (label, key)) in items.into_iter().enumerate().skip(start) {
            let row = area(x + 7., y + 61. + (i - start) as f32 * 28., w - 14., 27.);
            if i == prompt.selected || row.contains(self.pointer) {
                frame.paint.surface(
                    row,
                    if i == prompt.selected {
                        t.selection
                    } else {
                        t.hover
                    },
                );
            }
            let swatches = if prompt.kind == PromptKind::Themes {
                xenia_editor::ThemeName::from_key(&key)
            } else {
                None
            };
            let swatch_width = if let Some(preset) = swatches {
                let sample = Theme::new(&xenia_editor::Appearance {
                    theme: preset,
                    ..Default::default()
                });
                let start = row.right() - 112.;
                for (i, color) in [
                    sample.background,
                    sample.accent,
                    sample.keyword,
                    sample.string,
                    sample.text,
                ]
                .into_iter()
                .enumerate()
                {
                    let x = start + i as f32 * 19.;
                    frame.paint.rect(x - 1., row.y + 6., 16., 16., t.border);
                    frame.paint.rect(x, row.y + 7., 14., 14., color);
                }
                112.
            } else if let Some(setting) = self.editor.editing_color() {
                let color = xenia_editor::hex_color(&key)
                    .map(|hex| Color((hex >> 16) as u8, (hex >> 8) as u8, hex as u8))
                    .or_else(|| {
                        Theme::new(&xenia_editor::Appearance {
                            theme: self.editor.config.appearance.theme,
                            ..Default::default()
                        })
                        .setting_color(setting.key)
                    });
                if let Some(color) = color {
                    frame
                        .paint
                        .rect(row.right() - 34., row.y + 5., 19., 18., t.border);
                    frame
                        .paint
                        .rect(row.right() - 33., row.y + 6., 17., 16., color);
                }
                36.
            } else {
                0.
            };
            frame.label(
                row.x + 10.,
                row.y + 5.,
                row.w - 20. - swatch_width,
                &label,
                t.text,
            );
            self.hits.push(Hit {
                rect: row,
                action: HitAction::Prompt(i),
            });
        }
    }
}

pub(super) fn focus_color(active: bool, frame: &Frame) -> Color {
    if active {
        frame.theme.accent
    } else {
        frame.theme.border
    }
}
