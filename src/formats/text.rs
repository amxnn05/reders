//! Plain text, Markdown and standalone HTML.

use std::collections::HashMap;
use std::path::Path;

use super::{html, Block, BlockKind, Chapter, Content, Document, Meta, Span};

fn read(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let s = String::from_utf8_lossy(&bytes).replace("\r\n", "\n").replace('\r', "\n");
    Ok(s.trim_start_matches('\u{feff}').to_string())
}

fn doc(chapters: Vec<Chapter>) -> Result<Document, String> {
    if chapters.is_empty() {
        return Err("This file is empty.".into());
    }
    let chapters = super::chunk_long(chapters, 400);
    let toc = super::toc_from_chapters(&chapters);
    Ok(Document {
        content: Content::Text(chapters),
        toc,
        images: HashMap::new(),
    })
}

fn is_chapter_line(l: &str) -> bool {
    let t = l.trim();
    if t.is_empty() || t.len() > 70 {
        return false;
    }
    let lower = t.to_lowercase();
    ["chapter ", "part ", "book ", "prologue", "epilogue", "act ", "letter "]
        .iter()
        .any(|p| lower.starts_with(p))
        || (t.chars().all(|c| c.is_uppercase() || c.is_whitespace() || c.is_ascii_punctuation() || c.is_ascii_digit())
            && t.chars().filter(|c| c.is_alphabetic()).count() >= 3
            && t.chars().filter(|c| c.is_alphabetic()).count() <= 40)
}

pub fn load_txt(path: &Path) -> Result<Document, String> {
    let s = read(path)?;
    let has_blank_lines = s.contains("\n\n");
    // The file's typical hard-wrap width (90th percentile of line lengths).
    let mut lens: Vec<usize> = s.lines().map(|l| l.trim().chars().count()).filter(|&n| n > 0).collect();
    lens.sort_unstable();
    let wrap_width = lens.get(lens.len() * 9 / 10).copied().unwrap_or(70).max(1) as f32;
    let mut blocks: Vec<Block> = Vec::new();
    let paragraphs: Vec<String> = if has_blank_lines {
        s.split("\n\n")
            .map(|p| p.trim_matches('\n').to_string())
            .filter(|p| !p.trim().is_empty())
            .collect()
    } else {
        s.lines().map(|l| l.to_string()).filter(|l| !l.trim().is_empty()).collect()
    };
    for p in paragraphs {
        let single_line = !p.contains('\n');
        if single_line && is_chapter_line(&p) {
            blocks.push(Block::heading(2, p.trim()));
            continue;
        }
        // Preserve deliberate short line breaks (poetry); join hard-wrapped prose lines.
        let lines: Vec<&str> = p.lines().collect();
        let deliberate = lines.len() > 1
            && lines[..lines.len() - 1]
                .iter()
                .all(|l| (l.trim().chars().count() as f32) < wrap_width * 0.75);
        let text = if deliberate {
            lines.iter().map(|l| l.trim()).collect::<Vec<_>>().join("\n")
        } else {
            lines.iter().map(|l| l.trim()).collect::<Vec<_>>().join(" ")
        };
        blocks.push(Block::para(text));
    }
    let has_headings = blocks.iter().any(|b| matches!(b.kind, BlockKind::Heading(_)));
    let chapters = if has_headings {
        super::split_by_headings(blocks, 2, "Part")
    } else {
        vec![Chapter::new("Text".into(), blocks)]
    };
    doc(chapters)
}

/// Minimal inline markdown: **bold**, *italic*/_italic_, `code`, [link](url)
fn inline_md(s: &str) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let (mut bold, mut italic, mut code) = (false, false, false);
    let mut cur = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    let push = |cur: &mut String, spans: &mut Vec<Span>, b, it, c| {
        if !cur.is_empty() {
            spans.push(Span {
                text: std::mem::take(cur),
                bold: b,
                italic: it,
                mono: c,
            });
        }
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '`' {
            push(&mut cur, &mut spans, bold, italic, code);
            code = !code;
            i += 1;
            continue;
        }
        if code {
            cur.push(c);
            i += 1;
            continue;
        }
        if (c == '*' || c == '_') && chars.get(i + 1) == Some(&c) {
            push(&mut cur, &mut spans, bold, italic, code);
            bold = !bold;
            i += 2;
            continue;
        }
        if c == '*' || (c == '_' && (i == 0 || !chars[i - 1].is_alphanumeric())) || (c == '_' && italic) {
            push(&mut cur, &mut spans, bold, italic, code);
            italic = !italic;
            i += 1;
            continue;
        }
        if c == '[' {
            if let Some(close) = chars[i..].iter().position(|&x| x == ']') {
                let close = i + close;
                if chars.get(close + 1) == Some(&'(') {
                    if let Some(end) = chars[close..].iter().position(|&x| x == ')') {
                        cur.extend(&chars[i + 1..close]);
                        i = close + end + 1;
                        continue;
                    }
                }
            }
        }
        if c == '!' && chars.get(i + 1) == Some(&'[') {
            i += 1;
            continue;
        }
        cur.push(c);
        i += 1;
    }
    push(&mut cur, &mut spans, bold, italic, code);
    spans
}

pub fn load_md(path: &Path) -> Result<Document, String> {
    let s = read(path)?;
    let mut blocks: Vec<Block> = Vec::new();
    let mut para: Vec<String> = Vec::new();
    let mut in_code = false;
    let mut code = String::new();
    let flush = |para: &mut Vec<String>, blocks: &mut Vec<Block>| {
        if !para.is_empty() {
            let text = para.join(" ");
            blocks.push(Block {
                kind: BlockKind::Paragraph,
                spans: inline_md(&text),
            });
            para.clear();
        }
    };
    for line in s.lines() {
        if line.trim_start().starts_with("```") {
            if in_code {
                blocks.push(Block {
                    kind: BlockKind::Pre,
                    spans: vec![Span {
                        text: code.trim_end().to_string(),
                        ..Default::default()
                    }],
                });
                code.clear();
            } else {
                flush(&mut para, &mut blocks);
            }
            in_code = !in_code;
            continue;
        }
        if in_code {
            code.push_str(line);
            code.push('\n');
            continue;
        }
        let t = line.trim();
        if t.is_empty() {
            flush(&mut para, &mut blocks);
            continue;
        }
        if t.starts_with('#') {
            flush(&mut para, &mut blocks);
            let level = t.chars().take_while(|&c| c == '#').count().min(6) as u8;
            let text = t[level as usize..].trim().trim_end_matches('#').trim();
            blocks.push(Block {
                kind: BlockKind::Heading(level),
                spans: inline_md(text),
            });
        } else if t == "---" || t == "***" || t == "___" {
            flush(&mut para, &mut blocks);
            blocks.push(Block {
                kind: BlockKind::Rule,
                spans: vec![],
            });
        } else if let Some(q) = t.strip_prefix('>') {
            flush(&mut para, &mut blocks);
            blocks.push(Block {
                kind: BlockKind::Quote,
                spans: inline_md(q.trim()),
            });
        } else if let Some(li) = t
            .strip_prefix("- ")
            .or_else(|| t.strip_prefix("* "))
            .or_else(|| t.strip_prefix("+ "))
        {
            flush(&mut para, &mut blocks);
            blocks.push(Block {
                kind: BlockKind::ListItem,
                spans: inline_md(li),
            });
        } else if t.split_once(". ").map(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).unwrap_or(false) {
            flush(&mut para, &mut blocks);
            blocks.push(Block {
                kind: BlockKind::ListItem,
                spans: inline_md(t),
            });
        } else {
            para.push(t.to_string());
        }
    }
    flush(&mut para, &mut blocks);
    doc(super::split_by_headings(blocks, 2, "Section"))
}

pub fn load_html(path: &Path) -> Result<Document, String> {
    let s = read(path)?;
    let parsed = html::parse(&s, html::Dialect::Html, &|_| None);
    doc(super::split_by_headings(parsed.blocks, 2, "Section"))
}

pub fn read_meta_html(path: &Path) -> Meta {
    let Ok(s) = read(path) else { return Meta::default() };
    let parsed = html::parse(&s, html::Dialect::Html, &|_| None);
    Meta {
        title: parsed.title,
        ..Default::default()
    }
}
