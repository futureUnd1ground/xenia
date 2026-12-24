use crate::{Editor, Job, Rope};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::{io, path::Path, sync::Arc};

#[derive(Clone)]
pub enum Preview {
    Image {
        width: u32,
        height: u32,
        rgba: Arc<Vec<u8>>,
    },
    Markdown(Vec<MarkdownLine>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MarkdownStyle {
    Text,
    Heading,
    Code,
    Quote,
}

#[derive(Clone)]
pub struct MarkdownLine {
    pub style: MarkdownStyle,
    pub text: String,
}

pub(super) fn is_image(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("png" | "jpeg" | "jpg" | "webp" | "gif")
    )
}

pub(super) fn image(path: &Path) -> io::Result<Preview> {
    let source = image::ImageReader::open(path);
    let mut source = source?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(80 * 1024 * 1024);
    source.limits(limits);
    let pixels = source.decode().map_err(io::Error::other)?.into_rgba8();
    let (width, height) = pixels.dimensions();
    Ok(Preview::Image {
        width,
        height,
        rgba: Arc::new(pixels.into_raw()),
    })
}

pub(super) fn markdown(rope: &Rope) -> Vec<MarkdownLine> {
    use MarkdownStyle::*;
    let text = rope.slice(0..rope.len());
    let mut result = Vec::new();
    let mut style = Text;
    let mut pending = String::new();
    let mut link = None;
    for event in Parser::new_ext(
        &text,
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_TABLES,
    ) {
        let line = |result: &mut Vec<MarkdownLine>, pending: &mut String, style| {
            result.push(MarkdownLine {
                style,
                text: std::mem::take(pending),
            });
        };
        match event {
            Event::Start(Tag::Heading { .. }) => style = Heading,
            Event::Start(Tag::CodeBlock(_)) => style = Code,
            Event::Start(Tag::BlockQuote(_)) => style = Quote,
            Event::Start(Tag::Item) => pending.push_str("• "),
            Event::Start(Tag::Link { dest_url, .. }) => link = Some(dest_url),
            Event::End(TagEnd::Link) => {
                if let Some(href) = link.take()
                    && !href.is_empty()
                {
                    pending.push_str(&format!(" ({href})"));
                }
            }
            Event::End(TagEnd::Heading(_) | TagEnd::CodeBlock | TagEnd::BlockQuote(_)) => {
                if !pending.is_empty() {
                    line(&mut result, &mut pending, style);
                }
                result.push(MarkdownLine {
                    style: Text,
                    text: String::new(),
                });
                style = Text;
            }
            Event::End(TagEnd::Paragraph | TagEnd::Item | TagEnd::TableRow) => {
                if !pending.is_empty() {
                    line(&mut result, &mut pending, style);
                }
                if !matches!(event, Event::End(TagEnd::Item | TagEnd::TableRow)) {
                    result.push(MarkdownLine {
                        style: Text,
                        text: String::new(),
                    });
                }
            }
            Event::Text(value) | Event::Code(value) if style == Code => {
                for part in value.split_inclusive('\n') {
                    pending.push_str(part.trim_end_matches('\n'));
                    if part.ends_with('\n') {
                        line(&mut result, &mut pending, style);
                    }
                }
            }
            Event::Text(value) | Event::Code(value) => pending.push_str(&value),
            Event::SoftBreak => pending.push(' '),
            Event::HardBreak => line(&mut result, &mut pending, style),
            Event::TaskListMarker(value) => pending.push_str(if value { "[x] " } else { "[ ] " }),
            Event::End(TagEnd::TableCell) => pending.push_str("   "),
            Event::Rule => pending.push_str("────────────────────"),
            _ => {}
        }
        if result.len() >= 25_000 {
            break;
        }
    }
    if !pending.is_empty() {
        result.push(MarkdownLine {
            style,
            text: pending,
        });
    }
    result
}

impl Editor {
    pub(super) fn open_markdown_preview(&mut self) {
        let doc = self.document();
        if self.language_info(self.active).id != "markdown" {
            self.status = "Open a Markdown file first".into();
        } else if doc.rope().len() > 1024 * 1024 {
            self.status = "Markdown preview is limited to 1 MiB".into();
        } else {
            let title = format!("{} · Preview", doc.title());
            self.job(Job::Markdown(title, doc.rope().clone()));
        }
    }

    pub(super) fn show_preview(&mut self, title: &str, media: Preview) {
        let text = match &media {
            Preview::Image { .. } => String::new(),
            Preview::Markdown(lines) => lines
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        };
        self.show_text(title, &text);
        let index = self.active_tab();
        self.tabs[index].preview = Some(media);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn markdown_preview_preserves_code_and_ignores_raw_html() {
        let parsed = markdown(&Rope::from(
            "# Привет\n\n<script>outside</script>\n\n```rs\nlet value = 2;\n```\n",
        ));
        assert!(
            parsed
                .iter()
                .any(|line| line.style == MarkdownStyle::Heading && line.text == "Привет")
        );
        assert!(parsed.iter().all(|line| !line.text.contains("<script>")));
        assert!(
            parsed
                .iter()
                .any(|line| line.style == MarkdownStyle::Code && line.text == "let value = 2;")
        );
    }
}
