use super::*;
use xenia_lsp::syntax::SymbolKind;

impl App {
    pub(super) fn sidebar(&mut self, frame: &Frame, rect: Rect) {
        let t = frame.theme;
        let side = self.editor.layout.side;
        let title = match side {
            SidePanel::Project => "Project",
            SidePanel::Git => "Source control",
            SidePanel::Extensions => "Extensions",
        };
        frame.paint.surface(rect, t.panel);
        let edge = if self.editor.layout.side_right {
            rect.x
        } else {
            rect.right() - 1.
        };
        frame.vertical(edge, rect.y, rect.h);
        frame.paint.clip(rect);
        frame.ui(600);
        frame.paint.text(rect.x + 12., rect.y + 8., title, t.text);
        frame.line(rect.x, rect.y + frame.metrics.tab, rect.w);
        if self.editor.panel_focus == PanelFocus::Sidebar {
            frame.paint.rect(
                rect.x + 1.,
                rect.y + frame.metrics.tab - 1.,
                40.,
                1.,
                focus_color(true, frame),
            );
        }
        let top = rect.y + frame.metrics.tab + 3.;
        match side {
            SidePanel::Project => self.project_panel(frame, rect, top),
            SidePanel::Git => self.git_panel(frame, rect, top),
            SidePanel::Extensions => self.extensions_panel(frame, rect, top),
        }
        frame.paint.pop();
    }

    fn project_panel(&mut self, frame: &Frame, rect: Rect, top: f32) {
        let t = frame.theme;
        let has_project = self.editor.root.is_some();
        let open_x = rect.right() - if has_project { 52. } else { 28. };
        self.button(
            frame,
            area(open_x, rect.y + 4., 23., 24.),
            Icon::Folder,
            HitAction::Command("project-open"),
            false,
        );
        if has_project {
            self.button(
                frame,
                area(rect.right() - 28., rect.y + 4., 23., 24.),
                Icon::Close,
                HitAction::Command("project-close"),
                false,
            );
        } else {
            frame.ui(400);
            let row = area(rect.x + 7., top + 5., rect.w - 14., frame.metrics.item);
            if row.contains(self.pointer) {
                frame.paint.surface(row, t.hover);
            }
            frame
                .paint
                .icon(Icon::Folder, row.x + 5., row.y + 4., t.muted);
            frame.label(row.x + 28., row.y + 3., row.w - 33., "Open folder…", t.text);
            self.register(row, HitAction::Command("project-open"));
            let recent = area(row.x, row.y + frame.metrics.item, row.w, frame.metrics.item);
            if recent.contains(self.pointer) {
                frame.paint.surface(recent, t.hover);
            }
            frame.label(
                recent.x + 28.,
                recent.y + 3.,
                recent.w - 33.,
                "Recent projects…",
                t.muted,
            );
            self.register(recent, HitAction::Command("workspaces"));
            return;
        }
        let mut x = rect.x + 4.;
        for (icon, command, enabled) in [
            (
                Icon::Left,
                "explorer-back",
                self.editor.explorer_can_go_back(),
            ),
            (
                Icon::Right,
                "explorer-forward",
                self.editor.explorer_can_go_forward(),
            ),
            (Icon::Up, "explorer-up", self.editor.explorer_can_go_up()),
        ] {
            let item = area(x, top, 19., frame.metrics.item);
            if enabled {
                self.button(frame, item, icon, HitAction::Command(command), false);
            } else {
                frame.icon(icon, item, t.guide);
            }
            x += 19.;
        }
        let name = self
            .editor
            .explorer_folder()
            .map(|path| {
                path.file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
            })
            .unwrap_or_default();
        let root_row = area(x + 2., top, rect.right() - x - 6., frame.metrics.item);
        if root_row.contains(self.pointer) {
            frame.paint.surface(root_row, t.hover);
        }
        frame
            .paint
            .icon(Icon::Folder, root_row.x + 4., top + 4., t.muted);
        frame.label(root_row.x + 24., top + 3., root_row.w - 30., &name, t.text);
        self.register(root_row, HitAction::Command("workspaces"));
        frame.ui(400);
        let height = ((rect.bottom() - top - frame.metrics.item) / frame.metrics.item)
            .floor()
            .max(0.) as usize;
        if self.editor.panel_focus == PanelFocus::Sidebar {
            let selected = self.editor.tree_selected;
            self.tree_top = self
                .tree_top
                .min(selected)
                .max(selected.saturating_sub(height.saturating_sub(1)));
        }
        self.tree_top = self
            .tree_top
            .min(self.editor.tree_rows.len().saturating_sub(height));
        let active_path = self.editor.document().path().map(|p| p.to_owned());
        let shown = self
            .editor
            .tree_rows
            .iter()
            .enumerate()
            .skip(self.tree_top)
            .take(height);
        if self.editor.tree_rows.is_empty() {
            frame.label(
                rect.x + 12.,
                top + frame.metrics.item + 5.,
                rect.w - 24.,
                "No files in this folder",
                t.muted,
            );
        }
        let mut hits = Vec::new();
        for (i, row) in shown {
            let y = top + frame.metrics.item + (i - self.tree_top) as f32 * frame.metrics.item;
            let bounds = area(rect.x + 5., y, rect.w - 10., frame.metrics.item);
            let active = active_path.as_deref() == Some(row.path.as_path());
            let selected =
                self.editor.panel_focus == PanelFocus::Sidebar && self.editor.tree_selected == i;
            if active || selected || bounds.contains(self.pointer) {
                frame.paint.surface(
                    bounds,
                    if active || selected {
                        t.selection
                    } else {
                        t.hover
                    },
                );
            }
            if active {
                frame
                    .paint
                    .rect(bounds.x, y + 4., 2., frame.metrics.item - 8., t.accent);
            }
            let folder_x = rect.x + 15. + row.depth.min(9) as f32 * 13.;
            for depth in 0..row.depth.min(9) {
                frame.paint.rect(
                    rect.x + 21. + depth as f32 * 13.,
                    y,
                    1.,
                    frame.metrics.item,
                    t.guide,
                );
            }
            if row.folder {
                frame.paint.icon(
                    if row.expanded {
                        Icon::Down
                    } else {
                        Icon::Chevron
                    },
                    folder_x,
                    y + 4.,
                    t.faint,
                );
            }
            let style = self.editor.config.appearance.file_icons;
            let (icon, color) = if row.folder {
                let colored = style == xenia_editor::FileIcons::Colored;
                (
                    Icon::Folder,
                    if active || colored { t.accent } else { t.muted },
                )
            } else {
                crate::icons::file_icon(
                    xenia_render::FileKind::from_path(Some(&row.path)),
                    style,
                    t,
                    if active { t.accent } else { t.faint },
                )
            };
            frame.paint.icon(
                icon,
                folder_x + 17.,
                y + (frame.metrics.item - 16.) * 0.5,
                color,
            );
            let label_x = folder_x + 38.;
            let name = row.path.file_name().unwrap_or_default().to_string_lossy();
            frame.label(
                label_x,
                y + 3.,
                rect.right() - label_x - 8.,
                &name,
                if active { t.text } else { t.muted },
            );
            hits.push(Hit {
                rect: bounds,
                action: HitAction::Tree(i),
            });
        }
        self.hits.extend(hits);
        if self.editor.tree_rows.is_empty() {
            frame.label(
                rect.x + 13.,
                top + frame.metrics.item + 7.,
                rect.w - 25.,
                if self.editor.busy() {
                    "Indexing workspace…"
                } else {
                    "No indexed files"
                },
                t.faint,
            );
        }
    }

    fn git_panel(&mut self, frame: &Frame, rect: Rect, top: f32) {
        let t = frame.theme;
        self.button(
            frame,
            area(rect.right() - 30., rect.y + 4., 25., 24.),
            Icon::Branch,
            HitAction::Command("git-status"),
            false,
        );
        frame.ui(400);
        let branch = self.editor.branch();
        let changes = self.editor.git_changes();
        if branch.is_empty() {
            frame.label(
                rect.x + 12.,
                top + 6.,
                rect.w - 24.,
                "No Git repository detected",
                t.faint,
            );
            return;
        }
        frame.label(rect.x + 12., top + 5., rect.w - 24., branch, t.text);
        frame.line(rect.x + 10., top + frame.metrics.item, rect.w - 20.);
        if changes.is_empty() {
            frame.label(
                rect.x + 12.,
                top + frame.metrics.item + 7.,
                rect.w - 24.,
                "Working tree clean",
                t.faint,
            );
        }
        for (index, change) in changes
            .iter()
            .take(
                ((rect.bottom() - top - frame.metrics.item) / frame.metrics.item).max(0.) as usize,
            )
            .enumerate()
        {
            let bounds = area(
                rect.x + 5.,
                top + frame.metrics.item + index as f32 * frame.metrics.item,
                rect.w - 10.,
                frame.metrics.item,
            );
            if bounds.contains(self.pointer) {
                frame.paint.surface(bounds, t.hover);
            }
            frame.label(
                bounds.x + 6.,
                bounds.y + 3.,
                bounds.w - 43.,
                &change.path,
                t.text,
            );
            frame.label(
                bounds.right() - 33.,
                bounds.y + 3.,
                29.,
                &change.status,
                t.warning,
            );
            self.hits.push(Hit {
                rect: bounds,
                action: HitAction::GitDiff(index),
            });
        }
    }

    fn extensions_panel(&mut self, frame: &Frame, rect: Rect, top: f32) {
        frame.ui(400);
        let items = self.editor.extension_items();
        if items.is_empty() {
            frame.label(
                rect.x + 12.,
                top + 6.,
                rect.w - 24.,
                "No installed extensions",
                frame.theme.faint,
            );
            return;
        }
        for (index, (id, version)) in items
            .iter()
            .take(((rect.bottom() - top) / frame.metrics.item).max(0.) as usize)
            .enumerate()
        {
            let bounds = area(
                rect.x + 5.,
                top + index as f32 * frame.metrics.item,
                rect.w - 10.,
                frame.metrics.item,
            );
            if bounds.contains(self.pointer) {
                frame.paint.surface(bounds, frame.theme.hover);
            }
            frame.paint.icon(
                Icon::Blocks,
                bounds.x + 5.,
                bounds.y + 4.,
                frame.theme.faint,
            );
            frame.label(
                bounds.x + 26.,
                bounds.y + 3.,
                bounds.w - 75.,
                id,
                frame.theme.text,
            );
            frame.label(
                bounds.right() - 47.,
                bounds.y + 3.,
                41.,
                version,
                frame.theme.faint,
            );
            self.hits.push(Hit {
                rect: bounds,
                action: HitAction::Extension(index),
            });
        }
    }

    pub(super) fn outline(&mut self, frame: &Frame, rect: Rect) {
        let t = frame.theme;
        frame.paint.surface(rect, t.panel);
        frame.vertical(
            if self.editor.layout.side_right {
                rect.right() - 1.
            } else {
                rect.x
            },
            rect.y,
            rect.h,
        );
        frame.paint.clip(rect);
        frame.ui(600);
        frame
            .paint
            .icon(Icon::Outline, rect.x + 10., rect.y + 8., t.muted);
        frame
            .paint
            .text(rect.x + 32., rect.y + 7., "Outline", t.text);
        self.button(
            frame,
            area(rect.right() - 29., rect.y + 4., 24., 24.),
            Icon::Warning,
            HitAction::Command("dock-problems"),
            !self.editor.problems().is_empty(),
        );
        frame.line(rect.x, rect.y + frame.metrics.tab, rect.w);
        if self.editor.panel_focus == PanelFocus::Outline {
            frame.paint.rect(
                rect.x + 1.,
                rect.y + frame.metrics.tab - 1.,
                55.,
                1.,
                t.accent,
            );
        }
        frame.ui(400);
        let active = self.editor.active;
        let doc = self.editor.document();
        let caret_line = doc.rope().line_of(doc.selections()[0].head);
        let symbols = self.editor.symbols(active);
        let chosen = symbols
            .iter()
            .rposition(|symbol| symbol.line <= caret_line && caret_line <= symbol.end_line);
        let height = ((rect.h - frame.metrics.tab - 5.) / frame.metrics.item).max(0.) as usize;
        if symbols.is_empty() {
            frame.label(
                rect.x + 12.,
                rect.y + frame.metrics.tab + 11.,
                rect.w - 24.,
                "No document symbols",
                t.faint,
            );
        }
        self.outline_top = self.outline_top.min(symbols.len().saturating_sub(height));
        for (index, symbol) in symbols
            .iter()
            .enumerate()
            .skip(self.outline_top)
            .take(height)
        {
            let row = area(
                rect.x + 5.,
                rect.y
                    + frame.metrics.tab
                    + 4.
                    + (index - self.outline_top) as f32 * frame.metrics.item,
                rect.w - 10.,
                frame.metrics.item,
            );
            if row.contains(self.pointer) || chosen == Some(index) {
                frame.paint.surface(
                    row,
                    if chosen == Some(index) {
                        t.line
                    } else {
                        t.hover
                    },
                );
            }
            let (icon, color) = match symbol.kind {
                SymbolKind::Function => (Icon::Function, t.number),
                SymbolKind::Type => (Icon::Type, t.ty),
                SymbolKind::Import => (Icon::Import, t.faint),
                SymbolKind::Field => (Icon::File, t.faint),
                SymbolKind::Module => (Icon::Folder, t.muted),
            };
            let x = row.x + 7. + 12. * symbol.depth.min(5) as f32;
            frame.paint.icon(icon, x, row.y + 4., color);
            frame.label(
                x + 21.,
                row.y + 3.,
                row.right() - x - 25.,
                &symbol.name,
                if chosen == Some(index) {
                    t.text
                } else {
                    t.muted
                },
            );
            self.hits.push(Hit {
                rect: row,
                action: HitAction::Symbol {
                    pane: active,
                    offset: symbol.offset,
                },
            });
        }
        frame.paint.pop();
    }

    pub(super) fn dock(&mut self, frame: &Frame, rect: Rect, active: DockPanel) {
        let t = frame.theme;
        frame.paint.surface(rect, t.background);
        frame
            .paint
            .rect(rect.x, rect.y, rect.w, frame.metrics.tab, t.panel);
        frame.line(rect.x, rect.y, rect.w);
        frame.line(rect.x, rect.y + frame.metrics.tab - 1., rect.w);
        frame.ui(400);
        let mut x = rect.x + 6.;
        for (panel, label, icon, command) in [
            (
                DockPanel::Terminal,
                "Terminal",
                Icon::Terminal,
                "show-terminal",
            ),
            (
                DockPanel::Problems,
                "Problems",
                Icon::Warning,
                "dock-problems",
            ),
            (DockPanel::Output, "Output", Icon::Outline, "dock-output"),
            (DockPanel::Debug, "Debug Console", Icon::Type, "dock-debug"),
        ] {
            let label_width = frame.paint.measure(label).0;
            let count = self.editor.problems().len();
            let show_count = panel == DockPanel::Problems && count > 0;
            let w = label_width + 37. + if show_count { 25. } else { 0. };
            if x + w >= rect.right() - 32. {
                break;
            }
            let bounds = area(x, rect.y + 2., w, frame.metrics.tab - 3.);
            let selected = panel == active;
            if selected || bounds.contains(self.pointer) {
                frame
                    .paint
                    .surface(bounds, if selected { t.raised } else { t.hover });
            }
            if selected {
                frame.paint.rect(
                    x + 5.,
                    rect.y + frame.metrics.tab - 2.,
                    w - 10.,
                    2.,
                    t.accent,
                );
            }
            frame.paint.icon(
                icon,
                x + 7.,
                rect.y + 8.,
                if selected { t.text } else { t.faint },
            );
            frame.paint.text(
                x + 28.,
                rect.y + 7.,
                label,
                if selected { t.text } else { t.muted },
            );
            if show_count {
                frame.paint.text(
                    x + 33. + label_width,
                    rect.y + 7.,
                    &count.to_string(),
                    t.warning,
                );
            }
            self.register(bounds, HitAction::Command(command));
            x += w + 3.;
        }
        self.button(
            frame,
            area(rect.right() - 29., rect.y + 3., 24., 24.),
            Icon::Close,
            HitAction::Command("dock-close"),
            false,
        );
        self.register(
            area(rect.x, rect.y - 3., rect.w, 6.),
            HitAction::Resize(Resize::Dock),
        );
        let mut body = area(
            rect.x,
            rect.y + frame.metrics.tab,
            rect.w,
            rect.h - frame.metrics.tab,
        );
        if active == DockPanel::Terminal {
            let bar = area(body.x, body.y, body.w, 24.);
            frame.paint.surface(bar, t.title);
            frame.line(bar.x, bar.bottom() - 1., bar.w);
            let mut x = bar.x + 8.;
            let task = self.editor.terminal_task_selected();
            for (label, command, selected) in [
                ("Shell", "terminal-shell", !task),
                ("Task", "terminal-task", task),
            ] {
                if command == "terminal-task" && !self.editor.terminal_task_available() {
                    continue;
                }
                let w = 17. + frame.paint.measure(label).0;
                let button = area(x, bar.y + 1., w, bar.h - 2.);
                if selected || button.contains(self.pointer) {
                    frame
                        .paint
                        .surface(button, if selected { t.selection } else { t.hover });
                }
                frame.label(
                    x + 8.,
                    bar.y + 4.,
                    w - 12.,
                    label,
                    if selected { t.accent } else { t.muted },
                );
                self.register(button, HitAction::Command(command));
                x += w + 3.;
            }
            let state = self.editor.terminal_status();
            let status = if state.is_empty() {
                "F5 Run · F7 Test · F12 Focus"
            } else {
                &state
            };
            frame.label(x + 9., bar.y + 4., bar.right() - x - 16., status, t.muted);
            body.y += bar.h;
            body.h = (body.h - bar.h).max(0.);
        }
        frame.paint.clip(body);
        let terminal_h = self.row_height.max(18.);
        let lines = ((body.h - 9.) / terminal_h).floor().max(1.) as usize;
        let cols = ((body.w - 20.) / self.cell_width).floor().max(16.) as usize;
        match active {
            DockPanel::Terminal => {
                self.editor.terminal_size(lines as u16, cols as u16);
                frame.code_font();
                if let Some(terminal) = self.editor.terminal() {
                    for row in 0..lines {
                        let y = body.y + 5. + row as f32 * terminal_h;
                        for run in terminal.runs(row as u16) {
                            let x = body.x + 10. + f32::from(run.column) * self.cell_width;
                            let (fg, bg) = t.terminal(run.foreground, run.background, run.inverse);
                            if bg != t.background {
                                frame.paint.rect(
                                    x,
                                    y,
                                    f32::from(run.width) * self.cell_width,
                                    terminal_h,
                                    bg,
                                );
                            }
                            if !run.text.is_empty() {
                                frame.paint.code(&run.text, &[], false);
                                frame.paint.draw_layout(x, y, fg);
                            }
                        }
                    }
                    if self.editor.terminal_focused()
                        && self.cursor_visible
                        && let Some((r, c)) = terminal.cursor()
                    {
                        let x = body.x + 10. + f32::from(c) * self.cell_width;
                        let y = body.y + 4. + f32::from(r) * terminal_h;
                        frame.paint.rect(
                            x.floor(),
                            y + terminal_h - 4.,
                            self.cell_width,
                            1.5,
                            t.accent,
                        );
                    }
                    self.register(body, HitAction::Terminal);
                } else {
                    frame.ui(400);
                    frame.label(
                        body.x + 12.,
                        body.y + 8.,
                        body.w - 24.,
                        "Start terminal",
                        t.accent,
                    );
                    self.register(body, HitAction::Command("show-terminal"));
                }
            }
            DockPanel::Problems => {
                frame.ui(400);
                if self.editor.problems().is_empty() {
                    frame.label(
                        body.x + 12.,
                        body.y + 8.,
                        body.w - 24.,
                        "No diagnostics reported",
                        t.faint,
                    );
                }
                for (i, item) in self.editor.problems().iter().take(lines).enumerate() {
                    let row = area(
                        body.x + 6.,
                        body.y + 3. + i as f32 * terminal_h,
                        body.w - 12.,
                        terminal_h,
                    );
                    if row.contains(self.pointer) {
                        frame.paint.surface(row, t.hover);
                    }
                    let color = if item.severity == 1 {
                        t.error
                    } else {
                        t.warning
                    };
                    frame
                        .paint
                        .icon(Icon::Warning, row.x + 4., row.y + 2., color);
                    let path = item.path.file_name().unwrap_or_default().to_string_lossy();
                    let text = format!(
                        "{path}:{}  {}",
                        item.position.line + 1,
                        item.message.lines().next().unwrap_or("")
                    );
                    frame.label(row.x + 28., row.y + 2., row.w - 36., &text, t.text);
                    self.hits.push(Hit {
                        rect: row,
                        action: HitAction::Problem(i),
                    });
                }
            }
            DockPanel::Output | DockPanel::Debug => {
                frame.small_code();
                let log = if active == DockPanel::Debug {
                    &self.editor.debug_output
                } else {
                    &self.editor.dock_output
                };
                if log.is_empty() {
                    frame.label(
                        body.x + 12.,
                        body.y + 8.,
                        body.w - 24.,
                        if active == DockPanel::Debug {
                            "No debugger output"
                        } else {
                            "No output yet"
                        },
                        t.faint,
                    );
                }
                for (i, line) in log.iter().skip(log.len().saturating_sub(lines)).enumerate() {
                    frame.label(
                        body.x + 12.,
                        body.y + 5. + i as f32 * terminal_h,
                        body.w - 24.,
                        line,
                        t.text,
                    );
                }
            }
        }
        frame.paint.pop();
    }
}
