use crate::{Edit, Editor, Rope, Selection};

struct Planned {
    edit: Edit,
    selection: Selection,
}

impl Editor {
    pub(super) fn insert_pair(&mut self, text: &str) -> bool {
        if !self.config.auto_pairs || self.language_info(self.active).id == "plaintext" {
            return false;
        }
        let doc = self.document();
        let rope = doc.rope();
        let selections = doc.selections();
        if matches!(text, ")" | "]" | "}" | "\"" | "'")
            && selections.iter().all(|selection| {
                selection.range().is_empty()
                    && character_at(rope, selection.head).is_some_and(|c| text.starts_with(c))
            })
        {
            self.motion("right", false, false);
            return true;
        }
        let close = match text {
            "(" => ")",
            "[" => "]",
            "{" => "}",
            "\"" => "\"",
            "'" => "'",
            _ => return false,
        };
        let quote = text == close;
        for selection in selections {
            let at = selection.range().start;
            if quote && selection.range().is_empty() {
                let previous = at
                    .checked_sub(1)
                    .and_then(|before| character_at(rope, rope.boundary_before_or_at(before)));
                if previous.is_some_and(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '\\')) {
                    return false;
                }
                if text == "'" && matches!(self.language_info(self.active).id, "rust" | "nix") {
                    return false;
                }
            }
            if selection.range().is_empty()
                && character_at(rope, at).is_some_and(|ch| {
                    !(ch.is_whitespace() || matches!(ch, ')' | ']' | '}' | ',' | ';' | ':' | '.'))
                })
            {
                return false;
            }
        }
        let edits = selections
            .iter()
            .map(|selection| {
                let range = selection.range();
                let inner = rope.slice(range.clone());
                let start = text.len();
                let end = start + inner.len();
                let selection = if selection.anchor <= selection.head {
                    Selection {
                        anchor: start,
                        head: end,
                    }
                } else {
                    Selection {
                        anchor: end,
                        head: start,
                    }
                };
                Planned {
                    edit: Edit {
                        range,
                        text: format!("{text}{inner}{close}"),
                    },
                    selection,
                }
            })
            .collect();
        self.commit_planned(edits)
    }

    pub(super) fn smart_newline(&mut self) {
        let doc = self.document();
        let newline = doc.newline();
        if !self.config.smart_enter {
            self.replace(newline, false, false);
            return;
        }
        let rope = doc.rope();
        let language = self.language_info(self.active);
        let width = usize::from(self.config.tab_width);
        let plans = doc
            .selections()
            .iter()
            .map(|selection| {
                let range = selection.range();
                let line = rope.line_of(range.start);
                let line_start = rope.line_start(line);
                let indent_end = rope.boundary_before_or_at(range.start.min(line_start + 512));
                let indentation = rope.slice(line_start..indent_end);
                let indentation_bytes = indentation
                    .bytes()
                    .take_while(|&b| matches!(b, b' ' | b'\t'))
                    .count();
                let indent = &indentation[..indentation_bytes];
                let prefix_start =
                    rope.boundary_before_or_at(range.start.saturating_sub(256).max(line_start));
                let prefix = rope.slice(prefix_start..range.start);
                let previous = prefix.trim_end().chars().next_back();
                let following = character_at(rope, range.end);
                let block = matches!(previous, Some('(' | '[' | '{'))
                    || (!language.indent_suffix.is_empty()
                        && prefix.trim_end().ends_with(language.indent_suffix));
                let pair = matches!(
                    (previous, following),
                    (Some('{'), Some('}')) | (Some('['), Some(']')) | (Some('('), Some(')'))
                );
                let step = if indent.ends_with('\t') {
                    "\t".into()
                } else {
                    " ".repeat(width)
                };
                let mut inserted = format!("{newline}{indent}");
                if block {
                    inserted.push_str(&step);
                }
                let caret = inserted.len();
                if pair {
                    inserted.push_str(newline);
                    inserted.push_str(indent);
                }
                Planned {
                    edit: Edit {
                        range,
                        text: inserted,
                    },
                    selection: Selection::caret(caret),
                }
            })
            .collect();
        if !self.commit_planned(plans) {
            self.replace(newline, false, false);
        }
    }

    fn commit_planned(&mut self, mut edits: Vec<Planned>) -> bool {
        edits.sort_by_key(|planned| (planned.edit.range.start, planned.edit.range.end));
        if edits.windows(2).any(|pair| {
            let a = &pair[0].edit.range;
            let b = &pair[1].edit.range;
            a.end > b.start || a.start == b.start
        }) {
            return false;
        }
        let mut removed = 0;
        let mut added = 0;
        let mut selections = Vec::with_capacity(edits.len());
        let edits = edits
            .into_iter()
            .map(|planned| {
                let start = planned.edit.range.start - removed + added;
                selections.push(Selection {
                    anchor: start + planned.selection.anchor,
                    head: start + planned.selection.head,
                });
                removed += planned.edit.range.len();
                added += planned.edit.text.len();
                planned.edit
            })
            .collect();
        if self.apply_edits(edits).is_ok_and(|applied| applied) {
            self.document_mut().set_selections(selections);
            self.reveal();
            true
        } else {
            false
        }
    }
}

fn character_at(rope: &Rope, offset: usize) -> Option<char> {
    let (text, start) = rope.chunk_at(offset);
    text.get(offset - start..)?.chars().next()
}
