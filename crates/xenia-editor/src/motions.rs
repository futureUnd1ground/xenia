use super::*;

impl Editor {
    pub fn goto_line(&mut self, line: usize) {
        let target = self
            .document()
            .rope()
            .line_start(line.min(self.document().rope().lines() - 1));
        self.document_mut()
            .set_selections(vec![Selection::caret(target)]);
        self.reveal();
    }

    pub fn motion(&mut self, motion: &str, extend: bool, word: bool) {
        let doc = self.document();
        let rope = doc.rope();
        let page = self.height.saturating_sub(2).max(1) as isize;
        let selections = doc
            .selections()
            .iter()
            .map(|selection| {
                let head = selection.head;
                let line = rope.line_of(head);
                let target = match motion {
                    "left" if !extend && !selection.range().is_empty() => selection.range().start,
                    "right" if !extend && !selection.range().is_empty() => selection.range().end,
                    "left" if word => word_left(rope, head),
                    "right" if word => word_right(rope, head),
                    "left" => rope.prev_grapheme(head),
                    "right" => rope.next_grapheme(head),
                    "up" => vertical(doc, head, -1),
                    "down" => vertical(doc, head, 1),
                    "page-up" => vertical(doc, head, -page),
                    "page-down" => vertical(doc, head, page),
                    "home" if word => 0,
                    "end" if word => rope.len(),
                    "home" => rope.line_start(line),
                    "end" => rope.line_range(line).end,
                    _ => head,
                };
                Selection {
                    anchor: if extend { selection.anchor } else { target },
                    head: target,
                }
            })
            .collect();
        self.document_mut().set_selections(selections);
        self.recovery_needed = true;
        self.reveal();
    }

    pub(super) fn add_cursor(&mut self, direction: isize) {
        let mut selections = self.document().selections().to_vec();
        let head = selections.last().unwrap().head;
        let next = vertical(self.document(), head, direction);
        selections.push(Selection::caret(next));
        self.document_mut().set_selections(selections);
        self.reveal();
    }

    pub(super) fn fold(&mut self) {
        let doc = self.document();
        let line = doc.rope().line_of(doc.selections()[0].head);
        if let Some(existing) = doc.folds().iter().find(|f| f.start == line).cloned() {
            self.document_mut().toggle_fold(existing);
            return;
        }
        let rope = doc.rope();
        let depth = indentation(rope, line, self.config.tab_width);
        let end = (line + 1..rope.lines().min(line + 20_000))
            .find(|&next| {
                !rope.line_range(next).is_empty()
                    && indentation(rope, next, self.config.tab_width) <= depth
            })
            .unwrap_or(rope.lines().min(line + 20_000));
        if !self.document_mut().toggle_fold(line..end) {
            self.status = "No indented block at this line".into();
        }
    }

    pub(super) fn find_next(&mut self) {
        if self.find.is_empty() {
            return;
        }
        self.find_request += 1;
        let tab = &self.tabs[self.active_tab()];
        self.job(Job::Find {
            request: self.find_request,
            tab: tab.id,
            revision: tab.document.revision(),
            rope: tab.document.rope().clone(),
            needle: self.find.clone(),
            from: tab.document.selections()[0].range().end,
        });
    }

    pub(super) fn helix_key(&mut self, key: &Key) -> Option<Option<Effect>> {
        if key.ctrl || key.alt {
            return None;
        }
        let select = self.vim == Vim::Visual;
        match key.name.as_str() {
            "h" => self.motion("left", select, false),
            "j" => self.motion("down", select, false),
            "k" => self.motion("up", select, false),
            "l" => self.motion("right", select, false),
            "w" => self.motion("right", true, true),
            "b" => self.motion("left", true, true),
            "x" => {
                let doc = self.document();
                let selections = doc
                    .selections()
                    .iter()
                    .map(|selection| {
                        let line = doc.rope().line_of(selection.head);
                        Selection {
                            anchor: doc.rope().line_start(line),
                            head: doc.rope().line_start(line + 1),
                        }
                    })
                    .collect();
                self.document_mut().set_selections(selections);
                self.reveal();
            }
            "d" => self.replace("", false, true),
            "y" => {
                self.vim_register = self.selected_text();
            }
            "p" => self.replace(&self.vim_register.clone(), false, false),
            "v" => {
                self.vim = if select { Vim::Normal } else { Vim::Visual };
            }
            "i" => self.vim = Vim::Insert,
            "a" => {
                self.motion("right", false, false);
                self.vim = Vim::Insert;
            }
            "u" => {
                self.command("undo");
            }
            ":" => {
                self.vim = Vim::Command;
                self.prompt(PromptKind::Vim);
            }
            "/" => self.prompt(PromptKind::Find),
            "escape" => {
                self.collapse();
                self.vim = Vim::Normal;
            }
            _ => return None,
        }
        Some(None)
    }

    pub(super) fn collapse(&mut self) {
        let selections = self
            .document()
            .selections()
            .iter()
            .map(|s| Selection::caret(s.head))
            .collect();
        self.document_mut().set_selections(selections);
    }

    pub(super) fn emacs_key(&mut self, chord: &str) -> bool {
        let motion = match chord {
            "ctrl+b" => "left",
            "ctrl+f" => "right",
            "ctrl+p" => "up",
            "ctrl+n" => "down",
            "ctrl+a" => "home",
            "ctrl+e" => "end",
            "alt+v" => "page-up",
            "ctrl+v" => "page-down",
            "alt+b" => "left",
            "alt+f" => "right",
            _ => "",
        };
        if !motion.is_empty() {
            self.motion(motion, self.emacs_mark, matches!(chord, "alt+b" | "alt+f"));
            return true;
        }
        match chord {
            "ctrl+space" => self.emacs_mark = !self.emacs_mark,
            "ctrl+d" => self.replace("", false, true),
            "ctrl+h" => self.replace("", true, false),
            "ctrl+k" => {
                self.motion("end", true, false);
                self.vim_register = self.selected_text();
                if self.vim_register.is_empty() {
                    self.motion("right", true, false);
                    self.vim_register = self.selected_text();
                }
                self.replace("", false, false);
            }
            "ctrl+w" => {
                self.vim_register = self.selected_text();
                self.replace("", false, false);
                self.emacs_mark = false;
            }
            "ctrl+y" => self.paste(&self.vim_register.clone()),
            "ctrl+/" => {
                self.command("undo");
            }
            "ctrl+g" => {
                self.collapse();
                self.emacs_mark = false;
            }
            "ctrl+r" | "ctrl+s" => self.prompt(PromptKind::Find),
            _ => return false,
        }
        true
    }
}

pub(super) fn indentation(rope: &Rope, line: usize, tab_width: u8) -> usize {
    let range = rope.line_range(line);
    let end = rope.boundary_before_or_at(range.end.min(range.start + 256));
    rope.slice(range.start..end)
        .bytes()
        .take_while(|b| matches!(b, b' ' | b'\t'))
        .map(|b| if b == b'\t' { tab_width as usize } else { 1 })
        .sum()
}

pub(super) fn vertical(doc: &Document, offset: usize, direction: isize) -> usize {
    let rope = doc.rope();
    let line = rope.line_of(offset);
    let mut target = line.saturating_add_signed(direction).min(rope.lines() - 1);
    if let Some(fold) = doc
        .folds()
        .iter()
        .find(|fold| fold.start < target && target < fold.end)
    {
        target = if direction < 0 {
            fold.start
        } else {
            fold.end.min(rope.lines() - 1)
        };
    }
    if target == line {
        return offset;
    }
    let from = rope.line_start(line);
    let range = rope.line_range(target);
    if offset - from > 8192 {
        return rope.boundary_before_or_at((range.start + offset - from).min(range.end));
    }
    use unicode_segmentation::UnicodeSegmentation;
    let column = rope.slice(from..offset).graphemes(true).count();
    let mut next = range.start;
    for _ in 0..column {
        if next >= range.end {
            break;
        }
        next = rope.next_grapheme(next);
    }
    next.min(range.end)
}

pub(super) fn class(rope: &Rope, offset: usize) -> u8 {
    let (chunk, base) = rope.chunk_at(offset);
    match chunk[offset - base..].chars().next() {
        Some(c) if c.is_alphanumeric() || c == '_' => 1,
        Some(c) if c.is_whitespace() => 0,
        _ => 2,
    }
}

pub(super) fn word_right(rope: &Rope, mut pos: usize) -> usize {
    let current = class(rope, pos);
    while pos < rope.len() && class(rope, pos) == current {
        pos = rope.next_grapheme(pos);
    }
    while pos < rope.len() && class(rope, pos) == 0 {
        pos = rope.next_grapheme(pos);
    }
    pos
}

pub(super) fn word_left(rope: &Rope, mut pos: usize) -> usize {
    if pos == 0 {
        return 0;
    }
    pos = rope.prev_grapheme(pos);
    while pos > 0 && class(rope, pos) == 0 {
        pos = rope.prev_grapheme(pos);
    }
    let current = class(rope, pos);
    while pos > 0 {
        let previous = rope.prev_grapheme(pos);
        if class(rope, previous) != current {
            break;
        }
        pos = previous;
    }
    pos
}
