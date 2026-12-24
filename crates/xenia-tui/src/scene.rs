use std::fmt::Write as _;
use xenia_editor::{DockPanel, Editor, PanelFocus, PromptKind, SidePanel, SplitAxis};
use xenia_render::{Color, Theme, clip, rows_with_selections};

const ESC: &str = "\x1b[";

#[derive(Clone, Copy)]
struct Area {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

struct Canvas {
    buffer: String,
    theme: Theme,
    colors: Option<(Color, Color)>,
}

impl Canvas {
    fn new(theme: Theme) -> Self {
        let mut canvas = Self {
            buffer: String::new(),
            theme,
            colors: None,
        };
        canvas.color(theme.text, theme.background);
        canvas.buffer.push_str("\x1b[H\x1b[2J");
        canvas
    }

    fn at(&mut self, row: usize, col: usize) {
        let _ = write!(self.buffer, "{ESC}{};{}H", row + 1, col + 1);
    }

    fn color(&mut self, fg: Color, bg: Color) {
        if self.colors == Some((fg, bg)) {
            return;
        }
        self.colors = Some((fg, bg));
        let _ = write!(
            self.buffer,
            "{ESC}38;2;{};{};{}m{ESC}48;2;{};{};{}m",
            fg.0, fg.1, fg.2, bg.0, bg.1, bg.2
        );
    }

    fn text(&mut self, y: usize, x: usize, w: usize, text: &str, fg: Color, bg: Color) {
        if w == 0 {
            return;
        }
        self.at(y, x);
        self.color(fg, bg);
        self.buffer.push_str(&clip(text, w));
    }

    fn fill(&mut self, rect: Area, bg: Color) {
        if rect.w == 0 {
            return;
        }
        self.color(self.theme.text, bg);
        let blank = " ".repeat(rect.w);
        for row in rect.y..rect.y + rect.h {
            self.at(row, rect.x);
            self.buffer.push_str(&blank);
        }
    }

    fn h(&mut self, x: usize, y: usize, w: usize) {
        self.text(
            y,
            x,
            w,
            &"─".repeat(w),
            self.theme.border,
            self.theme.background,
        );
    }

    fn v(&mut self, x: usize, y: usize, h: usize) {
        for row in y..y + h {
            self.text(row, x, 1, "│", self.theme.border, self.theme.background);
        }
    }

    fn header(&mut self, editor: &Editor, width: usize) {
        let t = self.theme;
        self.fill(
            Area {
                x: 0,
                y: 0,
                w: width,
                h: 1,
            },
            t.title,
        );
        self.text(0, 1, width - 2, "Xenia", t.accent, t.title);
        let title = editor
            .root
            .as_deref()
            .and_then(|path| path.file_name())
            .map_or_else(
                || "Open workspace".into(),
                |name| name.to_string_lossy().into_owned(),
            );
        self.text(
            0,
            8,
            width.saturating_sub(26),
            &format!("/  {title}"),
            t.text,
            t.title,
        );
        if width > 68 {
            let state = editor.language_server_state();
            let server = state.label();
            let branch = editor.branch();
            let right = [
                clip(branch, 17),
                server.to_owned(),
                "F1  Commands".to_owned(),
            ]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("  │  ");
            self.text(
                0,
                width - right.chars().count() - 2,
                right.chars().count(),
                &right,
                t.muted,
                t.title,
            );
        }
    }

    fn sidebar(&mut self, editor: &Editor, rect: Area) {
        let t = self.theme;
        self.fill(rect, t.panel);
        let title = match editor.layout.side {
            SidePanel::Project => "Files",
            SidePanel::Git => "Source control",
            SidePanel::Extensions => "Extensions",
        };
        self.text(
            rect.y,
            rect.x + 1,
            rect.w.saturating_sub(2),
            title,
            if editor.panel_focus == PanelFocus::Sidebar {
                t.accent
            } else {
                t.text
            },
            t.panel,
        );
        if rect.h < 3 {
            return;
        }
        let visible = rect.h - 2;
        match editor.layout.side {
            SidePanel::Project => {
                let path = editor.explorer_folder();
                let folder = path.map(|path| {
                    path.file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy()
                });
                let label = if editor.explorer_can_go_up() {
                    format!("↑ {}", folder.as_deref().unwrap_or_default())
                } else {
                    folder
                        .as_deref()
                        .unwrap_or("F1 Open project folder")
                        .to_owned()
                };
                self.text(rect.y + 1, rect.x + 1, rect.w - 2, &label, t.muted, t.panel);
                if path.is_some() && editor.tree_rows.is_empty() {
                    self.text(
                        rect.y + 2,
                        rect.x + 1,
                        rect.w - 2,
                        "No files in this folder",
                        t.muted,
                        t.panel,
                    );
                }
                let top = editor
                    .tree_selected
                    .saturating_sub(visible.saturating_sub(1));
                for (i, row) in editor.tree_rows.iter().enumerate().skip(top).take(visible) {
                    let active = editor.document().path() == Some(row.path.as_path())
                        || (editor.panel_focus == PanelFocus::Sidebar && editor.tree_selected == i);
                    let style = editor.config.appearance.file_icons;
                    let kind = xenia_render::FileKind::from_path(Some(&row.path));
                    let marker = if row.folder && row.expanded {
                        "▾"
                    } else if row.folder {
                        "▸"
                    } else if style == xenia_editor::FileIcons::Plain {
                        if row.parent_last { "└" } else { "├" }
                    } else {
                        match kind {
                            xenia_render::FileKind::Code => "‹›",
                            xenia_render::FileKind::Text => "≡",
                            xenia_render::FileKind::Config => "◇",
                            xenia_render::FileKind::Image => "▧",
                            xenia_render::FileKind::Other => "·",
                        }
                    };
                    let prefix = format!("{}{marker} ", "  ".repeat(row.depth.min(14)));
                    let name = row.path.file_name().unwrap_or_default().to_string_lossy();
                    self.text(
                        rect.y + 2 + i - top,
                        rect.x + 1,
                        rect.w - 2,
                        &format!("{prefix}{name}"),
                        if active {
                            t.text
                        } else {
                            t.file_color(kind, style, t.muted)
                        },
                        if active { t.selection } else { t.panel },
                    );
                }
            }
            SidePanel::Git => {
                let branch = editor.branch();
                self.text(
                    rect.y + 1,
                    rect.x + 1,
                    rect.w - 2,
                    if branch.is_empty() {
                        "No Git repository"
                    } else {
                        branch
                    },
                    t.muted,
                    t.panel,
                );
                for (i, item) in editor.git_changes().iter().take(visible).enumerate() {
                    self.text(
                        rect.y + 2 + i,
                        rect.x + 1,
                        rect.w - 2,
                        &format!("{} {}", item.status, item.path),
                        t.text,
                        t.panel,
                    );
                }
            }
            SidePanel::Extensions => {
                if editor.extension_items().is_empty() {
                    self.text(
                        rect.y + 2,
                        rect.x + 1,
                        rect.w - 2,
                        "No installed extensions",
                        t.faint,
                        t.panel,
                    );
                }
                for (i, (name, version)) in
                    editor.extension_items().iter().take(visible).enumerate()
                {
                    self.text(
                        rect.y + 2 + i,
                        rect.x + 1,
                        rect.w - 2,
                        &format!("{name}  {version}"),
                        t.text,
                        t.panel,
                    );
                }
            }
        }
    }

    fn outline(&mut self, editor: &Editor, rect: Area) {
        let t = self.theme;
        self.fill(rect, t.panel);
        self.text(
            rect.y,
            rect.x + 1,
            rect.w - 2,
            "Outline",
            if editor.panel_focus == PanelFocus::Outline {
                t.accent
            } else {
                t.text
            },
            t.panel,
        );
        let symbols = editor.symbols(editor.active);
        if symbols.is_empty() && rect.h > 2 {
            self.text(
                rect.y + 2,
                rect.x + 1,
                rect.w - 2,
                "No document symbols",
                t.faint,
                t.panel,
            );
        }
        for (i, symbol) in symbols.iter().take(rect.h.saturating_sub(2)).enumerate() {
            let depth = "  ".repeat(symbol.depth.min(8));
            self.text(
                rect.y + 2 + i,
                rect.x + 1,
                rect.w - 2,
                &format!("{depth}{}  {}", symbol.name, symbol.line + 1),
                t.muted,
                t.panel,
            );
        }
    }

    fn editor(&mut self, editor: &mut Editor, rect: Area, pane: usize, chrome: bool) {
        let t = self.theme;
        let active = editor.active == pane;
        let chrome_h = if chrome && rect.h >= 3 { 2 } else { 0 };
        let number_style = editor.config.appearance.line_numbers;
        let number_width = if number_style == xenia_editor::LineNumbers::Hidden {
            2
        } else {
            let lines = editor.tabs[editor.views[pane].tab].document.rope().lines();
            (lines.max(1).ilog10() as usize + 3).max(if rect.w > 40 { 6 } else { 4 })
        };
        let columns = rect.w.saturating_sub(number_width + 1);
        let height = rect.h - chrome_h;
        if active {
            editor.height = height.max(1);
            editor.width = columns;
        }
        if columns == 0 || height == 0 {
            return;
        }
        let view = &editor.views[pane];
        let doc = &editor.tabs[view.tab].document;
        if let Some(xenia_editor::Preview::Image {
            width,
            height,
            rgba,
        }) = &editor.tabs[view.tab].preview
        {
            let (w, h) = (*width as usize, *height as usize);
            let scale = ((rect.w.saturating_sub(4)) as f32 / w as f32)
                .min(rect.h.saturating_sub(4) as f32 * 2.0 / h as f32);
            let columns = ((w as f32 * scale) as usize).max(1);
            let pixels = ((h as f32 * scale) as usize).max(1);
            let pixel = |x: usize, y: usize| {
                let at = 4 * (y.min(pixels - 1) * h / pixels * w + x * w / columns);
                if rgba[at + 3] < 128 {
                    t.background
                } else {
                    Color(rgba[at], rgba[at + 1], rgba[at + 2])
                }
            };
            for y in 0..pixels.div_ceil(2) {
                self.at(rect.y + y + 1, rect.x + (rect.w - columns) / 2);
                for x in 0..columns {
                    self.color(pixel(x, y * 2), pixel(x, y * 2 + 1));
                    self.buffer.push('▀');
                }
            }
            self.text(
                rect.y + rect.h - 1,
                rect.x + 3,
                rect.w.saturating_sub(3),
                &format!("{}  {width} × {height}", doc.title()),
                t.muted,
                t.panel,
            );
            return;
        }

        if chrome_h != 0 {
            self.fill(Area { h: 1, ..rect }, t.title);
            let mut x = rect.x;
            let tabs: Vec<_> = editor.pane_tabs(pane).collect();
            let visible = (rect.w / 13).max(1);
            let start = tabs
                .iter()
                .position(|&i| i == view.tab)
                .unwrap_or(0)
                .saturating_sub(visible - 1);
            for &i in tabs.iter().skip(start) {
                if x + 7 >= rect.x + rect.w {
                    break;
                }
                let tab = &editor.tabs[i];
                let title = format!(
                    " {}{}{} ",
                    if tab.pinned { "◆ " } else { "" },
                    clip(tab.document.title(), 18),
                    if tab.document.dirty() { " •" } else { "" }
                );
                let w =
                    unicode_width::UnicodeWidthStr::width(title.as_str()).min(rect.x + rect.w - x);
                self.text(
                    rect.y,
                    x,
                    w,
                    &title,
                    if view.tab == i { t.accent } else { t.muted },
                    if view.tab == i { t.selection } else { t.title },
                );
                x += w;
            }
            let breadcrumbs = editor.breadcrumbs(pane).join("  ›  ");
            self.text(
                rect.y + 1,
                rect.x + 1,
                rect.w - 1,
                &breadcrumbs,
                t.muted,
                t.background,
            );
        }
        let spans = editor.spans(pane);
        let diagnostics = editor.diagnostic_lines(pane);
        let cursor_line = doc.rope().line_of(doc.selections()[0].head);
        let ranges = editor.vim_visual_ranges(pane);
        for (i, row) in rows_with_selections(
            doc,
            view.top,
            view.left,
            height,
            columns,
            editor.config.tab_width as usize,
            ranges.as_deref(),
        )
        .into_iter()
        .enumerate()
        {
            let y = rect.y + chrome_h + i;
            let current = active && !row.cursors.is_empty();
            let shade = current && editor.config.appearance.highlight_line;
            let bg = if shade { t.line } else { t.background };
            if shade {
                self.fill(
                    Area {
                        x: rect.x,
                        y,
                        w: rect.w,
                        h: 1,
                    },
                    bg,
                );
            }
            let fold = if row.folded > 0 { "›" } else { " " };
            let number = xenia_render::line_number(number_style, row.line, cursor_line)
                .map_or_else(
                    || format!("{fold} "),
                    |number| format!("{number:>width$}{fold} ", width = number_width - 2),
                );
            self.text(
                y,
                rect.x,
                number_width,
                &number,
                if diagnostics.contains(&row.line) {
                    t.warning
                } else if current {
                    t.accent
                } else {
                    t.faint
                },
                bg,
            );
            self.at(y, rect.x + number_width);
            let mut end = 0;
            let show_cursor = current && editor.panel_focus == PanelFocus::Editor;
            let mut leading = view.left == 0;
            for cell in row.cells {
                let selection = row.selections.iter().any(|r| r.contains(&cell.column));
                let cursor = show_cursor && row.cursors.contains(&cell.column);
                leading &= cell.text.bytes().all(|b| b == b' ');
                let guide = editor.config.indent_guides
                    && leading
                    && cell.column % editor.config.tab_width as usize == 0;
                let fg = if cursor {
                    t.background
                } else if guide {
                    t.guide
                } else {
                    t.syntax(spans, cell.offset)
                };
                self.color(
                    fg,
                    if cursor {
                        t.accent
                    } else if selection {
                        t.selection
                    } else {
                        bg
                    },
                );
                if guide && cell.width > 0 {
                    self.buffer.push('│');
                    self.buffer.push_str(&" ".repeat(cell.width - 1));
                } else {
                    self.buffer.push_str(&cell.text);
                }
                end = cell.column + cell.width;
            }
            if show_cursor && row.cursors.contains(&end) && end < columns {
                self.color(t.background, t.accent);
                self.buffer.push(' ');
            } else if (row.folded > 0 || row.clipped) && end < columns {
                self.color(t.faint, bg);
                self.buffer.push('…');
            }
        }
    }

    fn dock(&mut self, editor: &mut Editor, rect: Area, panel: DockPanel) {
        let t = self.theme;
        self.h(rect.x, rect.y, rect.w);
        self.fill(
            Area {
                y: rect.y + 1,
                h: 1,
                ..rect
            },
            t.title,
        );
        let mut x = rect.x + 1;
        for (id, label) in [
            (DockPanel::Terminal, "TERMINAL"),
            (DockPanel::Problems, "Problems"),
            (DockPanel::Output, "Output"),
            (DockPanel::Debug, "Debug Console"),
        ] {
            let w = label.len() + 3;
            if x + w >= rect.x + rect.w {
                break;
            }
            self.text(
                rect.y + 1,
                x,
                w,
                label,
                if panel == id { t.accent } else { t.muted },
                t.title,
            );
            x += w;
        }
        let terminal_header = usize::from(panel == DockPanel::Terminal);
        let lines = rect.h.saturating_sub(2 + terminal_header);
        let cols = rect.w.saturating_sub(2);
        if lines == 0 {
            return;
        }
        match panel {
            DockPanel::Terminal => {
                let selected_task = editor.terminal_task_selected();
                let mut x = rect.x + 1;
                self.text(
                    rect.y + 2,
                    x,
                    cols,
                    "Shell",
                    if selected_task { t.muted } else { t.accent },
                    t.title,
                );
                x += 7;
                if editor.terminal_task_available() {
                    self.text(
                        rect.y + 2,
                        x,
                        (rect.x + rect.w).saturating_sub(x),
                        "Task",
                        if selected_task { t.accent } else { t.muted },
                        t.title,
                    );
                    x += 7;
                }
                let state = editor.terminal_status();
                let status = if state.is_empty() {
                    "F5 Run · F7 Test · F10 Switch · F12 Focus"
                } else {
                    &state
                };
                self.text(
                    rect.y + 2,
                    x,
                    (rect.x + rect.w).saturating_sub(x + 1),
                    status,
                    t.muted,
                    t.title,
                );
                editor.terminal_size(lines as u16, cols as u16);
                if let Some(terminal) = editor.terminal() {
                    for row in 0..lines {
                        for run in terminal.runs(row as u16) {
                            let (fg, bg) = t.terminal(run.foreground, run.background, run.inverse);
                            let column = usize::from(run.column);
                            if column < cols {
                                self.text(
                                    rect.y + row + 3,
                                    rect.x + column + 1,
                                    cols - column,
                                    &run.text,
                                    fg,
                                    bg,
                                );
                            }
                        }
                    }
                    if editor.terminal_focused()
                        && let Some((r, c)) = terminal.cursor()
                        && (r as usize) < lines
                        && (c as usize) < cols
                    {
                        self.text(
                            rect.y + r as usize + 3,
                            rect.x + c as usize + 1,
                            1,
                            " ",
                            t.background,
                            t.accent,
                        );
                    }
                } else {
                    self.text(
                        rect.y + 3,
                        rect.x + 1,
                        cols,
                        "Start terminal from the command palette",
                        t.faint,
                        t.background,
                    );
                }
            }
            DockPanel::Problems => {
                if editor.problems().is_empty() {
                    self.text(
                        rect.y + 2,
                        rect.x + 1,
                        cols,
                        "No diagnostics reported",
                        t.faint,
                        t.background,
                    );
                }
                for (i, item) in editor.problems().iter().take(lines).enumerate() {
                    let file = item.path.file_name().unwrap_or_default().to_string_lossy();
                    self.text(
                        rect.y + 2 + i,
                        rect.x + 1,
                        cols,
                        &format!("{file}:{}  {}", item.position.line + 1, item.message),
                        if item.severity == 1 {
                            t.error
                        } else {
                            t.warning
                        },
                        t.background,
                    );
                }
            }
            DockPanel::Debug | DockPanel::Output => {
                let log = if panel == DockPanel::Debug {
                    &editor.debug_output
                } else {
                    &editor.dock_output
                };
                for (i, line) in log.iter().skip(log.len().saturating_sub(lines)).enumerate() {
                    self.text(rect.y + 2 + i, rect.x + 1, cols, line, t.text, t.background);
                }
            }
        }
    }

    fn status(&mut self, editor: &Editor, width: usize, row: usize) {
        let t = self.theme;
        self.fill(
            Area {
                x: 0,
                y: row,
                w: width,
                h: 1,
            },
            t.title,
        );
        let mode = editor.mode_name();
        self.text(row, 1, width - 2, mode, t.accent, t.title);
        let doc = editor.document();
        let cursor = doc.selections()[0].head;
        let line = doc.rope().line_of(cursor);
        let pending = editor.vim_pending_keys();
        let mut mode_width = mode.len() + 3;
        if !pending.is_empty() {
            self.text(row, mode_width, 16, &pending, t.accent, t.title);
            mode_width += pending.chars().count().min(16) + 2;
        }
        let hints = editor.vim_hints();
        let count = hints.len().min(row.saturating_sub(3));
        if count > 0 {
            let left = width.saturating_sub(44);
            let area = Area {
                x: left,
                y: row - count,
                w: width - left,
                h: count,
            };
            self.fill(area, t.panel);
            for (index, (key, label)) in hints.iter().take(count).enumerate() {
                let y = area.y + index;
                self.text(y, left + 1, 8, key, t.accent, t.panel);
                self.text(
                    y,
                    left + 10,
                    area.w.saturating_sub(11),
                    label,
                    t.text,
                    t.panel,
                );
            }
        }
        let title = format!(
            "Ln {}:{}   UTF-8",
            line + 1,
            cursor - doc.rope().line_start(line) + 1
        );
        let right = width.saturating_sub(title.len() + 1).max(mode_width);
        self.text(
            row,
            mode_width,
            right.saturating_sub(mode_width + 2),
            &editor.status,
            t.muted,
            t.title,
        );
        self.text(
            row,
            right,
            width.saturating_sub(right + 1),
            &title,
            t.text,
            t.title,
        );
    }

    fn prompt(&mut self, editor: &Editor, width: usize, height: usize) {
        let Some(prompt) = &editor.prompt else { return };
        let t = self.theme;
        let w = width.saturating_sub(6).min(76);
        let x = (width - w) / 2;
        let shown = height.saturating_sub(6).min(10);
        let top = prompt.selected.saturating_sub(shown.saturating_sub(1));
        let items = editor.prompt_results(top + shown);
        let h = 3 + items.len().saturating_sub(top);
        let y = if prompt.kind == PromptKind::Leader {
            height.saturating_sub(h + 2)
        } else {
            2
        };
        self.fill(Area { x, y, w, h }, t.raised);
        for line in [y, y + h - 1] {
            self.text(line, x, w, &"─".repeat(w), t.border, t.raised);
        }
        let confirmation = editor.terminal_confirmation_label();
        let label = match prompt.kind {
            PromptKind::Commands => "Commands",
            PromptKind::Files => "Project files",
            PromptKind::Open => "Open path",
            PromptKind::Save => "Save as",
            PromptKind::Find => "Find",
            PromptKind::VimSearch => "Vim search",
            PromptKind::VimHelp => "Vim commands and keys",
            PromptKind::Vim => ":  Tab completes",
            PromptKind::Argument => "Argument",
            PromptKind::Completion => "Completions",
            PromptKind::Locations => "Locations",
            PromptKind::Workspaces => "Projects",
            PromptKind::ProjectFolder => "Open project folder · Tab browses",
            PromptKind::Symbols => "Outline",
            PromptKind::Leader => "Space commands",
            PromptKind::Settings => "Settings",
            PromptKind::Themes => "Choose theme · arrows preview",
            PromptKind::SettingValue => "Edit setting",
            PromptKind::Languages => "Document language",
            PromptKind::Trust => "Type trust to allow this project to run language tooling",
            PromptKind::ProjectSearch | PromptKind::ProjectFindReplace => "Workspace regex",
            PromptKind::ProjectReplacement => "Replace with",
            PromptKind::SearchResults => "Workspace matches",
            PromptKind::RunProject => &confirmation,
            PromptKind::ConfirmGit => "Type confirm to execute the Git operation",
            PromptKind::LocalHistory => "Local file history",
            PromptKind::KeyCommands => "Keyboard shortcuts",
            PromptKind::KeyRecord => "Press keys, then Enter to save",
        };
        self.text(
            y + 1,
            x + 1,
            w - 2,
            &format!("{label}  ›  {}▏", prompt.text),
            t.accent,
            t.raised,
        );
        for (i, (label, _)) in items.into_iter().enumerate().skip(top) {
            let row = y + 2 + i - top;
            if i == prompt.selected {
                self.fill(Area { x, y: row, w, h: 1 }, t.selection);
            }
            self.text(
                row,
                x + 2,
                w - 4,
                &label,
                t.text,
                if i == prompt.selected {
                    t.selection
                } else {
                    t.raised
                },
            );
        }
    }
}

pub fn render(editor: &mut Editor, width: usize, height: usize) -> String {
    if height < 4 || width < 18 {
        return String::new();
    }
    let mut canvas = Canvas::new(Theme::with_preset(
        &editor.render_appearance(),
        editor.preview_theme(),
    ));
    let chrome = !editor.focus;
    let top = usize::from(chrome);
    if chrome {
        canvas.header(editor, width);
    }
    let dock = editor.layout.dock.filter(|_| chrome && height >= 12);
    let dock_height = if dock.is_some() {
        (height.saturating_sub(6) / 2).min(editor.config.terminal_rows as usize + 2)
    } else {
        0
    };
    let vertical = height - top - dock_height - 1;
    let side = usize::from(chrome && editor.sidebar && width >= 77) * (width / 5).clamp(20, 33);
    let outline =
        usize::from(chrome && editor.layout.outline && width >= 110) * (width / 5).clamp(24, 37);
    let right = editor.layout.side_right;
    let mut editor_x = 0;
    let mut editor_w = width;
    for (w, is_side) in [(side, true), (outline, false)] {
        if w == 0 {
            continue;
        }
        let left = is_side != right;
        let x = if left {
            editor_x
        } else {
            editor_x + editor_w - w
        };
        let rect = Area {
            x,
            y: top,
            w,
            h: vertical,
        };
        if is_side {
            canvas.sidebar(editor, rect);
        } else {
            canvas.outline(editor, rect);
        }
        editor_w -= w + 1;
        let boundary = if left { x + w } else { x - 1 };
        canvas.v(boundary, top, vertical);
        if left {
            editor_x += w + 1;
        }
    }
    let area = Area {
        x: editor_x,
        y: top,
        w: editor_w,
        h: vertical,
    };
    if editor.views.len() == 1 {
        canvas.editor(editor, area, 0, chrome);
    } else {
        match editor.layout.split {
            SplitAxis::Vertical => {
                let midpoint = ((area.w - 1) as f32 * editor.layout.split_ratio) as usize;
                canvas.editor(
                    editor,
                    Area {
                        w: midpoint,
                        ..area
                    },
                    0,
                    chrome,
                );
                canvas.v(area.x + midpoint, area.y, area.h);
                canvas.editor(
                    editor,
                    Area {
                        x: area.x + midpoint + 1,
                        w: area.w - midpoint - 1,
                        ..area
                    },
                    1,
                    chrome,
                );
            }
            SplitAxis::Horizontal => {
                let midpoint = ((area.h - 1) as f32 * editor.layout.split_ratio) as usize;
                canvas.editor(
                    editor,
                    Area {
                        h: midpoint,
                        ..area
                    },
                    0,
                    chrome,
                );
                canvas.h(area.x, area.y + midpoint, area.w);
                canvas.editor(
                    editor,
                    Area {
                        y: area.y + midpoint + 1,
                        h: area.h - midpoint - 1,
                        ..area
                    },
                    1,
                    chrome,
                );
            }
        }
    }
    if let Some(dock) = dock {
        canvas.dock(
            editor,
            Area {
                x: 0,
                y: height - dock_height - 1,
                w: width,
                h: dock_height,
            },
            dock,
        );
    }
    canvas.status(editor, width, height - 1);
    canvas.prompt(editor, width, height);
    canvas.buffer
}
