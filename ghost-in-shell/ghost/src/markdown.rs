//! Markdown as the ghost reads it, through a CommonMark parser. Fenced code
//! holds no heading and no block.

use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};
use std::ops::Range;

/// The offset is where the heading's line starts.
fn headings(text: &str) -> Vec<(HeadingLevel, String, usize)> {
    let mut out = vec![];
    let mut open: Option<(HeadingLevel, String, usize)> = None;
    for (event, range) in Parser::new(text).into_offset_iter() {
        match (event, &mut open) {
            (Event::Start(Tag::Heading { level, .. }), _) => {
                open = Some((level, String::new(), line_start(text, range.start)));
            }
            (Event::End(TagEnd::Heading(_)), Some(_)) => out.extend(open.take()),
            (Event::Text(t) | Event::Code(t), Some((_, title, _))) => title.push_str(&t),
            _ => {}
        }
    }
    out
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |n| n + 1)
}

/// Up to the next heading of the same or a higher level, heading line
/// included.
pub fn section(text: &str, anchor: &str) -> Option<String> {
    let all = headings(text);
    let at = all.iter().position(|(_, t, _)| slug(t) == anchor)?;
    let (level, _, start) = all[at];
    let end = all[at + 1..]
        .iter()
        .find(|(l, _, _)| *l <= level)
        .map_or(text.len(), |(_, _, s)| *s);
    Some(text[start..end].trim_end().to_string())
}

pub fn title(text: &str) -> Option<String> {
    headings(text)
        .into_iter()
        .find(|(l, _, _)| *l == HeadingLevel::H1)
        .map(|(_, t, _)| t)
}

/// Paragraphs and list items outside fenced code and headings, each on one
/// line as written: a list item without its marker, wrapped lines joined.
pub fn blocks(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut open = false;
    // An inline span is taken whole as written, so its inner events are skipped.
    let mut taken: Option<usize> = None;
    let mut skip = 0;
    for (event, range) in Parser::new(text).into_offset_iter() {
        match &event {
            Event::Start(Tag::CodeBlock(_) | Tag::Heading { .. }) => skip += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::Heading(_)) => skip -= 1,
            _ if skip > 0 => {}
            Event::Start(Tag::Item | Tag::Paragraph)
                if !open || matches!(event, Event::Start(Tag::Item)) =>
            {
                out.push(String::new());
                open = true;
            }
            Event::End(TagEnd::Item | TagEnd::Paragraph) => open = false,
            _ if !open || taken.is_some_and(|end| range.start < end) => {}
            Event::SoftBreak | Event::HardBreak => out.last_mut().unwrap().push(' '),
            Event::Start(
                Tag::Emphasis
                | Tag::Strong
                | Tag::Strikethrough
                | Tag::Link { .. }
                | Tag::Image { .. },
            )
            | Event::Text(_)
            | Event::Code(_)
            | Event::InlineHtml(_) => {
                push(out.last_mut().unwrap(), text, &range);
                taken = Some(range.end);
            }
            _ => {}
        }
    }
    out.into_iter()
        .map(|b| b.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|b| !b.is_empty())
        .collect()
}

fn push(block: &mut String, text: &str, range: &Range<usize>) {
    block.push_str(text[range.clone()].trim_end_matches('\n'));
}

/// GitHub's heading anchor: lowercase, only letters, digits, spaces, `-`
/// and `_` kept, each space a `-`.
pub fn slug(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_the_first_level_one_heading_outside_code() {
        let text = "```\n# not it\n```\n## Sub\n# Feature: hooks\n";
        assert_eq!(title(text).as_deref(), Some("Feature: hooks"));
        assert_eq!(title("## Only a sub\n"), None);
    }

    #[test]
    fn a_block_keeps_its_inline_markup_as_written_and_a_nested_item_is_its_own() {
        let text = "- Use `tr`, **never** [sed](x.md), *wrapped\n  span*.\n  - not here: nested\n";
        assert_eq!(
            blocks(text),
            [
                "Use `tr`, **never** [sed](x.md), *wrapped span*.",
                "not here: nested"
            ]
        );
    }

    #[test]
    fn a_section_ends_at_a_heading_of_its_level_or_higher() {
        let text = "# T\n\n## A b\n\nx\n\n### Sub\n\ny\n\n```\n## not one\n```\n\n## Next\n";
        assert_eq!(
            section(text, "a-b").as_deref(),
            Some("## A b\n\nx\n\n### Sub\n\ny\n\n```\n## not one\n```")
        );
        assert_eq!(section(text, "not-one"), None);
    }

    #[test]
    fn blocks_are_paragraphs_and_items_on_one_line_each() {
        let text = "## Rules\n\n- When the user names a checkpoint,\n  stop there.\n1. Tag first.\n2) Then deploy.\n\nShort sentences,\ncommon words.\n\n```\nnot a rule\n```\n";
        assert_eq!(
            blocks(text),
            [
                "When the user names a checkpoint, stop there.",
                "Tag first.",
                "Then deploy.",
                "Short sentences, common words."
            ]
        );
    }
}
