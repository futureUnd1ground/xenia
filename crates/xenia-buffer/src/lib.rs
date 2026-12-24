use std::{
    io::{self, Read, Write},
    ops::Range,
    sync::Arc,
};
use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};

const LEAF: usize = 4096;
type Link = Option<Arc<Node>>;

struct Node {
    bytes: usize,
    breaks: usize,
    height: u8,
    kind: Kind,
}

enum Kind {
    Leaf(Box<str>),
    Branch(Arc<Node>, Arc<Node>),
}

fn leaf(text: &str) -> Link {
    (!text.is_empty()).then(|| {
        Arc::new(Node {
            bytes: text.len(),
            breaks: text.bytes().filter(|&b| b == b'\n').count(),
            height: 1,
            kind: Kind::Leaf(text.into()),
        })
    })
}

fn branch(left: Arc<Node>, right: Arc<Node>) -> Arc<Node> {
    Arc::new(Node {
        bytes: left.bytes + right.bytes,
        breaks: left.breaks + right.breaks,
        height: 1 + left.height.max(right.height),
        kind: Kind::Branch(left, right),
    })
}

fn children(node: &Node) -> (&Arc<Node>, &Arc<Node>) {
    match &node.kind {
        Kind::Branch(left, right) => (left, right),
        Kind::Leaf(_) => unreachable!("a tall node has two children"),
    }
}

fn balance(left: Arc<Node>, right: Arc<Node>) -> Arc<Node> {
    if left.height > right.height + 1 {
        let (outer, inner) = children(&left);
        if outer.height >= inner.height {
            return branch(outer.clone(), branch(inner.clone(), right));
        }
        let (a, b) = children(inner);
        return branch(branch(outer.clone(), a.clone()), branch(b.clone(), right));
    }
    if right.height > left.height + 1 {
        let (inner, outer) = children(&right);
        if outer.height >= inner.height {
            return branch(branch(left, inner.clone()), outer.clone());
        }
        let (a, b) = children(inner);
        return branch(branch(left, a.clone()), branch(b.clone(), outer.clone()));
    }
    branch(left, right)
}

fn join_nodes(left: Arc<Node>, right: Arc<Node>) -> Arc<Node> {
    if left.height > right.height + 1 {
        let (a, b) = children(&left);
        return balance(a.clone(), join_nodes(b.clone(), right));
    }
    if right.height > left.height + 1 {
        let (a, b) = children(&right);
        return balance(join_nodes(left, a.clone()), b.clone());
    }
    if left.bytes + right.bytes <= LEAF
        && let (Kind::Leaf(a), Kind::Leaf(b)) = (&left.kind, &right.kind)
    {
        let mut joined = String::with_capacity(left.bytes + right.bytes);
        joined.push_str(a);
        joined.push_str(b);
        return leaf(&joined).unwrap();
    }
    branch(left, right)
}

fn join(left: Link, right: Link) -> Link {
    match (left, right) {
        (Some(a), Some(b)) => Some(join_nodes(a, b)),
        (a, b) => a.or(b),
    }
}

fn split(node: Link, offset: usize) -> (Link, Link) {
    let Some(node) = node else {
        return (None, None);
    };
    if offset == 0 {
        return (None, Some(node));
    }
    if offset == node.bytes {
        return (Some(node), None);
    }
    match &node.kind {
        Kind::Leaf(text) => (leaf(&text[..offset]), leaf(&text[offset..])),
        Kind::Branch(left, right) if offset < left.bytes => {
            let (a, b) = split(Some(left.clone()), offset);
            (a, join(b, Some(right.clone())))
        }
        Kind::Branch(left, right) => {
            let (a, b) = split(Some(right.clone()), offset - left.bytes);
            (join(Some(left.clone()), a), b)
        }
    }
}

fn build(leaves: &[Arc<Node>]) -> Link {
    match leaves {
        [] => None,
        [node] => Some(node.clone()),
        _ => {
            let (left, right) = leaves.split_at(leaves.len() / 2);
            Some(branch(build(left).unwrap(), build(right).unwrap()))
        }
    }
}

fn push_leaves(mut text: &str, leaves: &mut Vec<Arc<Node>>) {
    while !text.is_empty() {
        let end = text.floor_char_boundary(text.len().min(LEAF));
        leaves.push(leaf(&text[..end]).unwrap());
        text = &text[end..];
    }
}

/// A persistent UTF-8 rope with byte offsets and LF-based line indexing.
#[derive(Clone, Default)]
pub struct Rope(Link);

impl From<&str> for Rope {
    fn from(text: &str) -> Self {
        let mut leaves = Vec::new();
        push_leaves(text, &mut leaves);
        Self(build(&leaves))
    }
}

impl Rope {
    pub fn from_reader(mut reader: impl Read) -> io::Result<Self> {
        let mut leaves = Vec::new();
        let mut block = [0; 64 * 1024 + 3];
        let mut pending = 0;
        loop {
            let n = match reader.read(&mut block[pending..]) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                result => result?,
            };
            let bytes = &block[..pending + n];
            match std::str::from_utf8(bytes) {
                Ok(text) => {
                    push_leaves(text, &mut leaves);
                    pending = 0;
                }
                Err(error) if error.error_len().is_none() && n != 0 => {
                    let end = error.valid_up_to();
                    push_leaves(std::str::from_utf8(&bytes[..end]).unwrap(), &mut leaves);
                    let total = bytes.len();
                    pending = total - end;
                    block.copy_within(end..total, 0);
                }
                Err(error) => return Err(io::Error::new(io::ErrorKind::InvalidData, error)),
            }
            if n == 0 {
                return Ok(Self(build(&leaves)));
            }
        }
    }

    pub fn len(&self) -> usize {
        self.0.as_ref().map_or(0, |node| node.bytes)
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }
    pub fn lines(&self) -> usize {
        1 + self.0.as_ref().map_or(0, |node| node.breaks)
    }

    /// The leaf containing `offset` and its absolute start. EOF selects the last leaf.
    pub fn chunk_at(&self, offset: usize) -> (&str, usize) {
        let Some(mut node) = self.0.as_deref() else {
            return ("", 0);
        };
        let mut start = 0;
        loop {
            match &node.kind {
                Kind::Leaf(text) => return (text, start),
                Kind::Branch(left, right) => {
                    if offset < start + left.bytes {
                        node = left;
                    } else {
                        start += left.bytes;
                        node = right;
                    }
                }
            }
        }
    }

    pub fn is_boundary(&self, offset: usize) -> bool {
        let (chunk, start) = self.chunk_at(offset);
        chunk.is_char_boundary(offset - start)
    }

    pub fn replace(&self, range: Range<usize>, text: &str) -> Option<Self> {
        if range.start > range.end || !self.is_boundary(range.start) || !self.is_boundary(range.end)
        {
            return None;
        }
        let (left, tail) = split(self.0.clone(), range.start);
        let (_, right) = split(tail, range.end - range.start);
        Some(Self(join(join(left, Self::from(text).0), right)))
    }

    pub fn chunks(&self) -> impl Iterator<Item = &str> {
        let mut stack: Vec<&Node> = self.0.as_deref().into_iter().collect();
        std::iter::from_fn(move || {
            while let Some(node) = stack.pop() {
                match &node.kind {
                    Kind::Leaf(text) => return Some(text.as_ref()),
                    Kind::Branch(left, right) => {
                        stack.push(right);
                        stack.push(left);
                    }
                }
            }
            None
        })
    }

    pub fn write_to(&self, mut writer: impl Write) -> io::Result<()> {
        for chunk in self.chunks() {
            writer.write_all(chunk.as_bytes())?;
        }
        Ok(())
    }

    pub fn slice(&self, range: Range<usize>) -> String {
        assert!(
            range.start <= range.end
                && self.is_boundary(range.start)
                && self.is_boundary(range.end)
        );
        let mut result = String::with_capacity(range.len());
        let mut offset = range.start;
        while offset < range.end {
            let (text, start) = self.chunk_at(offset);
            let end = range.end.min(start + text.len());
            result.push_str(&text[offset - start..end - start]);
            offset = end;
        }
        result
    }

    pub fn line_of(&self, offset: usize) -> usize {
        let (mut offset, mut lines) = (offset.min(self.len()), 0);
        let mut node = self.0.as_deref();
        while let Some(current) = node {
            match &current.kind {
                Kind::Leaf(text) => {
                    return lines
                        + text.as_bytes()[..offset]
                            .iter()
                            .filter(|&&b| b == b'\n')
                            .count();
                }
                Kind::Branch(left, right) if offset >= left.bytes => {
                    lines += left.breaks;
                    offset -= left.bytes;
                    node = Some(right);
                }
                Kind::Branch(left, _) => node = Some(left),
            }
        }
        lines
    }

    pub fn line_start(&self, mut line: usize) -> usize {
        if line == 0 {
            return 0;
        }
        if line >= self.lines() {
            return self.len();
        }
        let mut node = self.0.as_deref().unwrap();
        let mut start = 0;
        loop {
            match &node.kind {
                Kind::Leaf(text) => {
                    return start
                        + 1
                        + text
                            .bytes()
                            .enumerate()
                            .filter(|&(_, b)| b == b'\n')
                            .nth(line - 1)
                            .unwrap()
                            .0;
                }
                Kind::Branch(left, right) if line > left.breaks => {
                    line -= left.breaks;
                    start += left.bytes;
                    node = right;
                }
                Kind::Branch(left, _) => node = left,
            }
        }
    }

    pub fn line_range(&self, line: usize) -> Range<usize> {
        let start = self.line_start(line);
        let mut end = self.line_start(line.saturating_add(1));
        for suffix in *b"\n\r" {
            if end <= start {
                break;
            }
            let (text, base) = self.chunk_at(end - 1);
            if text.as_bytes()[end - 1 - base] == suffix {
                end -= 1;
            } else {
                break;
            }
        }
        start..end
    }

    pub fn boundary_before_or_at(&self, offset: usize) -> usize {
        let offset = offset.min(self.len());
        let (text, start) = self.chunk_at(offset);
        start + text.floor_char_boundary(offset - start)
    }

    pub fn next_grapheme(&self, offset: usize) -> usize {
        self.grapheme(offset, true)
    }
    pub fn prev_grapheme(&self, offset: usize) -> usize {
        self.grapheme(offset, false)
    }

    fn grapheme(&self, offset: usize, forward: bool) -> usize {
        assert!(self.is_boundary(offset));
        if (forward && offset == self.len()) || (!forward && offset == 0) {
            return offset;
        }
        let mut cursor = GraphemeCursor::new(offset, self.len(), true);
        let (mut chunk, mut start) = self.chunk_at(if forward { offset } else { offset - 1 });
        loop {
            let result = if forward {
                cursor.next_boundary(chunk, start)
            } else {
                cursor.prev_boundary(chunk, start)
            };
            match result {
                Ok(boundary) => return boundary.unwrap_or(if forward { self.len() } else { 0 }),
                Err(GraphemeIncomplete::NextChunk) => {
                    (chunk, start) = self.chunk_at(start + chunk.len())
                }
                Err(GraphemeIncomplete::PrevChunk) => (chunk, start) = self.chunk_at(start - 1),
                Err(GraphemeIncomplete::PreContext(end)) => {
                    let (context, base) = self.chunk_at(end - 1);
                    cursor.provide_context(&context[..end - base], base);
                }
                Err(GraphemeIncomplete::InvalidOffset) => {
                    unreachable!("cursor is within its rope leaf")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_segmentation::UnicodeSegmentation;

    #[test]
    fn large_incremental_edits_keep_index_balanced() {
        fn verify(node: &Node) {
            if let Kind::Branch(a, b) = &node.kind {
                assert!(a.height.abs_diff(b.height) <= 1);
                verify(a);
                verify(b);
            }
        }
        let mut reference = "a".repeat(90_000);
        let mut rope = Rope::from(reference.as_str());
        let before = rope.clone();
        let mut seed = 7usize;
        for i in 0..2500 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let mut start = reference.floor_char_boundary(seed % reference.len());
            if i % 4 == 0 {
                start = 0;
            }
            let end = reference.ceil_char_boundary((start + i % 9).min(reference.len()));
            reference.replace_range(start..end, "Ж\r\n🦀");
            rope = rope.replace(start..end, "Ж\r\n🦀").unwrap();
            verify(rope.0.as_deref().unwrap());
        }
        assert_eq!(rope.slice(0..rope.len()), reference);
        for (line, start) in std::iter::once(0)
            .chain(reference.match_indices('\n').map(|(i, _)| i + 1))
            .enumerate()
        {
            assert_eq!(rope.line_start(line), start);
            assert_eq!(rope.line_of(start), line);
        }
        assert_eq!(before.lines(), 1);
        assert_eq!(before.len(), 90_000);
    }

    #[test]
    fn graphemes_cross_rope_leaves_in_both_directions() {
        let text = format!("{}👩‍👩‍👧‍👦🇸🇪🇷🇺e\u{301}\r\n!", "a".repeat(LEAF - 4));
        let rope = Rope::from(text.as_str());
        for (start, g) in text.grapheme_indices(true) {
            assert_eq!(rope.next_grapheme(start), start + g.len());
            assert_eq!(rope.prev_grapheme(start + g.len()), start);
        }
    }

    #[test]
    fn streaming_checks_utf8_and_preserves_split_scalars() {
        let mut text = "a".repeat(64 * 1024 + 2);
        text.push('🦀');
        let rope = Rope::from_reader(text.as_bytes()).unwrap();
        assert_eq!(rope.slice(0..rope.len()), text);
        assert!(Rope::from_reader(&b"incomplete \xf0"[..]).is_err());
    }
}
