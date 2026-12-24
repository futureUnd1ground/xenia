use super::*;
use crate::motions::{class, vertical, word_left, word_right};
use std::ops::Range;

const MAX_COUNT: usize = 10_000;

#[derive(Clone, Copy)]
enum Change {
    Motion(char, char, usize, Option<char>),
    Object(char, char, bool, usize),
    Line(char, usize),
    Delete(usize),
}

#[derive(Clone, Default)]
struct Register {
    text: String,
    linewise: bool,
}

#[derive(Default)]
pub(super) struct Modal {
    operator: Option<(char, usize)>,
    prefix: Option<char>,
    count: usize,
    since: Option<Instant>,
    find: Option<(char, char)>,
    register: Option<char>,
    registers: HashMap<char, Register>,
    last_change: Option<Change>,
    marks: HashMap<(u64, char), usize>,
    block: Option<(usize, usize)>,
    hint_shown: bool,
    ex_history: Vec<String>,
    ex_cursor: Option<usize>,
    ex_draft: String,
    macro_record: Option<(char, Vec<Input>)>,
    macros: HashMap<char, Vec<Input>>,
    last_macro: Option<char>,
    tutor: Option<Tutor>,
    jumplist: Positions,
    changelist: HashMap<u64, Positions>,
    search_direction: Option<(bool, bool)>,
}

#[derive(Default)]
struct Positions {
    entries: Vec<usize>,
    cursor: usize,
}

impl Positions {
    fn push(&mut self, offset: usize) {
        if self.entries.get(self.cursor) == Some(&offset) {
            return;
        }
        self.entries.truncate(self.cursor + 1);
        self.entries.push(offset);
        if self.entries.len() > 100 {
            self.entries.remove(0);
        }
        self.cursor = self.entries.len() - 1;
    }

    fn step(&mut self, back: bool) -> Option<usize> {
        let cursor = if back {
            self.cursor.checked_sub(1)?
        } else {
            self.cursor + 1
        };
        let offset = *self.entries.get(cursor)?;
        self.cursor = cursor;
        Some(offset)
    }
}

impl Modal {
    pub(super) fn cancel(&mut self) {
        self.operator = None;
        self.prefix = None;
        self.count = 0;
        self.register = None;
        self.since = None;
        self.hint_shown = false;
    }

    pub(super) fn reset_history_cursor(&mut self) {
        self.ex_cursor = None;
        self.ex_draft.clear();
    }

    fn count(&mut self) -> usize {
        std::mem::take(&mut self.count).max(1)
    }
}

impl Editor {
    pub(super) fn vim_key(&mut self, key: &Key) -> Option<Option<Effect>> {
        if key.name == "escape" {
            if matches!(self.vim, Vim::Insert | Vim::Replace) {
                self.vim_leave_insert();
            } else {
                self.collapse();
            }
            self.modal.cancel();
            self.modal.block = None;
            self.vim = Vim::Normal;
            return Some(None);
        }
        if matches!(self.vim, Vim::Insert | Vim::Replace) || key.alt {
            return None;
        }
        if key.ctrl {
            match key.name.as_str() {
                "d" | "u" => {
                    let distance = self.height.div_ceil(2).max(1);
                    self.vim_motion(if key.name == "d" { 'j' } else { 'k' }, distance, None);
                }
                "v" => self.vim_enter_visual(Vim::VisualBlock),
                "o" => self.vim_jump(true),
                "i" | "tab" => self.vim_jump(false),
                _ => return None,
            }
            return Some(None);
        }
        let name = match key.name.as_str() {
            "left" => Some('h'),
            "right" => Some('l'),
            "down" => Some('j'),
            "up" => Some('k'),
            "home" => Some('0'),
            "end" => Some('$'),
            _ => {
                let mut chars = key.name.chars();
                chars.next().filter(|_| chars.next().is_none())
            }
        };
        let ch = name.map(|ch| {
            if key.shift {
                ch.to_ascii_uppercase()
            } else {
                ch
            }
        })?;
        let visual = self.vim_visual();
        if let Some(prefix) = self.modal.prefix.take() {
            if prefix == '@' {
                let count = self.modal.count();
                self.modal.since = None;
                return Some(self.vim_replay_macro(ch, count));
            }
            self.vim_continue(prefix, ch);
            return Some(None);
        }
        if let Some(digit) = ch.to_digit(10)
            && (digit > 0 || self.modal.count > 0)
        {
            self.modal.count = (self.modal.count * 10 + digit as usize).min(MAX_COUNT);
            return Some(None);
        }
        let had_count = self.modal.count > 0;
        let count = self.modal.count();
        if let Some((operator, before)) = self.modal.operator {
            let count = (before * count).min(MAX_COUNT);
            match ch {
                'i' | 'a' | 'f' | 'F' | 't' | 'T' | 'g' => {
                    self.modal.operator = Some((operator, count));
                    self.vim_prefix(ch);
                }
                _ if ch == operator => self.vim_change(Change::Line(operator, count)),
                ';' => {
                    if let Some((motion, target)) = self.modal.find {
                        self.vim_change(Change::Motion(operator, motion, count, Some(target)));
                    } else {
                        self.vim_cancel_pending();
                    }
                }
                'h' | 'j' | 'k' | 'l' | 'w' | 'W' | 'b' | 'B' | 'e' | 'E' | '0' | '$' | '^'
                | '%' | 'G' => {
                    self.vim_change(Change::Motion(
                        operator,
                        ch,
                        if ch == 'G' && !had_count && before == 1 {
                            0
                        } else {
                            count
                        },
                        None,
                    ));
                }
                _ => self.vim_unknown(ch),
            }
            return Some(None);
        }
        match ch {
            'd' | 'c' | 'y' | 'x' if visual => {
                self.vim_apply_visual(if ch == 'x' { 'd' } else { ch })
            }
            'd' | 'c' | 'y' => {
                self.vim = Vim::OperatorPending;
                self.modal.operator = Some((ch, count));
                self.modal.since = Some(Instant::now());
            }
            'q' if self.modal.macro_record.is_some() => {
                let (name, inputs) = self.modal.macro_record.take().unwrap();
                self.status = format!("Recorded @{} ({} inputs)", name, inputs.len());
                self.modal.macros.insert(name, inputs);
            }
            'g' | 'z' | 'f' | 'F' | 't' | 'T' | 'r' | '"' | 'm' | '\'' | '`' | 'q' | '@' => {
                self.modal.count = if had_count { count } else { 0 };
                self.vim_prefix(ch);
            }
            'i' | 'a' if visual => {
                self.modal.count = count;
                self.vim_prefix(ch);
            }
            'h' | 'j' | 'k' | 'l' | 'w' | 'W' | 'b' | 'B' | 'e' | 'E' | '0' | '$' | '^' | '%'
            | 'G' => {
                self.vim_motion(ch, if ch == 'G' && !had_count { 0 } else { count }, None);
            }
            ';' | ',' => {
                if let Some((motion, target)) = self.modal.find {
                    let motion = if ch == ',' {
                        match motion {
                            'f' => 'F',
                            'F' => 'f',
                            't' => 'T',
                            _ => 't',
                        }
                    } else {
                        motion
                    };
                    self.vim_motion(motion, count, Some(target));
                }
            }
            'i' | 'a' | 'I' | 'A' | 'o' | 'O' => self.vim_enter_insert(ch),
            'R' if !visual => self.vim = Vim::Replace,
            'v' => self.vim_enter_visual(Vim::Visual),
            'V' => self.vim_enter_visual(Vim::VisualLine),
            'x' => self.vim_change(Change::Delete(count)),
            'p' | 'P' => self.vim_put(ch == 'P', count),
            'u' => {
                for _ in 0..count {
                    self.command("undo");
                }
            }
            '.' => {
                if let Some(change) = self.modal.last_change {
                    self.vim_change(change);
                }
            }
            ':' => {
                self.vim = Vim::Command;
                self.prompt(PromptKind::Vim);
            }
            '/' | '?' => {
                self.modal.search_direction = Some((ch == '/', false));
                self.prompt(PromptKind::VimSearch);
            }
            'n' | 'N' => {
                if let Some((forward, whole)) = self.modal.search_direction {
                    self.vim_search(if ch == 'n' { forward } else { !forward }, whole);
                } else {
                    self.find_next();
                }
            }
            '*' | '#' => self.vim_search_word(ch == '*'),
            _ => return None,
        }
        Some(None)
    }

    fn vim_prefix(&mut self, prefix: char) {
        self.modal.prefix = Some(prefix);
        self.modal.since = Some(Instant::now());
        self.modal.hint_shown = false;
    }

    fn vim_continue(&mut self, prefix: char, ch: char) {
        let had_count = self.modal.count > 0;
        let count = self.modal.count();
        self.modal.since = None;
        match (prefix, ch) {
            ('q', name) if name.is_ascii_lowercase() && !self.replaying && !self.vim_visual() => {
                self.modal.macro_record = Some((name, Vec::new()));
                self.status = format!("Recording @{name}. Press q in Normal mode to stop.");
            }
            ('g', 'g') => {
                if let Some((operator, count)) = self.modal.operator {
                    self.vim_change(Change::Motion(operator, 'g', count, None));
                } else {
                    self.vim_motion('g', if had_count { count } else { 1 }, None);
                }
            }
            ('g', ';' | ',') if self.modal.operator.is_none() => {
                let tab = self.tabs[self.active_tab()].id;
                if let Some(offset) = self
                    .modal
                    .changelist
                    .entry(tab)
                    .or_default()
                    .step(ch == ';')
                {
                    self.vim_jump_to(offset);
                }
            }
            ('g', 't') if self.modal.operator.is_none() => {
                self.command("next-tab");
            }
            ('i' | 'a', ch) => {
                let around = prefix == 'a';
                if let Some((operator, count)) = self.modal.operator {
                    self.vim_change(Change::Object(operator, ch, around, count));
                } else if self.vim_visual() {
                    let doc = self.document();
                    let selections = doc
                        .selections()
                        .iter()
                        .map(|s| {
                            object(doc.rope(), s.head, ch, around, count).map_or(*s, |r| {
                                Selection {
                                    anchor: r.start,
                                    head: doc.rope().prev_grapheme(r.end),
                                }
                            })
                        })
                        .collect();
                    self.document_mut().set_selections(selections);
                    self.vim = Vim::Visual;
                    self.reveal();
                }
            }
            ('f' | 'F' | 't' | 'T', target) => {
                self.modal.find = Some((prefix, target));
                if let Some((operator, count)) = self.modal.operator {
                    self.vim_change(Change::Motion(operator, prefix, count, Some(target)));
                } else {
                    self.vim_motion(prefix, count, Some(target));
                }
            }
            ('z', 'z' | 't' | 'b') => {
                let line = self
                    .document()
                    .rope()
                    .line_of(self.document().selections()[0].head);
                let height = self.height.saturating_sub(1);
                let offset = match ch {
                    'z' => height / 2,
                    'b' => height,
                    _ => 0,
                };
                self.views[self.active].top = line.saturating_sub(offset);
            }
            ('z', 'a') => self.fold(),
            ('z', 'R') => {
                let folds = self.document().folds().to_vec();
                for fold in folds {
                    self.document_mut().toggle_fold(fold);
                }
            }
            ('z', 'M') => self.vim_fold_all(),
            ('r', ch) if !self.vim_visual() => self.vim_overwrite(&ch.to_string(), count, false),
            ('"', ch) if ch.is_ascii_alphabetic() || matches!(ch, '"' | '0' | '_' | '-') => {
                self.modal.register = Some(ch);
            }
            ('m', ch) if ch.is_ascii_lowercase() => {
                let tab = self.tabs[self.active_tab()].id;
                self.modal
                    .marks
                    .insert((tab, ch), self.document().selections()[0].head);
            }
            ('\'' | '`', ch) => {
                let tab = self.tabs[self.active_tab()].id;
                if let Some(&offset) = self.modal.marks.get(&(tab, ch)) {
                    let rope = self.document().rope();
                    let offset = rope.boundary_before_or_at(offset.min(rope.len()));
                    let offset = if prefix == '\'' {
                        first_nonblank(rope, rope.line_of(offset))
                    } else {
                        offset
                    };
                    self.remember_vim_jump(offset);
                    self.vim_jump_to(offset);
                } else {
                    self.status = format!("Mark {ch} is unset");
                }
            }
            _ => self.vim_unknown(ch),
        }
    }

    fn vim_unknown(&mut self, key: char) {
        self.vim_cancel_pending();
        self.status = format!("Unsupported Vim continuation: {key}");
    }

    fn vim_cancel_pending(&mut self) {
        self.modal.cancel();
        if self.vim == Vim::OperatorPending {
            self.vim = Vim::Normal;
        }
    }

    fn vim_motion(&mut self, motion: char, count: usize, target: Option<char>) {
        if self.vim == Vim::VisualBlock {
            let doc = self.document();
            if let Some((anchor, head)) = self.modal.block
                && let Some(next) = motion_target(doc, head, motion, count, target)
            {
                self.vim_block(anchor, next);
            }
            return;
        }
        let doc = self.document();
        let visual = self.vim_visual();
        let selections: Vec<_> = doc
            .selections()
            .iter()
            .map(|s| {
                motion_target(doc, s.head, motion, count, target).map_or(*s, |head| Selection {
                    anchor: if visual { s.anchor } else { head },
                    head,
                })
            })
            .collect();
        if matches!(motion, 'g' | 'G' | '%')
            && let Some(target) = selections.first()
        {
            self.remember_vim_jump(target.head);
        }
        self.document_mut().set_selections(selections);
        self.recovery_needed = true;
        self.reveal();
    }

    fn vim_enter_insert(&mut self, ch: char) {
        self.collapse();
        match ch {
            'a' => {
                let doc = self.document();
                let rope = doc.rope();
                let selections = doc
                    .selections()
                    .iter()
                    .map(|s| {
                        let end = rope.line_range(rope.line_of(s.head)).end;
                        Selection::caret(rope.next_grapheme(s.head).min(end))
                    })
                    .collect();
                self.document_mut().set_selections(selections);
            }
            'A' | 'o' => self.motion("end", false, false),
            'I' | 'O' => self.vim_motion(if ch == 'I' { '^' } else { '0' }, 1, None),
            _ => {}
        }
        if matches!(ch, 'o' | 'O') {
            self.replace("\n", false, false);
            if ch == 'O' {
                self.motion("left", false, false);
            }
        }
        self.vim = Vim::Insert;
    }

    fn vim_leave_insert(&mut self) {
        let rope = self.document().rope();
        let selections = self
            .document()
            .selections()
            .iter()
            .map(|s| {
                let start = rope.line_start(rope.line_of(s.head));
                Selection::caret(rope.prev_grapheme(s.head).max(start))
            })
            .collect();
        self.document_mut().set_selections(selections);
        self.reveal();
    }

    fn vim_enter_visual(&mut self, mode: Vim) {
        if self.vim == mode {
            let head = self.modal.block.take().map(|(_, head)| head);
            self.vim = Vim::Normal;
            if let Some(head) = head {
                self.document_mut()
                    .set_selections(vec![Selection::caret(head)]);
            } else {
                self.collapse();
            }
        } else {
            self.vim = mode;
            if mode == Vim::VisualBlock {
                let head = self.document().selections()[0].head;
                self.vim_block(head, head);
            } else if let Some((anchor, head)) = self.modal.block.take() {
                self.document_mut()
                    .set_selections(vec![Selection { anchor, head }]);
            }
        }
    }

    fn vim_block(&mut self, anchor: usize, head: usize) {
        let rope = self.document().rope();
        let first = rope.line_of(anchor);
        let last = rope.line_of(head);
        let a = grapheme_column(rope, first, anchor);
        let b = grapheme_column(rope, last, head);
        let selections = (first.min(last)..=first.max(last))
            .map(|line| Selection {
                anchor: at_column(rope, line, a.min(b)),
                head: at_column(rope, line, a.max(b) + 1),
            })
            .collect();
        self.modal.block = Some((anchor, head));
        self.document_mut().set_selections(selections);
        self.reveal();
    }

    pub fn vim_visual_ranges(&self, pane: usize) -> Option<Vec<Range<usize>>> {
        if self.mode != Mode::Vim || pane != self.active || !self.vim_visual() {
            return None;
        }
        Some(self.current_vim_visual_ranges())
    }

    fn current_vim_visual_ranges(&self) -> Vec<Range<usize>> {
        let rope = self.document().rope();
        self.document()
            .selections()
            .iter()
            .map(|s| {
                let mut range = s.range();
                if self.vim == Vim::VisualLine {
                    range = lines(rope, rope.line_of(range.start), rope.line_of(range.end));
                } else if self.vim != Vim::VisualBlock {
                    let eol = rope.line_range(rope.line_of(range.end)).end;
                    range.end = rope.next_grapheme(range.end).min(eol);
                }
                range
            })
            .collect()
    }

    fn vim_apply_visual(&mut self, op: char) {
        let linewise = self.vim == Vim::VisualLine;
        let ranges = self.vim_visual_ranges(self.active).unwrap_or_default();
        self.modal.block = None;
        self.vim = Vim::Normal;
        self.vim_operate(op, ranges, linewise);
    }

    fn vim_change(&mut self, change: Change) {
        let reg = self.modal.register;
        self.vim_cancel_pending();
        self.modal.register = reg;
        let doc = self.document();
        let rope = doc.rope();
        let (op, linewise) = match change {
            Change::Motion(op, motion, _, _) => (op, matches!(motion, 'j' | 'k' | 'g' | 'G')),
            Change::Object(op, _, _, _) => (op, false),
            Change::Line(op, _) => (op, true),
            Change::Delete(_) => ('d', false),
        };
        let ranges = doc
            .selections()
            .iter()
            .filter_map(|s| {
                let head = s.head;
                let line = rope.line_of(head);
                let eol = rope.line_range(line).end;
                match change {
                    Change::Line(_, count) => Some(lines(rope, line, line + count - 1)),
                    Change::Object(_, ch, around, count) => object(rope, head, ch, around, count),
                    Change::Delete(count) => Some(head..advance(rope, head, count).min(eol)),
                    Change::Motion(_, motion, count, target) => {
                        let end = motion_target(doc, head, motion, count, target)?;
                        if linewise {
                            let dest = rope.line_of(end);
                            return Some(lines(rope, line.min(dest), line.max(dest)));
                        }
                        if op == 'c'
                            && matches!(motion, 'w' | 'W')
                            && head < eol
                            && class(rope, head) != 0
                        {
                            let word = word_object(rope, head, false, count, motion == 'W')?;
                            return Some(head..word.end);
                        }
                        let mut range = head.min(end)..head.max(end);
                        if matches!(motion, '$' | 'e' | 'E' | '%' | 'f' | 'F' | 't' | 'T') {
                            range.end = rope.next_grapheme(range.end);
                        }
                        if matches!(motion, 'w' | 'W') && count == 1 && end > eol {
                            range.end = eol;
                        }
                        Some(range)
                    }
                }
            })
            .collect();
        if self.vim_operate(op, ranges, linewise) && op != 'y' {
            self.modal.last_change = Some(change);
        }
    }

    fn vim_operate(&mut self, op: char, mut ranges: Vec<Range<usize>>, linewise: bool) -> bool {
        ranges.retain(|range| !range.is_empty());
        ranges.sort_unstable_by_key(|range| (range.start, range.end));
        let ranges = ranges
            .into_iter()
            .fold(Vec::<Range<usize>>::new(), |mut merged, range| {
                if let Some(last) = merged.last_mut().filter(|last| range.start < last.end) {
                    last.end = last.end.max(range.end);
                } else {
                    merged.push(range);
                }
                merged
            });
        if ranges.is_empty() {
            self.modal.register = None;
            return false;
        }
        let mut text = ranges
            .iter()
            .map(|range| self.document().rope().slice(range.clone()))
            .collect::<Vec<_>>()
            .join("\n");
        if linewise && !text.ends_with('\n') {
            text.push_str(self.document().newline());
        }
        let register = Register { text, linewise };
        let chosen = self.modal.register.take();
        if chosen != Some('_') {
            if op == 'y' && chosen.is_none() {
                self.modal.registers.insert('0', register.clone());
            }
            if let Some(name) = chosen.filter(|&name| name != '"') {
                let lower = name.to_ascii_lowercase();
                if name.is_ascii_uppercase()
                    && let Some(previous) = self.modal.registers.get_mut(&lower)
                {
                    previous.text.push_str(&register.text);
                    previous.linewise |= register.linewise;
                } else {
                    self.modal.registers.insert(lower, register.clone());
                }
            }
            self.modal.registers.insert('"', register);
        }
        if op == 'y' {
            self.document_mut()
                .set_selections(ranges.iter().map(|r| Selection::caret(r.start)).collect());
            self.reveal();
            return true;
        }
        let newline = self.document().newline();
        let rope = self.document().rope();
        let edits = ranges
            .into_iter()
            .map(|mut range| {
                let mut text = String::new();
                if linewise && op == 'c' && range.end < rope.len() {
                    text.push_str(newline);
                } else if linewise
                    && op == 'd'
                    && range.end == rope.len()
                    && range.start > 0
                    && !rope
                        .slice(rope.prev_grapheme(rope.len())..rope.len())
                        .ends_with('\n')
                {
                    range.start = rope.prev_grapheme(range.start);
                }
                Edit { range, text }
            })
            .collect();
        let result = self.apply_edits(edits);
        match result {
            Ok(true) if op == 'c' => {
                if linewise {
                    self.motion("left", false, false);
                }
                self.vim = Vim::Insert;
            }
            Err(ref error) => self.status = error.to_string(),
            _ => {}
        }
        result.unwrap_or(false)
    }

    fn vim_put(&mut self, before: bool, count: usize) {
        let name = self
            .modal
            .register
            .take()
            .unwrap_or('"')
            .to_ascii_lowercase();
        let Some(register) = self.modal.registers.get(&name) else {
            return;
        };
        if register.text.len().saturating_mul(count) > 16 * 1024 * 1024 {
            self.status = "Vim register insertion exceeds 16 MiB".into();
            return;
        }
        let text = register.text.repeat(count);
        let rope = self.document().rope();
        let newline = self.document().newline();
        let edits = self
            .document()
            .selections()
            .iter()
            .map(|s| {
                let line = rope.line_of(s.head);
                let mut text = text.clone();
                let at = if before && register.linewise {
                    rope.line_start(line)
                } else if register.linewise {
                    let at = rope.line_start(line + 1);
                    if at == rope.len() && !rope.slice(rope.prev_grapheme(at)..at).ends_with('\n') {
                        text = format!("{newline}{}", text.trim_end_matches(newline));
                    }
                    at
                } else if before {
                    s.head
                } else {
                    rope.next_grapheme(s.head).min(rope.line_range(line).end)
                };
                Edit {
                    range: at..at,
                    text,
                }
            })
            .collect();
        if let Err(error) = self.apply_edits(edits) {
            self.status = error.to_string();
        }
        self.vim = Vim::Normal;
    }

    pub(super) fn vim_replace_text(&mut self, text: &str) {
        use unicode_segmentation::UnicodeSegmentation;
        self.vim_overwrite(text, text.graphemes(true).count(), true);
    }

    fn vim_overwrite(&mut self, text: &str, count: usize, insert_remainder: bool) {
        let rope = self.document().rope();
        let edits = self
            .document()
            .selections()
            .iter()
            .filter_map(|s| {
                let eol = rope.line_range(rope.line_of(s.head)).end;
                let end = advance(rope, s.head, count);
                if !insert_remainder && end.saturating_sub(s.head) == 0 {
                    return None;
                }
                if !insert_remainder && end > eol {
                    return None;
                }
                Some(Edit {
                    range: s.head..end.min(eol),
                    text: if insert_remainder {
                        text.into()
                    } else {
                        text.repeat(count)
                    },
                })
            })
            .collect();
        if let Err(error) = self.apply_edits(edits) {
            self.status = error.to_string();
        }
    }

    fn vim_search_word(&mut self, forward: bool) {
        let doc = self.document();
        let rope = doc.rope();
        let head = doc.selections()[0].head;
        if let Some(range) = object(rope, head, 'w', false, 1) {
            self.find = rope.slice(range);
            self.modal.search_direction = Some((forward, true));
            self.vim_search(forward, true);
        }
    }

    fn vim_search(&mut self, forward: bool, whole_word: bool) {
        // Keep interactive scans bounded; workspace search runs on a worker.
        let doc = self.document();
        let rope = doc.rope();
        if rope.len() > 2 * 1024 * 1024 {
            self.status = "Use workspace search for files larger than 2 MiB".into();
            return;
        }
        let head = doc.selections()[0].head;
        let text = rope.slice(0..rope.len());
        let matches = text
            .match_indices(&self.find)
            .map(|(at, _)| at)
            .filter(|&at| {
                if !whole_word {
                    return true;
                }
                let end = at + self.find.len();
                (at == 0 || class(rope, rope.prev_grapheme(at)) != 1)
                    && (end == rope.len() || class(rope, end) != 1)
            });
        let mut ordered = matches.collect::<Vec<_>>();
        if !forward {
            ordered.reverse();
        }
        let offset = ordered
            .iter()
            .copied()
            .find(|&at| if forward { at > head } else { at < head })
            .or_else(|| ordered.first().copied());
        if let Some(offset) = offset {
            self.remember_vim_jump(offset);
            self.vim_jump_to(offset);
        } else {
            self.status = format!("No match for {}", self.find);
        }
    }

    fn vim_fold_all(&mut self) {
        let rope = self.document().rope();
        if rope.lines() > 50_000 {
            self.status = "Fold all is limited to 50,000 lines".into();
            return;
        }
        let mut ranges = Vec::new();
        let mut stack = Vec::new();
        for line in 0..rope.lines() {
            let depth = crate::motions::indentation(rope, line, self.config.tab_width);
            while stack.last().is_some_and(|&(_, previous)| previous >= depth) {
                let (start, _) = stack.pop().unwrap();
                if start + 1 < line {
                    ranges.push(start..line);
                }
            }
            stack.push((line, depth));
        }
        for (start, _) in stack {
            if start + 1 < rope.lines() {
                ranges.push(start..rope.lines());
            }
        }
        for range in ranges {
            if !self.document().folds().contains(&range) {
                self.document_mut().toggle_fold(range);
            }
        }
    }
}

fn lines(rope: &Rope, first: usize, last: usize) -> Range<usize> {
    rope.line_start(first)..rope.line_start(last.saturating_add(1))
}

fn first_nonblank(rope: &Rope, line: usize) -> usize {
    let range = rope.line_range(line);
    let mut at = range.start;
    while at < range.end && class(rope, at) == 0 {
        at = rope.next_grapheme(at);
    }
    at
}

fn advance(rope: &Rope, mut head: usize, count: usize) -> usize {
    for _ in 0..count {
        if head == rope.len() {
            break;
        }
        head = rope.next_grapheme(head);
    }
    head
}

fn grapheme_column(rope: &Rope, line: usize, at: usize) -> usize {
    use unicode_segmentation::UnicodeSegmentation;
    rope.slice(rope.line_start(line)..at)
        .graphemes(true)
        .count()
}

fn at_column(rope: &Rope, line: usize, col: usize) -> usize {
    let range = rope.line_range(line);
    let mut at = range.start;
    for _ in 0..col {
        if at >= range.end {
            break;
        }
        at = rope.next_grapheme(at);
    }
    at
}

fn normal_column(rope: &Rope, at: usize) -> usize {
    let range = rope.line_range(rope.line_of(at));
    if at == range.end && at > range.start {
        rope.prev_grapheme(at)
    } else {
        at
    }
}

fn motion_target(
    doc: &Document,
    head: usize,
    motion: char,
    count: usize,
    target: Option<char>,
) -> Option<usize> {
    let rope = doc.rope();
    let line = rope.line_of(head);
    let range = rope.line_range(line);
    let last = rope.lines() - 1;
    let mut at = head;
    match motion {
        'h' => {
            for _ in 0..count {
                at = rope.prev_grapheme(at).max(range.start);
            }
        }
        'l' => at = normal_column(rope, advance(rope, head, count).min(range.end)),
        'j' | 'k' => {
            at = normal_column(
                rope,
                vertical(
                    doc,
                    head,
                    count as isize * if motion == 'j' { 1 } else { -1 },
                ),
            )
        }
        'w' | 'W' | 'b' | 'B' => {
            for _ in 0..count {
                let next = match motion {
                    'w' => word_right(rope, at),
                    'b' => word_left(rope, at),
                    'W' => big_word(rope, at, true),
                    _ => big_word(rope, at, false),
                };
                if at == next {
                    break;
                }
                at = next;
            }
        }
        'e' | 'E' => at = word_end(rope, at, count, motion == 'E'),
        '0' => at = range.start,
        '^' => at = normal_column(rope, first_nonblank(rope, line)),
        '$' => {
            at = normal_column(
                rope,
                rope.line_range(line.saturating_add(count - 1).min(last))
                    .end,
            )
        }
        'g' | 'G' => {
            at = normal_column(
                rope,
                first_nonblank(
                    rope,
                    if count == 0 {
                        last
                    } else {
                        (count - 1).min(last)
                    },
                ),
            )
        }
        'f' | 'F' | 't' | 'T' => {
            let target = target?;
            let current = rope.slice(range.clone());
            let forward = matches!(motion, 'f' | 't');
            let relative = head - range.start;
            let found = if forward {
                current
                    .char_indices()
                    .filter(|&(offset, ch)| offset > relative && ch == target)
                    .nth(count - 1)
            } else {
                current
                    .char_indices()
                    .rev()
                    .filter(|&(offset, ch)| offset < relative && ch == target)
                    .nth(count - 1)
            }?;
            at = range.start + found.0;
            at = rope.boundary_before_or_at(at);
            if motion == 't' {
                at = rope.prev_grapheme(at);
            }
            if motion == 'T' {
                at = rope.next_grapheme(at);
            }
        }
        '%' => return matching_bracket(rope, head),
        _ => return None,
    }
    Some(at)
}

fn word_class(rope: &Rope, head: usize, big: bool) -> u8 {
    let value = class(rope, head);
    if big { u8::from(value != 0) } else { value }
}

fn big_word(rope: &Rope, mut at: usize, forward: bool) -> usize {
    if forward {
        while at < rope.len() && class(rope, at) != 0 {
            at = rope.next_grapheme(at);
        }
        while at < rope.len() && class(rope, at) == 0 {
            at = rope.next_grapheme(at);
        }
    } else {
        at = rope.prev_grapheme(at);
        while at > 0 && class(rope, at) == 0 {
            at = rope.prev_grapheme(at);
        }
        while at > 0 && class(rope, rope.prev_grapheme(at)) != 0 {
            at = rope.prev_grapheme(at);
        }
    }
    at
}

fn word_end(rope: &Rope, mut at: usize, count: usize, big: bool) -> usize {
    for _ in 0..count {
        if at >= rope.len() {
            break;
        }
        let next = rope.next_grapheme(at);
        if next < rope.len()
            && (word_class(rope, at, big) == 0
                || word_class(rope, at, big) != word_class(rope, next, big))
        {
            at = next;
        }
        while at < rope.len() && word_class(rope, at, big) == 0 {
            at = rope.next_grapheme(at);
        }
        let kind = word_class(rope, at, big);
        while at < rope.len() {
            let next = rope.next_grapheme(at);
            if next == rope.len() || word_class(rope, next, big) != kind {
                break;
            }
            at = next;
        }
    }
    at
}

fn char_at(rope: &Rope, at: usize) -> Option<char> {
    let (chunk, base) = rope.chunk_at(at);
    chunk[at - base..].chars().next()
}

fn delimiters(key: char) -> Option<(char, char)> {
    match key {
        '(' | ')' | 'b' => Some(('(', ')')),
        '[' | ']' => Some(('[', ']')),
        '{' | '}' | 'B' => Some(('{', '}')),
        '<' | '>' => Some(('<', '>')),
        '"' | '\'' | '`' => Some((key, key)),
        _ => None,
    }
}

fn matching_bracket(rope: &Rope, mut at: usize) -> Option<usize> {
    let end = rope.line_range(rope.line_of(at)).end;
    while at < end {
        let ch = char_at(rope, at)?;
        if let Some((open, close)) = delimiters(ch).filter(|(l, r)| l != r && *l != '<') {
            let forward = ch == open;
            let mut depth = 1;
            for _ in 0..100_000 {
                let next = if forward {
                    rope.next_grapheme(at)
                } else {
                    rope.prev_grapheme(at)
                };
                if next == at {
                    return None;
                }
                at = next;
                let ch = char_at(rope, at)?;
                if ch == if forward { open } else { close } {
                    depth += 1;
                }
                if ch == if forward { close } else { open } {
                    depth -= 1;
                    if depth == 0 {
                        return Some(at);
                    }
                }
            }
            return None;
        }
        at = rope.next_grapheme(at);
    }
    None
}

fn object(rope: &Rope, head: usize, key: char, around: bool, count: usize) -> Option<Range<usize>> {
    if matches!(key, 'w' | 'W') {
        return word_object(rope, head, around, count, key == 'W');
    }
    let (open, close) = delimiters(key)?;
    if open == close {
        let line = rope.line_range(rope.line_of(head));
        let text = rope.slice(line.clone());
        let mut escaping = false;
        let mut start = None;
        for (relative, ch) in text.char_indices() {
            if escaping {
                escaping = false;
                continue;
            }
            if ch == '\\' {
                escaping = true;
                continue;
            }
            if ch != open {
                continue;
            }
            let at = line.start + relative;
            if let Some(previous) = start.take() {
                if at >= head {
                    return Some(if around {
                        let end = skip_horizontal(rope, at + 1, line.end);
                        if end == at + 1 {
                            let mut left = previous;
                            while left > line.start {
                                let next = rope.prev_grapheme(left);
                                if skip_horizontal(rope, next, line.end) == next {
                                    break;
                                }
                                left = next;
                            }
                            left..end
                        } else {
                            previous..end
                        }
                    } else {
                        previous + 1..at
                    });
                }
            } else {
                start = Some(at);
            }
        }
        return None;
    }
    let left = rope.boundary_before_or_at(head.saturating_sub(128 * 1024));
    let right = rope.boundary_before_or_at(head.saturating_add(128 * 1024).min(rope.len()));
    let mut stack = Vec::new();
    let mut matches = Vec::new();
    for (offset, ch) in rope.slice(left..right).char_indices() {
        let at = left + offset;
        if ch == open {
            stack.push(at);
        }
        if ch == close
            && let Some(start) = stack.pop()
            && start <= head
            && head <= at
        {
            matches.push(if around { start..at + 1 } else { start + 1..at });
        }
    }
    matches.into_iter().nth(count - 1)
}

fn skip_horizontal(rope: &Rope, mut at: usize, end: usize) -> usize {
    while at < end && matches!(char_at(rope, at), Some(' ' | '\t')) {
        at = rope.next_grapheme(at);
    }
    at
}

fn word_object(
    rope: &Rope,
    head: usize,
    around: bool,
    count: usize,
    big: bool,
) -> Option<Range<usize>> {
    if head >= rope.len() {
        return None;
    }
    let line = rope.line_range(rope.line_of(head));
    if head >= line.end {
        return None;
    }
    let kind = word_class(rope, head, big);
    let mut start = head;
    let mut end = head;
    while start > line.start {
        let previous = rope.prev_grapheme(start);
        if word_class(rope, previous, big) != kind {
            break;
        }
        start = previous;
    }
    while end < line.end && word_class(rope, end, big) == kind {
        end = rope.next_grapheme(end);
    }
    for _ in 1..count {
        let next = skip_horizontal(rope, end, line.end);
        if next >= line.end {
            break;
        }
        end = next;
        let kind = word_class(rope, end, big);
        while end < line.end && word_class(rope, end, big) == kind {
            end = rope.next_grapheme(end);
        }
    }
    if around {
        if kind == 0 {
            if end < line.end {
                let following = word_class(rope, end, big);
                while end < line.end && word_class(rope, end, big) == following {
                    end = rope.next_grapheme(end);
                }
            }
        } else {
            let next = skip_horizontal(rope, end, line.end);
            if next == end {
                while start > line.start {
                    let previous = rope.prev_grapheme(start);
                    if !matches!(char_at(rope, previous), Some(' ' | '\t')) {
                        break;
                    }
                    start = previous;
                }
            } else {
                end = next;
            }
        }
    }
    Some(start..end)
}

type Hint = (&'static str, &'static str, &'static str);
const OBJECTS: &[Hint] = &[
    ("w", "word", "слово"),
    ("W", "WORD", "слово с пунктуацией"),
    ("\"", "double quotes", "двойные кавычки"),
    ("'", "single quotes", "одинарные кавычки"),
    ("`", "backticks", "обратные кавычки"),
    ("(", "parentheses", "круглые скобки"),
    ("[", "brackets", "квадратные скобки"),
    ("{", "braces", "фигурные скобки"),
    ("<", "angle brackets", "угловые скобки"),
];
const G_HINTS: &[Hint] = &[
    ("g", "Go to first line", "Первая строка"),
    ("t", "Next tab", "Следующая вкладка"),
    (";", "Older change position", "Предыдущее изменение"),
    (",", "Newer change position", "Следующее изменение"),
];
const Z_HINTS: &[Hint] = &[
    ("z", "Center cursor line", "Строка по центру"),
    ("t", "Scroll cursor line to top", "Строка сверху"),
    ("b", "Scroll cursor line to bottom", "Строка снизу"),
    ("a", "Toggle fold", "Переключить свёртку"),
    ("R", "Open all folds", "Раскрыть все свёртки"),
    ("M", "Fold indented blocks", "Свернуть блоки по отступам"),
];
const OP_MOTIONS: &[Hint] = &[
    ("w", "To next word", "До следующего слова"),
    ("b", "To previous word", "До предыдущего слова"),
    ("e", "To end of word", "До конца слова"),
    ("i", "Inside text object", "Внутри текстового объекта"),
    ("a", "Around text object", "Вокруг текстового объекта"),
    ("$", "To end of line", "До конца строки"),
    ("^", "To first nonblank", "До первого непробельного символа"),
    ("G", "To end of buffer", "До конца буфера"),
    ("g", "Start g motion", "Начать движение g"),
    ("f", "Find character", "Найти символ"),
    ("%", "Matching bracket", "Парная скобка"),
];
const COMMON_KEYS: &[Hint] = &[
    ("h j k l", "Move left/down/up/right", "Движение"),
    ("w b e", "Word motions", "Движение по словам"),
    ("0 ^ $", "Line boundaries", "Границы строки"),
    ("G", "Last line", "Последняя строка"),
    (
        "f F t T ; ,",
        "Find or repeat character motion",
        "Поиск символа",
    ),
    ("* #", "Find word under cursor", "Поиск слова под курсором"),
    ("Ctrl+d / Ctrl+u", "Move half a page", "Половина экрана"),
    (
        "v V Ctrl+v",
        "Character / line / block selection",
        "Символы / строки / блок",
    ),
    ("R", "Replace mode", "Режим замены"),
    ("i a I A o O", "Enter Insert mode", "Режим вставки"),
    ("x", "Delete character", "Удалить символ"),
    ("p P", "Put register contents", "Вставить из регистра"),
    (
        "m / ' / `",
        "Set or jump to local mark",
        "Поставить метку или перейти",
    ),
    (
        "q{a} / @{a} / @@",
        "Record or play a named macro",
        "Записать или запустить макрос",
    ),
    (
        ".",
        "Repeat the last supported change",
        "Повторить поддерживаемое изменение",
    ),
    (
        "/ n",
        "Text search, next result",
        "Поиск текста и следующий результат",
    ),
];

impl Editor {
    pub(super) fn vim_find(&mut self, text: &str) {
        if let Some((forward, _)) = self.modal.search_direction {
            self.find = text.into();
            self.vim_search(forward, false);
        }
    }

    fn remember_vim_jump(&mut self, target: usize) {
        let doc = self.document();
        let head = doc.selections()[0].head;
        if target != head {
            self.modal.jumplist.push(head);
            self.modal.jumplist.push(target);
        }
    }

    fn vim_jump(&mut self, back: bool) {
        if let Some(offset) = self.modal.jumplist.step(back) {
            self.vim_jump_to(offset);
        }
    }

    fn vim_jump_to(&mut self, offset: usize) {
        let rope = self.document().rope();
        let offset = rope.boundary_before_or_at(offset.min(rope.len()));
        self.document_mut()
            .set_selections(vec![Selection::caret(offset)]);
        self.reveal();
    }

    pub(super) fn vim_tab_changed(&mut self) {
        self.modal.cancel();
        self.modal.jumplist = Positions::default();
        self.modal.block = None;
        if matches!(
            self.vim,
            Vim::OperatorPending | Vim::VisualBlock | Vim::VisualLine
        ) {
            self.vim = Vim::Normal;
        }
    }

    pub(super) fn vim_note_edit(&mut self) {
        if self.mode != Mode::Vim {
            return;
        }
        let tab = &self.tabs[self.active_tab()];
        self.modal
            .changelist
            .entry(tab.id)
            .or_default()
            .push(tab.document.selections()[0].head);
    }

    pub fn vim_literal_key(&self) -> bool {
        self.mode == Mode::Vim && matches!(self.modal.prefix, Some('f' | 'F' | 't' | 'T' | 'r'))
    }

    pub fn vim_pending_keys(&self) -> String {
        if self.mode != Mode::Vim || self.prompt.is_some() {
            return String::new();
        }
        let mut keys = String::new();
        if let Some((op, count)) = self.modal.operator {
            if count > 1 {
                keys.push_str(&count.to_string());
            }
            keys.push(op);
        }
        if self.modal.count > 0 {
            keys.push_str(&self.modal.count.to_string());
        }
        if let Some(prefix) = self.modal.prefix {
            keys.push(prefix);
        }
        if keys.is_empty()
            && let Some(sequence) = self.binding_pending()
        {
            return sequence;
        }
        keys
    }

    pub(super) fn vim_hint_update(&mut self, now: Instant) -> bool {
        let delay = Duration::from_millis(self.config.vim_hint_delay_ms.min(5000));
        let ready = self.config.vim_hints
            && self.mode == Mode::Vim
            && (self
                .modal
                .since
                .is_some_and(|start| now.saturating_duration_since(start) >= delay)
                || self.binding_hint_ready(now, delay));
        let changed = self.modal.hint_shown != ready;
        self.modal.hint_shown = ready;
        changed
    }

    pub fn vim_hints(&self) -> Vec<(String, &'static str)> {
        if !self.config.vim_hints
            || self.mode != Mode::Vim
            || self.prompt.is_some()
            || self.panel_focus != PanelFocus::Editor
        {
            return Vec::new();
        }
        let russian = self.config.vim_hints_russian;
        if !self.modal.hint_shown {
            return Vec::new();
        }
        let mut hints = self.binding_continuations();
        let rows = match self.modal.prefix {
            Some('i' | 'a') => OBJECTS,
            Some('g') if self.modal.operator.is_some() => &G_HINTS[..1],
            Some('g') => G_HINTS,
            Some('z') => Z_HINTS,
            Some(_) => &[],
            None if self.modal.operator.is_some() => OP_MOTIONS,
            None => &[],
        };
        if let (None, Some((op, _))) = (self.modal.prefix, self.modal.operator) {
            let label = match (op, russian) {
                ('d', false) => "Delete line",
                ('d', true) => "Удалить строку",
                ('c', false) => "Change line",
                ('c', true) => "Изменить строку",
                (_, false) => "Yank line",
                (_, true) => "Скопировать строку",
            };
            hints.push((op.to_string(), label));
        }
        hints.extend(
            rows.iter()
                .map(|(key, en, ru)| ((*key).into(), if russian { *ru } else { *en })),
        );
        hints
    }

    pub(super) fn vim_help_results(&self, query: &str, limit: usize) -> Vec<(String, String)> {
        let query = query.trim().to_lowercase();
        let ru = self.config.vim_hints_russian;
        COMMON_KEYS
            .iter()
            .chain(OP_MOTIONS)
            .map(|(key, en, russian)| ((*key).into(), if ru { *russian } else { *en }))
            .chain(
                G_HINTS
                    .iter()
                    .map(|(key, en, russian)| (format!("g{key}"), if ru { *russian } else { *en })),
            )
            .chain(
                Z_HINTS
                    .iter()
                    .map(|(key, en, russian)| (format!("z{key}"), if ru { *russian } else { *en })),
            )
            .chain(['d', 'c', 'y'].into_iter().flat_map(|op| {
                ['i', 'a'].into_iter().flat_map(move |scope| {
                    OBJECTS.iter().map(move |(key, en, russian)| {
                        (format!("{op}{scope}{key}"), if ru { *russian } else { *en })
                    })
                })
            }))
            .chain(VIM_COMMANDS.iter().map(|(_, key, en)| ((*key).into(), *en)))
            .filter(|(key, label)| {
                key.to_lowercase().contains(&query) || label.to_lowercase().contains(&query)
            })
            .take(limit)
            .map(|(key, label)| (format!("{key}   ·   {label}"), key))
            .collect()
    }

    pub(super) fn vim_ex_results(&self, input: &str, limit: usize) -> Vec<(String, String)> {
        if input.starts_with("%s/")
            && limit != 0
            && let Ok(substitution) = Substitution::parse(input)
        {
            return match substitution.prepare(self.document().rope()) {
                Ok((replacements, Some((before, after)))) => vec![
                    (format!("{} replacements", replacements.len()), input.into()),
                    (format!("− {before}"), input.into()),
                    (format!("+ {after}"), input.into()),
                ]
                .into_iter()
                .take(limit)
                .collect(),
                Ok(_) => vec![("No matching text".into(), input.into())],
                Err(error) => vec![(error.to_string(), input.into())],
            };
        }
        vim_suggestions(input, limit)
    }

    pub(super) fn vim_ex_history(&mut self, backwards: bool) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let len = self.modal.ex_history.len();
        if len == 0 {
            return;
        }
        if backwards && self.modal.ex_cursor.is_none() {
            self.modal.ex_draft.clone_from(&prompt.text);
        }
        let current = self.modal.ex_cursor.unwrap_or(len);
        let next = if backwards {
            current.saturating_sub(1)
        } else {
            (current + 1).min(len)
        };
        self.modal.ex_cursor = (next < len).then_some(next);
        prompt.text.clone_from(
            self.modal
                .ex_history
                .get(next)
                .unwrap_or(&self.modal.ex_draft),
        );
        prompt.selected = 0;
    }

    pub(super) fn vim_ex(&mut self, text: &str) -> Option<Effect> {
        self.vim = Vim::Normal;
        if text.is_empty() {
            return None;
        }
        if self.modal.ex_history.last().is_none_or(|last| last != text) {
            self.modal.ex_history.push(text.into());
            if self.modal.ex_history.len() > 100 {
                self.modal.ex_history.remove(0);
            }
        }
        if text.starts_with("%s/") {
            match Substitution::parse(text).and_then(|spec| spec.prepare(self.document().rope())) {
                Ok((edits, _)) if edits.is_empty() => self.status = "Pattern not found".into(),
                Ok((edits, _)) => {
                    let count = edits.len();
                    self.status = match self.apply_edits(edits) {
                        Ok(_) => format!("{count} replacements"),
                        Err(error) => error.to_string(),
                    };
                }
                Err(error) => self.status = error.to_string(),
            }
            return None;
        }
        let (command, argument) = text
            .split_once(char::is_whitespace)
            .map_or((text, ""), |(c, a)| (c, a.trim()));
        match command {
            "w" if !argument.is_empty() => self.save(Some(Path::new(argument))),
            "w" => return self.command("save"),
            "q" if !self.tabs.iter().any(|tab| tab.document.dirty()) => {
                return self.command("quit");
            }
            "q" => self.status = "Unsaved buffers. Use :w or :q!".into(),
            "q!" => return self.command("quit"),
            "wq" if self.document().path().is_some()
                && !self
                    .tabs
                    .iter()
                    .enumerate()
                    .any(|(index, tab)| index != self.active_tab() && tab.document.dirty()) =>
            {
                let id = self.tabs[self.active_tab()].id;
                self.quit_after_save = Some(id);
                self.save(None);
                if !self.saving.contains(&id) && !self.format_saves.contains_key(&id) {
                    self.quit_after_save = None;
                }
            }
            "wq" => self.status = "Save unnamed or modified buffers before quitting".into(),
            "e" if !argument.is_empty() => self.open(PathBuf::from(argument)),
            "e" => self.prompt(PromptKind::Open),
            "sp" | "split" | "vs" | "vsplit" => {
                self.command(if matches!(command, "sp" | "split") {
                    "split-down"
                } else {
                    "split"
                });
                if !argument.is_empty() {
                    self.open(PathBuf::from(argument));
                }
            }
            "bn" | "bnext" => self.next_tab(),
            "ter" | "terminal" => self.show_terminal(),
            "run" => self.project_tool(false),
            "test" => self.project_tool(true),
            "help" | "h" => {
                self.prompt(PromptKind::VimHelp);
                self.prompt.as_mut().unwrap().text = argument.into();
            }
            "set" => self.vim_set(argument),
            "map" => self.vim_map(argument),
            _ => match text.parse::<usize>() {
                Ok(line) => self.goto_line(line.saturating_sub(1)),
                Err(_) => {
                    self.status = format!(
                        "Unknown Ex command: {command}. Use :help to search supported commands."
                    )
                }
            },
        }
        None
    }

    fn vim_set(&mut self, argument: &str) {
        if let Some(width) = argument
            .strip_prefix("tabstop=")
            .or_else(|| argument.strip_prefix("ts="))
        {
            match width.parse::<u8>() {
                Ok(width @ 1..=16) => self.config.tab_width = width,
                _ => self.status = "tabstop must be between 1 and 16".into(),
            }
        } else if matches!(argument, "" | "tabstop" | "ts" | "tabstop?" | "ts?") {
            self.status = format!("tabstop={}", self.config.tab_width);
        } else {
            self.status = format!("Unsupported Vim option: {argument}. Try :set tabstop?");
        }
    }

    fn vim_map(&mut self, argument: &str) {
        if argument.is_empty() {
            self.prompt(PromptKind::KeyCommands);
            return;
        }
        let Some((keys, command)) = argument.rsplit_once(char::is_whitespace) else {
            self.status = "Usage: :map <keys> <Xenia command>".into();
            return;
        };
        if !COMMANDS.iter().any(|&(id, _, _)| id == command) {
            self.status = format!("Unknown Xenia command: {command}");
            return;
        }
        let context = format!("normal:{}", keys.trim());
        self.job(Job::Bind(self.profile.clone(), context, command.into()));
    }

    pub(super) fn vim_record_key(&mut self, key: &Key) {
        if self.replaying || self.mode != Mode::Vim {
            return;
        }
        let stopping = self.vim == Vim::Normal
            && self.modal.prefix.is_none()
            && key.chord() == "q"
            && self.prompt.is_none();
        if !stopping
            && let Some((_, inputs)) = &mut self.modal.macro_record
            && inputs.len() < 4096
        {
            inputs.push(Input::Key(key.clone()));
        }
    }

    pub(super) fn vim_record_text(&mut self, text: &str) {
        if !self.replaying
            && self.mode == Mode::Vim
            && let Some((_, inputs)) = &mut self.modal.macro_record
            && inputs.len() < 4096
        {
            inputs.push(Input::Text(text.into()));
        }
    }

    fn vim_replay_macro(&mut self, key: char, count: usize) -> Option<Effect> {
        if self.replaying {
            return None;
        }
        let name = if key == '@' {
            self.modal.last_macro?
        } else {
            key
        };
        let Some(inputs) = self.modal.macros.get(&name).cloned() else {
            self.status = format!("Macro @{name} is empty");
            return None;
        };
        self.modal.last_macro = Some(name);
        self.replaying = true;
        let effect =
            (0..count)
                .flat_map(|_| inputs.iter())
                .take(16384)
                .find_map(|input| match input {
                    Input::Key(key) => self.key(key.clone()).1,
                    Input::Text(text) => {
                        self.text(text);
                        None
                    }
                });
        self.replaying = false;
        effect
    }
}

struct Substitution {
    pattern: regex::Regex,
    replacement: String,
    global: bool,
}

type Preview = (Vec<Edit>, Option<(String, String)>);

impl Substitution {
    fn parse(input: &str) -> io::Result<Self> {
        let mut chars = input.strip_prefix("%s/").unwrap_or_default().chars();
        let mut field = || {
            let mut field = String::new();
            while let Some(c) = chars.next() {
                if c == '/' {
                    return Ok(field);
                }
                if c == '\\' {
                    match chars.next() {
                        Some('/') => field.push('/'),
                        Some(next) => {
                            field.push(c);
                            field.push(next);
                        }
                        None => break,
                    }
                } else {
                    field.push(c);
                }
            }
            Err(io::Error::other("Use :%s/pattern/replacement/g"))
        };
        let pattern = field()?;
        let replacement = field()?;
        let flags: String = chars.collect();
        if pattern.is_empty() || !matches!(flags.as_str(), "" | "g") || pattern.len() > 1024 {
            return Err(io::Error::other(
                "Enter a nonempty pattern and use an optional g flag",
            ));
        }
        let pattern = regex::RegexBuilder::new(&pattern)
            .size_limit(512 * 1024)
            .build()
            .map_err(io::Error::other)?;
        Ok(Self {
            pattern,
            replacement,
            global: flags == "g",
        })
    }

    fn prepare(&self, rope: &Rope) -> io::Result<Preview> {
        if rope.len() > 128 * 1024 {
            return Err(io::Error::other(
                "Use workspace replacement for files larger than 128 KiB",
            ));
        }
        let mut edits = Vec::new();
        let mut preview = None;
        for line in 0..rope.lines() {
            let range = rope.line_range(line);
            let text = rope.slice(range.clone());
            let mut repl = String::new();
            for matched in self.pattern.captures_iter(&text) {
                let full = matched.get(0).unwrap();
                repl.clear();
                matched.expand(&self.replacement, &mut repl);
                if edits.len() == 10_000 || repl.len() > 128 * 1024 {
                    return Err(io::Error::other("Too many or too large substitutions"));
                }
                if preview.is_none() {
                    let before = text.chars().take(100).collect();
                    let after = text[..full.start()]
                        .chars()
                        .chain(repl.chars())
                        .chain(text[full.end()..].chars())
                        .take(100)
                        .collect();
                    preview = Some((before, after));
                }
                edits.push(Edit {
                    range: range.start + full.start()..range.start + full.end(),
                    text: repl.clone(),
                });
                if !self.global {
                    break;
                }
            }
        }
        Ok((edits, preview))
    }
}

struct Tutor {
    tab: u64,
    lesson: usize,
}

struct Lesson {
    task: &'static str,
    exercise: &'static str,
    expected: &'static str,
    target: Option<usize>,
}

const LESSONS: &[Lesson] = &[
    Lesson {
        task: "Move two lines down and one character right with j, j, l.",
        exercise: "one\ntwo\nthree\n",
        expected: "one\ntwo\nthree\n",
        target: Some(9),
    },
    Lesson {
        task: "Use 2dw to remove the first two words.",
        exercise: "red green blue\n",
        expected: "blue\n",
        target: None,
    },
    Lesson {
        task: "Use ciw, type blue, then press Esc.",
        exercise: "red note\n",
        expected: "blue note\n",
        target: None,
    },
    Lesson {
        task: "Use f\", then ci\", type Xenia and press Esc.",
        exercise: "print(\"demo\")\n",
        expected: "print(\"Xenia\")\n",
        target: None,
    },
];

impl Editor {
    pub(super) fn start_vim_tutor(&mut self) {
        let path = self.profile.directory.join("vim-tutor-progress");
        let lesson = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| text.trim().parse::<usize>().ok())
            .unwrap_or_default();
        let lesson = if lesson >= LESSONS.len() { 0 } else { lesson };
        if let Some(index) = self
            .modal
            .tutor
            .as_ref()
            .and_then(|tutor| self.tabs.iter().position(|tab| tab.id == tutor.tab))
        {
            self.select_tab(index);
        } else {
            self.insert_tab(Document::scratch("Xenia Tutor", ""));
        }
        self.mode = Mode::Vim;
        self.vim = Vim::Normal;
        self.modal.cancel();
        self.modal.tutor = Some(Tutor {
            tab: self.tabs[self.active_tab()].id,
            lesson,
        });
        self.load_tutor_lesson(lesson);
    }

    fn load_tutor_lesson(&mut self, index: usize) {
        let lesson = &LESSONS[index];
        *self.document_mut() = Document::scratch("Xenia Tutor", lesson.exercise);
        self.status = format!("Tutor {}/{} · {}", index + 1, LESSONS.len(), lesson.task);
        self.reveal();
    }

    pub(super) fn check_vim_tutor(&mut self) {
        let Some(tutor) = &self.modal.tutor else {
            return;
        };
        if self.tabs[self.active_tab()].id != tutor.tab
            || self.vim != Vim::Normal
            || self.prompt.is_some()
        {
            return;
        }
        let lesson = &LESSONS[tutor.lesson];
        let doc = self.document();
        let complete = doc.rope().len() == lesson.expected.len()
            && doc.rope().slice(0..doc.rope().len()) == lesson.expected
            && lesson
                .target
                .is_none_or(|at| doc.selections()[0].head == at);
        if !complete {
            if self.status.is_empty() {
                self.status = format!(
                    "Tutor {}/{} · {}",
                    tutor.lesson + 1,
                    LESSONS.len(),
                    lesson.task
                );
            }
            return;
        }
        let next = tutor.lesson + 1;
        let result = (|| {
            use std::io::Write;
            std::fs::create_dir_all(&self.profile.directory)?;
            let mut file = tempfile::NamedTempFile::new_in(&self.profile.directory)?;
            writeln!(file, "{next}")?;
            file.persist(self.profile.directory.join("vim-tutor-progress"))?;
            Ok::<_, io::Error>(())
        })();
        if next < LESSONS.len() {
            self.modal.tutor.as_mut().unwrap().lesson = next;
            self.load_tutor_lesson(next);
        } else {
            self.modal.tutor = None;
            self.status = "Xenia Tutor complete · 4 lessons".into();
        }
        if let Err(error) = result {
            self.status = format!("Tutor could not save progress: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(text: &str) -> (tempfile::TempDir, Editor) {
        let temp = tempfile::tempdir().unwrap();
        let profile = Profile {
            directory: temp.path().into(),
        };
        let mut editor = Editor::new(profile, vec![], false);
        editor.insert_tab(Document::scratch("test", text));
        editor.command("vim");
        (temp, editor)
    }

    fn keys(editor: &mut Editor, seq: &str) {
        for ch in seq.chars() {
            let key = match ch {
                '\x1b' => Key::plain("escape"),
                '\n' => Key::plain("enter"),
                ch if ch.is_ascii_uppercase() => Key {
                    name: ch.to_ascii_lowercase().to_string(),
                    shift: true,
                    ctrl: false,
                    alt: false,
                },
                ch => Key::plain(ch.to_string()),
            };
            let (handled, _) = editor.key(key);
            if !handled {
                editor.text(&ch.to_string());
            }
        }
    }

    fn text(editor: &Editor) -> String {
        editor
            .document()
            .rope()
            .slice(0..editor.document().rope().len())
    }

    fn head(editor: &Editor) -> usize {
        editor.document().selections()[0].head
    }

    #[test]
    fn word_objects_work_with_unicode_counts_and_registers() {
        let (_temp, mut e) = editor("слово тест blue\n");
        keys(&mut e, "ciwновое\x1b");
        assert_eq!(text(&e), "новое тест blue\n");
        keys(&mut e, "0daw");
        assert_eq!(text(&e), "тест blue\n");
        keys(&mut e, "\"ayiw0P");
        assert_eq!(text(&e), "тесттест blue\n");
        keys(&mut e, "diw");
        assert_eq!(text(&e), " blue\n");
        keys(&mut e, "0\"aP");
        assert_eq!(text(&e), "тест blue\n");
    }

    #[test]
    fn block_and_quote_objects_edit_real_buffer_ranges() {
        let (_temp, mut e) = editor("call(\"ёж\") {one {two}}\n");
        keys(&mut e, "f\"ci\"я\x1b");
        assert_eq!(text(&e), "call(\"я\") {one {two}}\n");
        keys(&mut e, "da(");
        assert_eq!(text(&e), "call {one {two}}\n");
        keys(&mut e, "f{vi{d");
        assert_eq!(text(&e), "call {}\n");
    }

    #[test]
    fn counts_and_modal_cancel_keep_expected_cursor() {
        let (_temp, mut e) = editor("one a b\ntwo\nthree\nfour\nfive\nsix\nseven\n");
        keys(&mut e, "5j");
        assert_eq!(head(&e), e.document().rope().line_start(5));
        keys(&mut e, "gg3dd2dw");
        assert_eq!(text(&e), "six\nseven\n");
        keys(&mut e, "d\x1bj");
        assert_eq!(head(&e), 4);
        keys(&mut e, "ggd$");
        assert_eq!(text(&e), "\nseven\n");
    }

    #[test]
    fn motions_macros_and_substitution_are_executable() {
        let (_temp, mut e) = editor("  axbx (cd)\nold old\nold\n");
        keys(&mut e, "^fx;");
        assert_eq!(head(&e), 5);
        keys(&mut e, "Fxta");
        assert_eq!(head(&e), 3);
        keys(&mut e, "f(%");
        assert_eq!(head(&e), 10);
        keys(&mut e, "j0qaxq@a@@");
        assert_eq!(text(&e), "  axbx (cd)\n old\nold\n");
        keys(&mut e, ":%s/old/new/g");
        let preview = e.prompt_results(3);
        assert!(preview[0].0.contains("2 replacements"));
        assert!(text(&e).contains("old"));
        keys(&mut e, "\n");
        assert_eq!(text(&e), "  axbx (cd)\n new\nnew\n");
    }

    #[test]
    fn which_key_waits_and_tutor_checks_the_real_buffer() {
        let (temp, mut e) = editor("one two");
        keys(&mut e, "di");
        assert!(e.vim_hints().is_empty());
        assert_eq!(e.vim_pending_keys(), "di");
        e.vim_hint_update(Instant::now() + Duration::from_secs(1));
        assert!(e.vim_hints().iter().any(|(key, _)| key == "w"));
        keys(&mut e, "\x1b");
        e.command("vim-tutor");
        keys(&mut e, "jjl");
        assert_eq!(text(&e), LESSONS[1].exercise);
        keys(&mut e, "2dwciwblue\x1b");
        assert_eq!(text(&e), LESSONS[3].exercise);
        assert_eq!(
            std::fs::read_to_string(temp.path().join("vim-tutor-progress")).unwrap(),
            "3\n"
        );
    }
}
