mod theme;
use std::ops::Range;
pub use theme::Theme;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
use xenia_core::Document;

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
    rows_with_selections(doc, top, left, height, columns, tab, None)
}

pub fn rows_with_selections(
    doc: &Document,
    top: usize,
    left: usize,
    height: usize,
    columns: usize,
    tab: usize,
    ranges: Option<&[Range<usize>]>,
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
        let to_columns = |range: Range<usize>| {
            (range.start < drawn_end && start < range.end)
                .then(|| byte_to_column(range.start)..byte_to_column(range.end))
        };
        let selections = if let Some(ranges) = ranges {
            ranges.iter().cloned().filter_map(to_columns).collect()
        } else {
            doc.selections()
                .iter()
                .filter_map(|s| to_columns(s.range()))
                .collect()
        };
        let cursors = doc
            .selections()
            .iter()
            .filter(|s| (start..=drawn_end).contains(&s.head))
            .map(|s| byte_to_column(s.head))
            .collect();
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

pub fn syntax_color(spans: &[xenia_lsp::syntax::Span], offset: usize) -> Color {
    use xenia_lsp::syntax::Kind;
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
    pub fn syntax(self, spans: &[xenia_lsp::syntax::Span], offset: usize) -> Color {
        use xenia_lsp::syntax::Kind;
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Code,
    Text,
    Config,
    Image,
    Other,
}

impl FileKind {
    pub fn from_path(path: Option<&std::path::Path>) -> Self {
        let Some(path) = path else { return Self::Other };
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if matches!(
            name.as_str(),
            "dockerfile" | "makefile" | "cmakelists.txt" | ".gitignore" | ".editorconfig"
        ) {
            return Self::Config;
        }
        match name.rsplit_once('.').map(|(_, ext)| ext) {
            Some(
                "rs" | "py" | "c" | "h" | "cpp" | "cc" | "hpp" | "go" | "js" | "ts" | "tsx" | "jsx"
                | "java" | "kt" | "cs" | "lua" | "rb" | "php" | "swift" | "dart" | "zig" | "nix"
                | "sh" | "bash" | "zsh" | "ps1" | "sql" | "html" | "css" | "scss",
            ) => Self::Code,
            Some(
                "json" | "jsonc" | "toml" | "yaml" | "yml" | "xml" | "ini" | "conf" | "lock"
                | "env",
            ) => Self::Config,
            Some("md" | "markdown" | "txt" | "rst" | "adoc" | "log") => Self::Text,
            Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "ico" | "bmp" | "avif") => {
                Self::Image
            }
            _ => Self::Other,
        }
    }
}

impl Theme {
    pub fn file_color(
        self,
        kind: FileKind,
        style: xenia_config::FileIcons,
        fallback: Color,
    ) -> Color {
        if style != xenia_config::FileIcons::Colored {
            return fallback;
        }
        match kind {
            FileKind::Code => self.ty,
            FileKind::Text => self.string,
            FileKind::Config => self.number,
            FileKind::Image => self.keyword,
            FileKind::Other => fallback,
        }
    }
}

pub fn line_number(
    style: xenia_config::LineNumbers,
    row: usize,
    active_row: usize,
) -> Option<usize> {
    use xenia_config::LineNumbers;
    match style {
        LineNumbers::Hidden => None,
        LineNumbers::Relative if row != active_row => Some(row.abs_diff(active_row)),
        _ => Some(row + 1),
    }
}
