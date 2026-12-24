mod theme;
use std::ops::Range;
pub use theme::Theme;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
use veyra_core::Document;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8);

pub const BASE: Color = Color(16, 20, 27);
pub const CHROME: Color = Color(22, 27, 36);
pub const SURFACE: Color = Color(30, 37, 49);
pub const EDGE: Color = Color(42, 52, 65);
pub const TEXT: Color = Color(219, 228, 238);
pub const MUTED: Color = Color(139, 158, 177);
pub const ACCENT: Color = Color(111, 226, 189);
pub const SECONDARY: Color = Color(181, 169, 249);
pub const WARNING: Color = Color(244, 191, 131);
pub const SELECTION: Color = Color(44, 71, 79);

pub struct Cell {
    pub offset: usize,
    pub end: usize,
    pub column: usize,
    pub width: usize,
    pub text: String,
}

pub struct Row {
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub cells: Vec<Cell>,
    pub folded: usize,
    pub clipped: bool,
    pub selections: Vec<Range<usize>>,
    pub cursors: Vec<usize>,
}

impl Row {
    pub fn hit(&self, column: usize) -> usize {
        self.cells
            .iter()
            .find(|cell| column < cell.column + cell.width)
            .map_or(self.end, |cell| cell.offset)
    }
}

pub fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '�' } else { c })
        .collect()
}

/// Build display cells for bounded input around the visible viewport.
pub fn rows(
    doc: &Document,
    top: usize,
    left: usize,
    height: usize,
    columns: usize,
    tab: usize,
) -> Vec<Row> {
    let rope = doc.rope();
    let mut result = Vec::with_capacity(height.min(1024));
    let mut line = top;
    let mut fold = doc.folds().partition_point(|fold| fold.end <= top);
    while line < rope.lines() && result.len() < height {
        let hidden = doc.folds().get(fold).filter(|f| f.start <= line);
        if let Some(hidden) = hidden.filter(|f| f.start < line) {
            line = hidden.end;
            fold += 1;
            continue;
        }
        let range = rope.line_range(line);
        let start = rope.boundary_before_or_at((range.start + left).min(range.end));
        let end = rope.boundary_before_or_at(
            (start + columns.saturating_mul(16).saturating_add(32)).min(range.end),
        );
        let text = rope.slice(start..end);
        let mut cells = Vec::new();
        let mut column = 0;
        let mut drawn_end = start;
        for (byte, cluster) in text.grapheme_indices(true) {
            let width = if cluster == "\t" {
                tab - column % tab
            } else {
                UnicodeWidthStr::width(cluster).max(1)
            };
            if column + width > columns {
                break;
            }
            cells.push(Cell {
                offset: start + byte,
                end: start + byte + cluster.len(),
                column,
                width,
                text: if cluster == "\t" {
                    " ".repeat(width)
                } else {
                    clean(cluster)
                },
            });
            column += width;
            drawn_end = start + byte + cluster.len();
        }
        let byte_to_column = |offset: usize| {
            cells
                .iter()
                .find(|cell| offset < cell.end)
                .map_or(column, |cell| cell.column)
        };
        let mut selections = Vec::new();
        let mut cursors = Vec::new();
        for selection in doc.selections() {
            let selection_range = selection.range();
            if selection_range.start < drawn_end && start < selection_range.end {
                selections.push(
                    byte_to_column(selection_range.start)..byte_to_column(selection_range.end),
                );
            }
            if (start..=drawn_end).contains(&selection.head) {
                cursors.push(byte_to_column(selection.head));
            }
        }
        let folded = hidden.map_or(0, |f| f.end - f.start - 1);
        result.push(Row {
            line,
            start,
            end: drawn_end,
            cells,
            folded,
            clipped: drawn_end < range.end,
            selections,
            cursors,
        });
        line += folded + 1;
        if hidden.is_some() {
            fold += 1;
        }
    }
    result
}

pub fn clip(text: &str, width: usize) -> String {
    let mut used = 0;
    clean(text)
        .graphemes(true)
        .take_while(|cluster| {
            used += UnicodeWidthStr::width(*cluster);
            used <= width
        })
        .collect()
}

pub fn syntax_color(spans: &[veyra_lsp::syntax::Span], offset: usize) -> Color {
    use veyra_lsp::syntax::Kind;
    let index = spans.partition_point(|span| span.bytes.end <= offset);
    match spans
        .get(index)
        .filter(|span| span.bytes.contains(&offset))
        .map(|span| span.kind)
    {
        Some(Kind::Comment) => MUTED,
        Some(Kind::String) => Color(170, 214, 143),
        Some(Kind::Number) => WARNING,
        Some(Kind::Keyword) => SECONDARY,
        Some(Kind::Type) => ACCENT,
        Some(Kind::Function) => WARNING,
        None => TEXT,
    }
}

impl Theme {
    pub fn syntax(self, spans: &[veyra_lsp::syntax::Span], offset: usize) -> Color {
        use veyra_lsp::syntax::Kind;
        let index = spans.partition_point(|span| span.bytes.end <= offset);
        match spans
            .get(index)
            .filter(|span| span.bytes.contains(&offset))
            .map(|span| span.kind)
        {
            Some(Kind::Comment) => self.faint,
            Some(Kind::String) => self.string,
            Some(Kind::Number | Kind::Function) => self.number,
            Some(Kind::Keyword) => self.keyword,
            Some(Kind::Type) => self.ty,
            None => self.text,
        }
    }
}
