//! The little of Markdown release notes use: `#` headings, paragraphs, and `-` bullets whose wrapped lines are
//! indented. Inline marks (bold, code, links) are left in the text for the view that draws it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Heading,
    Paragraph,
    Bullet,
}

/// One block of release notes: a heading, a paragraph, or one bullet (its wrapped lines joined with spaces).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub text: String,
}

impl Block {
    fn new(kind: BlockKind, text: impl Into<String>) -> Self {
        Self { kind, text: text.into() }
    }
}

/// The blocks of `markdown`. A first heading that is just `skip_title` (case-insensitive) is left out: the panel's
/// own title already says it.
pub fn parse_blocks(markdown: &str, skip_title: Option<&str>) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut open: Vec<String> = Vec::new();
    let mut kind = BlockKind::Paragraph;

    fn flush(blocks: &mut Vec<Block>, open: &mut Vec<String>, kind: BlockKind) {
        if !open.is_empty() {
            blocks.push(Block::new(kind, open.join(" ")));
        }
        open.clear();
    }

    for raw in markdown.replace("\r\n", "\n").split('\n') {
        let line = raw.trim();
        if line.is_empty() {
            flush(&mut blocks, &mut open, kind);
            continue;
        }
        if line.starts_with('#') {
            flush(&mut blocks, &mut open, kind);
            let text = line.trim_start_matches('#').trim();
            let skipped = blocks.is_empty() && skip_title.is_some_and(|title| text.eq_ignore_ascii_case(title));
            if !skipped {
                blocks.push(Block::new(BlockKind::Heading, text));
            }
            continue;
        }
        let bytes = line.as_bytes();
        if bytes.len() > 1 && matches!(bytes[0], b'-' | b'*' | b'+') && bytes[1] == b' ' {
            flush(&mut blocks, &mut open, kind);
            kind = BlockKind::Bullet;
            open.push(line[2..].trim().to_string());
            continue;
        }
        if open.is_empty() {
            kind = BlockKind::Paragraph;
        }
        open.push(line.to_string());
    }
    flush(&mut blocks, &mut open, kind);
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;
    use BlockKind::{Bullet, Heading, Paragraph};

    fn kinds(blocks: &[Block]) -> Vec<(BlockKind, &str)> {
        blocks.iter().map(|b| (b.kind, b.text.as_str())).collect()
    }

    #[test]
    fn headings_paragraphs_and_bullets() {
        let md = "# Apex 1.3.0\r\n\r\nA faster Explorer.\nIt scrolls.\r\n\r\n## Fixes\r\n- Save\n  keeps order\n* Undo works\n+ Redo too\n1. Not a bullet\n-Not either";
        let blocks = parse_blocks(md, None);
        assert_eq!(
            kinds(&blocks),
            [
                (Heading, "Apex 1.3.0"),
                (Paragraph, "A faster Explorer. It scrolls."),
                (Heading, "Fixes"),
                (Bullet, "Save keeps order"),
                (Bullet, "Undo works"),
                (Bullet, "Redo too 1. Not a bullet -Not either"),
            ]
        );
    }

    #[test]
    fn the_notes_own_title_is_skipped_once_and_only_first() {
        let md = "# apex 1.3.0\n- One\n## Apex 1.3.0\n- Two";
        let blocks = parse_blocks(md, Some("Apex 1.3.0"));
        assert_eq!(kinds(&blocks), [(Bullet, "One"), (Heading, "Apex 1.3.0"), (Bullet, "Two")]);
        let other = parse_blocks("# Something else\ntext", Some("Apex 1.3.0"));
        assert_eq!(kinds(&other), [(Heading, "Something else"), (Paragraph, "text")]);
    }

    #[test]
    fn paragraph_after_a_bullet_after_a_blank_line() {
        let blocks = parse_blocks("- a\n\nthen text", None);
        assert_eq!(kinds(&blocks), [(Bullet, "a"), (Paragraph, "then text")]);
        assert!(parse_blocks("  \n\n", None).is_empty());
    }
}
