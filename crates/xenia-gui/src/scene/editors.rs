use super::*;
use std::ops::Range;
use xenia_editor::{Mode, Vim};
use xenia_render::{FileKind, Row, line_number, rows, rows_with_selections};

pub(super) struct LineText {
    pub text: String,
    pub glyphs: Vec<(usize, usize, usize, usize)>,
}

impl LineText {
    pub fn new(row: &Row) -> Self {
        let mut text = String::new();
        let glyphs = row
            .cells
            .iter()
            .map(|cell| {
                let start = text.len();
                text.push_str(&cell.text);
                (start, cell.column, cell.offset, cell.end)
            })
            .collect();
        Self { text, glyphs }
    }

    fn byte(&self, column: usize) -> usize {
        self.glyphs
            .iter()
            .find(|item| item.1 >= column)
            .map_or(self.text.len(), |item| item.0)
    }

    pub fn offset(&self, index: usize, trailing: bool, end: usize) -> usize {
        let slot = self
            .glyphs
            .partition_point(|item| item.0 <= index)
            .saturating_sub(1);
        self.glyphs.get(slot).map_or(end, |item| {
            if trailing || index >= self.text.len() {
                item.3
            } else {
                item.2
            }
        })
    }

    fn colors(
        &self,
        row: &Row,
        frame: &Frame,
        editor: &Editor,
        pane: usize,
    ) -> Vec<(Range<usize>, Color)> {
        let t = frame.theme;
        let spans = editor.spans(pane);
        let mut colors: Vec<(Range<usize>, Color)> = Vec::new();
        let mut nesting: usize = 0;
        for (i, glyph) in self.glyphs.iter().enumerate() {
            let (_, _, offset, _) = *glyph;
            let mut color = t.syntax(spans, offset);
            if editor.config.bracket_pairs && color == t.text {
                let value = row.cells[i].text.as_str();
                let closing = matches!(value, ")" | "]" | "}");
                if closing {
                    nesting = nesting.saturating_sub(1);
                }
                if closing || matches!(value, "(" | "[" | "{") {
                    color = [t.ty, t.accent, t.number][nesting % 3];
                    if !closing {
                        nesting += 1;
                    }
                }
            }
            if color == t.text {
                continue;
            }
            let start = glyph.0;
            let end = self
                .glyphs
                .get(i + 1)
                .map_or(self.text.len(), |item| item.0);
            if let Some((range, old)) = colors.last_mut()
                && *old == color
                && range.end == start
            {
                range.end = end;
            } else {
                colors.push((start..end, color));
            }
        }
        colors
    }
}

impl App {
    fn gutter_width(&self, pane: usize) -> f32 {
        if self.editor.config.appearance.line_numbers == xenia_editor::LineNumbers::Hidden {
            return 25.;
        }
        let doc = &self.editor.tabs[self.editor.views[pane].tab].document;
        let digits = doc.rope().lines().max(1).ilog10() + 1;
        (digits as f32 * self.cell_width + 27.).ceil().max(GUTTER)
    }

    pub(super) fn editor_pane(
        &mut self,
        frame: &Frame,
        bounds: Rect,
        pane: usize,
        chrome: bool,
        font_h: f32,
    ) {
        let t = frame.theme;
        let chrome_h = if chrome {
            frame.metrics.tab + frame.metrics.breadcrumb
        } else {
            0.
        };
        let active = self.editor.active == pane;
        frame.paint.clip(bounds);
        self.register(bounds, HitAction::Pane(pane));
        if chrome {
            self.tab_strip(
                frame,
                area(bounds.x, bounds.y, bounds.w, frame.metrics.tab),
                pane,
            );
            self.crumbs(
                frame,
                area(
                    bounds.x,
                    bounds.y + frame.metrics.tab,
                    bounds.w,
                    frame.metrics.breadcrumb,
                ),
                pane,
            );
        }
        let viewport = area(bounds.x, bounds.y + chrome_h, bounds.w, bounds.h - chrome_h);
        self.code_bounds[pane] = viewport;
        frame.paint.clip(viewport);
        if self.editor.tabs[self.editor.views[pane].tab]
            .preview
            .is_some()
        {
            self.preview(frame, viewport, pane);
            frame.paint.pop();
            frame.paint.pop();
            return;
        }
        frame.code_font();
        let gutter = self.gutter_width(pane);
        let cols = ((bounds.w - gutter - 10.) / self.cell_width).max(1.) as usize;
        let visible = ((viewport.h - 7.) / self.row_height).floor().max(1.) as usize;
        if active {
            self.editor.height = visible;
            self.editor.width = cols;
        }
        let top = self.display_top[pane].floor() as usize;
        let shift = (self.display_top[pane] - top as f32) * self.row_height;
        let view = &self.editor.views[pane];
        let doc = &self.editor.tabs[view.tab].document;
        let symbols = self.editor.symbols(pane);
        let sticky = (viewport.h > 85.)
            .then(|| {
                symbols.iter().rev().find(|s| {
                    s.line < top
                        && top < s.end_line
                        && matches!(
                            s.kind,
                            xenia_lsp::syntax::SymbolKind::Type
                                | xenia_lsp::syntax::SymbolKind::Function
                        )
                })
            })
            .flatten();
        let sticky_h = sticky.map_or(0., |_| self.row_height);
        let ranges = self.editor.vim_visual_ranges(pane);
        let projection = rows_with_selections(
            doc,
            top,
            view.left,
            visible + 2,
            cols,
            usize::from(self.editor.config.tab_width),
            ranges.as_deref(),
        );
        let diagnostics = self.editor.diagnostic_lines(pane);
        let cursor_line = doc.rope().line_of(doc.selections()[0].head);
        let mut caret = None;
        let origin = bounds.x + gutter;
        for (i, row) in projection.iter().enumerate() {
            let y = viewport.y + 5. - shift + i as f32 * self.row_height + sticky_h;
            let text_y = y + (self.row_height - font_h) / 2.;
            let current = active && !row.cursors.is_empty();
            let diff = matches!(
                doc.title(),
                "Git diff"
                    | "Proposed diff"
                    | "Replace in project preview"
                    | "Disk diff"
                    | "Local history diff"
            );
            if diff && let Some(cell) = row.cells.first() {
                let (color, opacity) = match cell.text.as_str() {
                    "+" => (t.accent, 0.14),
                    "-" => (t.error, 0.14),
                    "@" => (t.ty, 0.15),
                    _ => (t.text, 0.0),
                };
                if opacity > 0.0 {
                    frame.paint.alpha_rect(
                        area(bounds.x, y, bounds.w, self.row_height),
                        color,
                        opacity,
                    );
                }
            }
            if current && self.editor.config.appearance.highlight_line {
                frame
                    .paint
                    .rect(bounds.x, y, bounds.w, self.row_height, t.line);
            }
            if let Some(number) = line_number(
                self.editor.config.appearance.line_numbers,
                row.line,
                cursor_line,
            ) {
                let number = number.to_string();
                let number_width = frame.paint.measure(&number).0;
                frame.paint.text(
                    origin - 21. - number_width,
                    text_y,
                    &number,
                    if current {
                        t.text
                    } else if diagnostics.contains(&row.line) {
                        t.warning
                    } else {
                        t.faint
                    },
                );
            }
            if row.folded > 0 {
                frame
                    .paint
                    .icon(Icon::Chevron, origin - 17., text_y, t.muted);
            }
            let shaped = LineText::new(row);
            frame.paint.code(
                &shaped.text,
                &shaped.colors(row, frame, &self.editor, pane),
                self.editor.config.appearance.ligatures,
            );
            if view.left == 0 && self.editor.config.indent_guides {
                let leading = row
                    .cells
                    .iter()
                    .take_while(|cell| cell.text.bytes().all(|b| b == b' '))
                    .map(|cell| cell.column + cell.width)
                    .last()
                    .unwrap_or(0);
                for column in (0..leading).step_by(self.editor.config.tab_width as usize) {
                    let x = origin + frame.paint.x(shaped.byte(column));
                    frame.paint.rect(x.floor(), y, 1., self.row_height, t.guide);
                }
            }
            for range in &row.selections {
                let a = frame.paint.x(shaped.byte(range.start));
                let b = frame.paint.x(shaped.byte(range.end));
                frame.paint.rect(
                    origin + a.min(b),
                    y + 1.,
                    (b - a).abs().max(2.),
                    self.row_height - 2.,
                    t.selection,
                );
            }
            if !shaped.text.is_empty() {
                frame.paint.draw_layout(origin, text_y, t.text);
            }
            let end = origin + frame.paint.x(shaped.text.len());
            if row.folded > 0 || row.clipped {
                frame.paint.text(
                    end + 8.,
                    text_y,
                    if row.folded > 0 { "…" } else { "›" },
                    t.faint,
                );
                frame
                    .paint
                    .code(&shaped.text, &[], self.editor.config.appearance.ligatures);
            }
            if diagnostics.contains(&row.line) {
                frame
                    .paint
                    .rect(bounds.x + 1., y + 3., 2., self.row_height - 6., t.warning);
            }
            if current
                && self.editor.prompt.is_none()
                && self.editor.panel_focus == PanelFocus::Editor
            {
                for &column in &row.cursors {
                    let x = origin + frame.paint.x(shaped.byte(column));
                    let primary = caret.is_none();
                    caret.get_or_insert((x, text_y));
                    let target = (x, y + 3.);
                    let (x, cursor_y) = if primary
                        && view.left == 0
                        && shift.abs() < 0.1
                        && self.preedit.is_empty()
                        && self.editor.config.appearance.smooth_caret
                        && !self.editor.config.appearance.reduced_motion
                    {
                        self.caret_drawn = true;
                        let tab = self.editor.tabs[view.tab].id;
                        let motion = self.caret_motion.get_or_insert(super::super::CaretMotion {
                            pane,
                            tab,
                            shown: target,
                            target,
                        });
                        let nearby = (motion.target.0 - target.0).abs() <= 16. * self.cell_width
                            && (motion.target.1 - target.1).abs() <= 2. * self.row_height;
                        if motion.pane != pane || motion.tab != tab || !nearby {
                            motion.pane = pane;
                            motion.tab = tab;
                            motion.shown = target;
                        }
                        motion.target = target;
                        let shown = motion.shown;
                        if shown != target && self.tick_id.get() == 0 {
                            self.repaint();
                        }
                        shown
                    } else {
                        target
                    };
                    if self.cursor_visible || self.measuring.is_some() {
                        let block = matches!(self.editor.mode, Mode::Vim | Mode::Helix)
                            && self.editor.vim != Vim::Insert;
                        if block {
                            frame.paint.alpha_rect(
                                area(x, cursor_y, self.cell_width, self.row_height - 6.),
                                t.accent,
                                0.6,
                            );
                        } else {
                            frame.paint.rect(
                                x.floor(),
                                cursor_y,
                                1.5,
                                self.row_height - 6.,
                                t.accent,
                            );
                        }
                    }
                }
            }
        }
        let empty =
            doc.path().is_none() && doc.rope().is_empty() && !doc.dirty() && !self.editor.busy();
        let sticky = sticky.map(|symbol| (symbol.line, symbol.offset));
        if let Some((x, y)) = caret {
            if !self.preedit.is_empty() {
                let width = frame.paint.measure(&self.preedit).0;
                frame.paint.rect(x, y, width + 2., font_h, t.selection);
                frame.paint.text(x, y, &self.preedit, t.text);
            }
            unsafe {
                gtk_im_context_set_cursor_location(
                    self.im,
                    &ImRect {
                        x: x as i32,
                        y: y as i32,
                        w: 1,
                        h: self.row_height as i32,
                    },
                );
            }
        }
        for (i, row) in projection.iter().enumerate() {
            let text_top = viewport.y + sticky_h;
            let y = viewport.y + 5. - shift + i as f32 * self.row_height + sticky_h;
            let hit_y = y.max(text_top);
            self.register(
                area(
                    bounds.x,
                    hit_y,
                    bounds.w,
                    (y + self.row_height).min(viewport.bottom()) - hit_y,
                ),
                HitAction::Row {
                    pane,
                    line: row.line,
                },
            );
        }
        if let Some((line, offset)) = sticky {
            let doc = &self.editor.tabs[self.editor.views[pane].tab].document;
            let range = doc.rope().line_range(line);
            let end = doc
                .rope()
                .boundary_before_or_at(range.end.min(range.start + 384));
            let signature = doc.rope().slice(range.start..end);
            let header = area(viewport.x, viewport.y, viewport.w, self.row_height);
            frame.paint.surface(header, t.panel);
            frame.line(header.x, header.bottom() - 1., header.w);
            frame.label(
                origin,
                header.y + 2.,
                header.w - gutter - 6.,
                signature.trim(),
                t.muted,
            );
            self.register(header, HitAction::Symbol { pane, offset });
        }
        if empty && viewport.h > 128. && viewport.w > 270. {
            frame.ui(600);
            frame
                .paint
                .text(origin, viewport.y + 52., "Start editing", t.text);
            frame.ui(400);
            for (i, (text, cmd)) in [
                ("Open project folder", "project-open"),
                (
                    if self.editor.mode == Mode::Vim {
                        "Open file     :e"
                    } else {
                        "Open file     Ctrl+O"
                    },
                    "open",
                ),
                ("Find project file      Ctrl+P", "files"),
            ]
            .into_iter()
            .enumerate()
            {
                let row = area(
                    origin,
                    viewport.y + 80. + i as f32 * 26.,
                    (viewport.w - gutter - 10.).min(245.),
                    25.,
                );
                if row.contains(self.pointer) {
                    frame.paint.surface(row, t.hover);
                }
                frame.label(row.x, row.y + 3., row.w, text, t.muted);
                self.register(row, HitAction::Command(cmd));
            }
        }
        frame.paint.pop();
        frame.paint.pop();
    }

    fn preview(&mut self, frame: &Frame, bounds: Rect, pane: usize) {
        use xenia_editor::{MarkdownStyle, Preview};
        let tab = &self.editor.tabs[self.editor.views[pane].tab];
        let Some(preview) = &tab.preview else {
            return;
        };
        let t = frame.theme;
        match preview {
            Preview::Image {
                width,
                height,
                rgba,
            } => {
                let w = *width as f32;
                let h = *height as f32;
                let zoom = ((bounds.w - 24.) / w)
                    .min((bounds.h - 40.) / h)
                    .clamp(0.01, 1.);
                let (w, h) = (w * zoom, h * zoom);
                if self.textures[pane].0 != tab.id {
                    unsafe {
                        let (_, previous) = self.textures[pane];
                        if !previous.is_null() {
                            g_object_unref(previous);
                        }
                        let texture_data = std::sync::Arc::into_raw(rgba.clone());
                        let bytes = g_bytes_new_with_free_func(
                            rgba.as_ptr(),
                            rgba.len(),
                            release_image,
                            texture_data.cast_mut().cast(),
                        );
                        const GDK_MEMORY_R8G8B8A8: i32 = 5;
                        let texture = gdk_memory_texture_new(
                            *width as i32,
                            *height as i32,
                            GDK_MEMORY_R8G8B8A8,
                            bytes,
                            *width as usize * 4,
                        );
                        g_bytes_unref(bytes);
                        self.textures[pane] = (tab.id, texture);
                    }
                }
                let texture = self.textures[pane].1;
                if !texture.is_null() {
                    frame.paint.texture(
                        texture,
                        area(
                            bounds.x + (bounds.w - w) / 2.,
                            bounds.y + (bounds.h - h) / 2. - 10.,
                            w,
                            h,
                        ),
                    );
                }
                frame.ui(400);
                frame.label(
                    bounds.x + 12.,
                    bounds.bottom() - 24.,
                    bounds.w - 24.,
                    &format!("{width} × {height}"),
                    t.muted,
                );
            }
            Preview::Markdown(lines) => {
                let x = bounds.x + 28.;
                let mut y = bounds.y + 20.;
                let start = self.editor.views[pane].top;
                for line in lines.iter().skip(start) {
                    if y + 18. >= bounds.bottom() {
                        break;
                    }
                    match line.style {
                        MarkdownStyle::Heading => {
                            frame.paint.font(&frame.ui, frame.ui_size + 7., 600)
                        }
                        MarkdownStyle::Code => frame.code_font(),
                        _ => frame.ui(400),
                    }
                    let color = match line.style {
                        MarkdownStyle::Quote => t.muted,
                        MarkdownStyle::Code => t.string,
                        _ => t.text,
                    };
                    if line.style == MarkdownStyle::Code {
                        frame.paint.rect(x - 4., y, bounds.w - 48., 23., t.panel);
                    }
                    frame.label(x, y, bounds.w - 55., &line.text, color);
                    y += if line.style == MarkdownStyle::Heading {
                        33.
                    } else {
                        23.
                    };
                }
            }
        }
    }

    pub(crate) fn shaped_offset(&self, pane: usize, line: usize, x: f32, bounds: Rect) -> usize {
        let view = &self.editor.views[pane];
        let doc = &self.editor.tabs[view.tab].document;
        let gutter = self.gutter_width(pane);
        let cols = ((bounds.w - gutter - 10.) / self.cell_width).max(1.) as usize;
        let projection = rows(
            doc,
            line,
            view.left,
            1,
            cols,
            self.editor.config.tab_width as usize,
        );
        let Some(row) = projection.first() else {
            return doc.rope().line_start(line);
        };
        let shaped = LineText::new(row);
        let frame = Frame::new(std::ptr::null_mut(), self.widget, &self.editor);
        frame.code_font();
        frame
            .paint
            .code(&shaped.text, &[], self.editor.config.appearance.ligatures);
        let (index, trailing) = frame.paint.index_at((x - bounds.x - gutter).max(0.));
        shaped.offset(index, trailing, row.end)
    }

    fn tab_strip(&mut self, frame: &Frame, rect: Rect, pane: usize) {
        let t = frame.theme;
        frame.paint.surface(rect, t.title);
        frame.line(rect.x, rect.bottom() - 1., rect.w);
        frame.ui(400);
        let limit_x = rect.right() - 30.;
        let mut x = rect.x;
        let tabs: Vec<_> = self.editor.pane_tabs(pane).collect();
        let active = self.editor.views[pane].tab;
        let max = ((rect.w - 30.) / 98.).floor().max(1.) as usize;
        let start = tabs
            .iter()
            .position(|&i| i == active)
            .unwrap_or(0)
            .saturating_sub(max - 1);
        for &index in tabs.iter().skip(start) {
            if limit_x - x < 42. {
                break;
            }
            let tab = &self.editor.tabs[index];
            let title = tab.document.title();
            let is_current = index == active;
            let w = (frame.paint.measure(title).0 + 55.)
                .clamp(86., 156.)
                .min(limit_x - x);
            let row = area(x, rect.y, w, rect.h - 1.);
            if is_current || row.contains(self.pointer) {
                frame
                    .paint
                    .surface(row, if is_current { t.background } else { t.hover });
            }
            if is_current {
                frame.paint.rect(
                    x,
                    rect.y,
                    w,
                    2.,
                    if pane == self.editor.active {
                        t.accent
                    } else {
                        t.faint
                    },
                );
                frame.paint.rect(x, rect.bottom() - 1., w, 1., t.background);
            }
            frame.vertical(row.right() - 1., row.y + 4., row.h - 7.);
            let fallback = if is_current { t.text } else { t.faint };
            let (icon, color) = if tab.pinned {
                (Icon::Pin, fallback)
            } else {
                crate::icons::file_icon(
                    FileKind::from_path(tab.document.path()),
                    self.editor.config.appearance.file_icons,
                    t,
                    fallback,
                )
            };
            frame
                .paint
                .icon(icon, x + 7., rect.y + (rect.h - 16.) / 2., color);
            frame.label(
                x + 28.,
                rect.y + 7.,
                w - 53.,
                title,
                if is_current { t.text } else { t.muted },
            );
            self.hits.push(Hit {
                rect: row,
                action: HitAction::Tab { pane, index },
            });
            let tool = area(row.right() - 24., row.y + 5., 21., 21.);
            if (tab.document.dirty()
                || self.editor.disk_state(index) != xenia_editor::DiskState::Current)
                && !tool.contains(self.pointer)
            {
                frame
                    .paint
                    .rect(tool.x + 8., tool.y + 8., 5., 5., t.warning);
            } else if !tab.pinned && (row.contains(self.pointer) || is_current) {
                self.button(
                    frame,
                    tool,
                    Icon::Close,
                    HitAction::CloseTab { pane, index },
                    false,
                );
            }
            x += w;
        }
        self.button(
            frame,
            area(limit_x + 2., rect.y + 4., 25., 24.),
            Icon::Plus,
            HitAction::New(pane),
            false,
        );
    }

    fn crumbs(&mut self, frame: &Frame, rect: Rect, pane: usize) {
        let t = frame.theme;
        frame.paint.surface(rect, t.background);
        frame.line(rect.x, rect.bottom() - 1., rect.w);
        frame.ui(400);
        let mut parts = self.editor.breadcrumbs(pane);
        let caret_line = self.editor.tabs[self.editor.views[pane].tab]
            .document
            .rope()
            .line_of(
                self.editor.tabs[self.editor.views[pane].tab]
                    .document
                    .selections()[0]
                    .head,
            );
        if let Some(symbol) = self
            .editor
            .symbols(pane)
            .iter()
            .rev()
            .find(|s| s.line <= caret_line && caret_line <= s.end_line && s.end_line > s.line)
        {
            parts.push(symbol.name.clone());
        }
        let mut x = rect.x + 13.;
        for (index, part) in parts.iter().enumerate() {
            if x + 38. >= rect.right() {
                break;
            }
            if index > 0 {
                frame
                    .paint
                    .icon(Icon::Chevron, x - 1., rect.y + 5., t.faint);
                x += 17.;
            }
            let width = frame
                .paint
                .measure(part)
                .0
                .min((rect.right() - x - 12.).max(1.));
            frame.label(
                x,
                rect.y + 4.,
                width + 1.,
                part,
                if index + 1 == parts.len() {
                    t.text
                } else {
                    t.muted
                },
            );
            x += width + 3.;
        }
        self.register(rect, HitAction::Command("files"));
    }
}

unsafe extern "C" fn release_image(data: Ptr) {
    unsafe {
        drop(std::sync::Arc::from_raw(data.cast::<Vec<u8>>()));
    }
}
