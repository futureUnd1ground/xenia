use std::{io, ops::Range};
use tree_sitter::{
    InputEdit, Language, Parser as TsParser, Point, Query, QueryCursor, StreamingIterator, Tree,
};
use xenia_core::{Change, Rope};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Comment,
    String,
    Number,
    Keyword,
    Type,
    Function,
}

#[derive(Clone)]
pub struct Span {
    pub bytes: Range<usize>,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind {
    Type,
    Function,
    Field,
    Import,
    Module,
}

#[derive(Clone)]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
    pub offset: usize,
    pub line: usize,
    pub end_line: usize,
    pub depth: usize,
}

pub struct Parser {
    parser: TsParser,
    tree: Option<Tree>,
    old: Rope,
    highlight: Option<Query>,
}

impl Parser {
    pub fn new(language: &str) -> Option<Self> {
        let (language, query): (Language, &str) = match language {
            "rust" => (
                tree_sitter_rust::LANGUAGE.into(),
                tree_sitter_rust::HIGHLIGHTS_QUERY,
            ),
            "python" => (
                tree_sitter_python::LANGUAGE.into(),
                tree_sitter_python::HIGHLIGHTS_QUERY,
            ),
            "javascript" | "javascriptreact" => (
                tree_sitter_javascript::LANGUAGE.into(),
                tree_sitter_javascript::HIGHLIGHT_QUERY,
            ),
            "c" => (
                tree_sitter_c::LANGUAGE.into(),
                tree_sitter_c::HIGHLIGHT_QUERY,
            ),
            "lua" => (
                tree_sitter_lua::LANGUAGE.into(),
                tree_sitter_lua::HIGHLIGHTS_QUERY,
            ),
            "cpp" => (
                tree_sitter_cpp::LANGUAGE.into(),
                tree_sitter_cpp::HIGHLIGHT_QUERY,
            ),
            "typescript" => (
                tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                tree_sitter_typescript::HIGHLIGHTS_QUERY,
            ),
            "typescriptreact" => (
                tree_sitter_typescript::LANGUAGE_TSX.into(),
                tree_sitter_typescript::HIGHLIGHTS_QUERY,
            ),
            "html" => (
                tree_sitter_html::LANGUAGE.into(),
                tree_sitter_html::HIGHLIGHTS_QUERY,
            ),
            "css" => (
                tree_sitter_css::LANGUAGE.into(),
                tree_sitter_css::HIGHLIGHTS_QUERY,
            ),
            "scss" => (
                tree_sitter_scss::language(),
                tree_sitter_scss::HIGHLIGHTS_QUERY,
            ),
            "go" => (
                tree_sitter_go::LANGUAGE.into(),
                tree_sitter_go::HIGHLIGHTS_QUERY,
            ),
            "java" => (
                tree_sitter_java::LANGUAGE.into(),
                tree_sitter_java::HIGHLIGHTS_QUERY,
            ),
            "kotlin" => (
                tree_sitter_kotlin_ng::LANGUAGE.into(),
                "(line_comment) @comment (block_comment) @comment (string_literal) @string",
            ),
            "csharp" => (
                tree_sitter_c_sharp::LANGUAGE.into(),
                tree_sitter_c_sharp::HIGHLIGHTS_QUERY,
            ),
            "ruby" => (
                tree_sitter_ruby::LANGUAGE.into(),
                tree_sitter_ruby::HIGHLIGHTS_QUERY,
            ),
            "php" => (
                tree_sitter_php::LANGUAGE_PHP.into(),
                tree_sitter_php::HIGHLIGHTS_QUERY,
            ),
            "swift" => (
                tree_sitter_swift::LANGUAGE.into(),
                tree_sitter_swift::HIGHLIGHTS_QUERY,
            ),
            "dart" => (
                tree_sitter_dart_orchard::LANGUAGE.into(),
                tree_sitter_dart_orchard::HIGHLIGHTS_QUERY,
            ),
            "zig" => (
                tree_sitter_zig::LANGUAGE.into(),
                tree_sitter_zig::HIGHLIGHTS_QUERY,
            ),
            "nix" => (
                tree_sitter_nix::LANGUAGE.into(),
                tree_sitter_nix::HIGHLIGHTS_QUERY,
            ),
            "shellscript" => (
                tree_sitter_bash::LANGUAGE.into(),
                tree_sitter_bash::HIGHLIGHT_QUERY,
            ),
            "powershell" => (
                tree_sitter_powershell::LANGUAGE.into(),
                tree_sitter_powershell::HIGHLIGHTS_QUERY,
            ),
            "sql" => (
                tree_sitter_sequel::LANGUAGE.into(),
                tree_sitter_sequel::HIGHLIGHTS_QUERY,
            ),
            "json" | "jsonc" => (
                tree_sitter_json::LANGUAGE.into(),
                tree_sitter_json::HIGHLIGHTS_QUERY,
            ),
            "yaml" => (
                tree_sitter_yaml::LANGUAGE.into(),
                tree_sitter_yaml::HIGHLIGHTS_QUERY,
            ),
            "toml" => (
                tree_sitter_toml_ng::LANGUAGE.into(),
                tree_sitter_toml_ng::HIGHLIGHTS_QUERY,
            ),
            "xml" => (
                tree_sitter_xml::LANGUAGE_XML.into(),
                tree_sitter_xml::XML_HIGHLIGHT_QUERY,
            ),
            "markdown" => (
                tree_sitter_md::LANGUAGE.into(),
                tree_sitter_md::HIGHLIGHT_QUERY_BLOCK,
            ),
            "dockerfile" => (
                tree_sitter_containerfile::LANGUAGE.into(),
                tree_sitter_containerfile::HIGHLIGHTS_QUERY,
            ),
            "cmake" => (
                tree_sitter_cmake::LANGUAGE.into(),
                tree_sitter_cmake::HIGHLIGHTS_QUERY,
            ),
            _ => return None,
        };
        let mut parser = TsParser::new();
        parser.set_language(&language).ok()?;
        Some(Self {
            parser,
            tree: None,
            old: Rope::default(),
            highlight: Query::new(&language, query).ok(),
        })
    }

    pub fn parse(&mut self, rope: Rope, change: Option<Change>) -> io::Result<()> {
        if rope.len() > u32::MAX as usize {
            return Err(io::Error::other("Tree-sitter byte limit exceeded"));
        }
        if let Some(tree) = self.tree.as_mut()
            && let Some(change) = change
        {
            tree.edit(&InputEdit {
                start_byte: change.old.start,
                old_end_byte: change.old.end,
                new_end_byte: change.new_end,
                start_position: point(&self.old, change.old.start),
                old_end_position: point(&self.old, change.old.end),
                new_end_position: point(&rope, change.new_end),
            });
        } else {
            self.tree = None;
        }
        let tree = self.parser.parse_with_options(
            &mut |offset, _| {
                if offset >= rope.len() {
                    return &[][..];
                }
                let (chunk, base) = rope.chunk_at(offset);
                &chunk.as_bytes()[offset - base..]
            },
            self.tree.as_ref(),
            None,
        );
        self.tree = tree;
        self.old = rope;
        self.tree
            .as_ref()
            .map(|_| ())
            .ok_or_else(|| io::Error::other("Tree-sitter did not produce a tree"))
    }

    pub fn spans(&self, range: Range<usize>) -> Vec<Span> {
        let Some(tree) = &self.tree else {
            return vec![];
        };
        if let Some(query) = &self.highlight {
            let spans = self.query_spans(query, tree, range.clone());
            if !spans.is_empty() {
                return spans;
            }
        }
        let mut spans = Vec::new();
        let mut work = vec![tree.root_node()];
        while let Some(node) = work.pop() {
            let bytes = node.byte_range();
            if range.end <= bytes.start || bytes.end <= range.start {
                continue;
            }
            let name = node.kind();
            let children = node.child_count() as u32;
            let kind = if name.contains("comment") {
                Some(Kind::Comment)
            } else if name.contains("string") || name == "char_literal" {
                Some(Kind::String)
            } else if matches!(
                name,
                "number_literal" | "integer_literal" | "float_literal" | "number" | "integer"
            ) {
                Some(Kind::Number)
            } else if matches!(name, "type_identifier" | "primitive_type") {
                Some(Kind::Type)
            } else if name == "identifier"
                && node.parent().is_some_and(|parent| {
                    symbol_kind(parent.kind()) == Some(SymbolKind::Function)
                        && parent.child_by_field_name("name") == Some(node)
                })
            {
                Some(Kind::Function)
            } else if KEYWORDS.binary_search(&name).is_ok() {
                Some(Kind::Keyword)
            } else {
                None
            };
            if let Some(kind) = kind {
                spans.push(Span { bytes, kind });
                if spans.len() >= 16_384 {
                    break;
                }
            } else {
                let mut lo = 0;
                let mut hi = children;
                while lo < hi {
                    let mid = lo + (hi - lo) / 2;
                    if node.child(mid).is_some_and(|c| c.end_byte() <= range.start) {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                let mut last = lo;
                while last < children
                    && node.child(last).is_some_and(|c| c.start_byte() < range.end)
                {
                    last += 1;
                    if last - lo >= 32_768 {
                        break;
                    }
                }
                work.extend((lo..last).rev().filter_map(|i| node.child(i)));
            }
        }
        spans
    }

    fn query_spans(&self, query: &Query, tree: &Tree, range: Range<usize>) -> Vec<Span> {
        use std::{cmp::Reverse, collections::BTreeSet};
        let mut cursor = QueryCursor::new();
        cursor.set_byte_range(range.clone()).set_match_limit(2048);
        let mut captures =
            cursor.captures(query, tree.root_node(), |node: tree_sitter::Node<'_>| {
                let bytes = node.byte_range();
                let end = self
                    .old
                    .boundary_before_or_at(bytes.end.min(bytes.start + 8192));
                std::iter::once(self.old.slice(bytes.start..end).into_bytes())
            });
        let mut spans = Vec::new();
        let mut events = Vec::new();
        while let Some((matched, index)) = captures.next() {
            if spans.len() >= 16_384 {
                break;
            }
            let capture = matched.captures[*index];
            let capture_name = query.capture_names()[capture.index as usize];
            let Some(kind) = capture_kind(capture_name) else {
                continue;
            };
            let bytes =
                capture.node.start_byte().max(range.start)..capture.node.end_byte().min(range.end);
            if bytes.is_empty() {
                continue;
            }
            let tag = spans.len();
            events.push((bytes.start, true, tag));
            events.push((bytes.end, false, tag));
            spans.push(Span { bytes, kind });
        }
        events.sort_unstable();
        let mut active: BTreeSet<(usize, Reverse<usize>)> = BTreeSet::new();
        let mut result: Vec<Span> = Vec::new();
        let mut before = range.start;
        for (offset, start, tag) in events {
            if before < offset
                && let Some(&(_, Reverse(winner))) = active.first()
            {
                let kind = spans[winner].kind;
                if let Some(previous) = result.last_mut()
                    && previous.kind == kind
                    && previous.bytes.end == before
                {
                    previous.bytes.end = offset;
                } else {
                    result.push(Span {
                        bytes: before..offset,
                        kind,
                    });
                }
            }
            let key = (spans[tag].bytes.len(), Reverse(tag));
            if start {
                active.insert(key);
            } else {
                active.remove(&key);
            }
            before = offset;
        }
        result
    }

    pub fn symbols(&self) -> Vec<Symbol> {
        let Some(tree) = &self.tree else {
            return vec![];
        };
        let mut result = Vec::new();
        let mut stack = vec![(tree.root_node(), 0)];
        let mut visited = 0;
        while let Some((node, depth)) = stack.pop() {
            visited += 1;
            if visited > 100_000 || result.len() >= 512 {
                break;
            }
            let mut child_depth = depth;
            if let Some(kind) = symbol_kind(node.kind()) {
                let name = node
                    .child_by_field_name("name")
                    .or_else(|| {
                        if node.kind() == "use_declaration" {
                            node.child_by_field_name("argument")
                        } else {
                            None
                        }
                    })
                    .or_else(|| node.child_by_field_name("type"))
                    .or_else(|| node.child_by_field_name("declarator"));
                let name = name
                    .map(|n| n.byte_range())
                    .unwrap_or_else(|| node.byte_range());
                let end = self
                    .old
                    .boundary_before_or_at(name.end.min(name.start + 148));
                let label = self
                    .old
                    .slice(name.start..end)
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                if !label.is_empty() {
                    let label = if node.kind() == "impl_item" {
                        format!("impl {label}")
                    } else {
                        label
                    };
                    result.push(Symbol {
                        name: label,
                        kind,
                        offset: name.start,
                        line: node.start_position().row,
                        end_line: node.end_position().row,
                        depth,
                    });
                    child_depth += 1;
                }
            }
            if matches!(
                node.kind(),
                "string"
                    | "string_literal"
                    | "comment"
                    | "block_comment"
                    | "line_comment"
                    | "use_declaration"
                    | "import_statement"
                    | "import_from_statement"
            ) {
                continue;
            }
            let mut cursor = node.walk();
            let children = node
                .named_children(&mut cursor)
                .take(16_384)
                .collect::<Vec<_>>();
            stack.extend(children.into_iter().rev().map(|child| (child, child_depth)));
        }
        result
    }
}

fn capture_kind(name: &str) -> Option<Kind> {
    let group = name.split('.').next().unwrap_or(name);
    Some(match group {
        "comment" => Kind::Comment,
        "string" | "character" | "text" if !name.contains("literal") || group == "string" => {
            Kind::String
        }
        "number" | "float" | "boolean" | "constant" => Kind::Number,
        "keyword" | "conditional" | "repeat" | "include" | "exception" | "operator" => {
            Kind::Keyword
        }
        "type" | "constructor" | "tag" | "attribute" | "namespace" | "markup" => Kind::Type,
        "function" | "method" => Kind::Function,
        _ => return None,
    })
}

fn symbol_kind(value: &str) -> Option<SymbolKind> {
    Some(match value {
        "function_item"
        | "function_definition"
        | "function_declaration"
        | "function_signature_item"
        | "method_definition"
        | "method_declaration"
        | "local_function" => SymbolKind::Function,
        "struct_item"
        | "enum_item"
        | "trait_item"
        | "type_item"
        | "impl_item"
        | "class_definition"
        | "class_declaration"
        | "interface_declaration"
        | "struct_specifier"
        | "enum_specifier"
        | "type_declaration"
        | "module_item" => SymbolKind::Type,
        "field_declaration"
        | "field_definition"
        | "public_field_definition"
        | "const_item"
        | "static_item" => SymbolKind::Field,
        "use_declaration" | "import_statement" | "import_from_statement" | "import_declaration" => {
            SymbolKind::Import
        }
        "mod_item" | "namespace_definition" | "namespace_declaration" => SymbolKind::Module,
        _ => return None,
    })
}

fn point(rope: &Rope, offset: usize) -> Point {
    let line = rope.line_of(offset);
    Point {
        row: line,
        column: offset - rope.line_start(line),
    }
}

const KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "case", "class", "const", "continue", "def", "do", "else",
    "enum", "extern", "false", "fn", "for", "from", "if", "impl", "import", "in", "let", "local",
    "loop", "match", "mod", "mut", "nil", "null", "pub", "return", "self", "static", "struct",
    "switch", "trait", "true", "type", "use", "while", "yield",
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_registered_grammars_load() {
        for language in crate::languages::LANGUAGES {
            let mut parser =
                Parser::new(language.id).unwrap_or_else(|| panic!("missing {}", language.id));
            parser.parse(Rope::default(), None).unwrap();
        }
    }

    #[test]
    fn updates_parse_after_inserting_lines_and_utf8() {
        let before = Rope::from("fn main() { let x = 1; }");
        let text = "\n// 🦀\n";
        let after = before.replace(11..11, text).unwrap();
        let mut parser = Parser::new("rust").unwrap();
        parser.parse(before, None).unwrap();
        parser
            .parse(
                after.clone(),
                Some(Change {
                    old: 11..11,
                    new_end: 11 + text.len(),
                }),
            )
            .unwrap();
        let spans = parser.spans(0..after.len());
        assert!(
            spans
                .iter()
                .any(|s| s.kind == Kind::Comment && after.slice(s.bytes.clone()) == "// 🦀")
        );
        assert!(spans.iter().any(|s| s.kind == Kind::Number));
    }
}
