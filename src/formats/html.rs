//! A forgiving HTML / XHTML / FB2 tokenizer that produces reader blocks.
//! It does not build a DOM; it only tracks the context needed to classify text.

use std::collections::HashMap;

use super::{Block, BlockKind, Span};

#[derive(Clone, Copy, PartialEq)]
pub enum Dialect {
    Html,
    Fb2,
}

pub struct Parsed {
    pub blocks: Vec<Block>,
    pub anchors: HashMap<String, usize>,
    pub images: Vec<String>,
    pub title: Option<String>,
}

struct P<'a> {
    dialect: Dialect,
    blocks: Vec<Block>,
    anchors: HashMap<String, usize>,
    images: Vec<String>,
    spans: Vec<Span>,
    bold: u32,
    italic: u32,
    mono: u32,
    heading: Vec<u8>,
    pre: u32,
    li: u32,
    quote: u32,
    skip: u32,
    section_depth: u32,
    in_title_tag: bool,
    doc_title: String,
    resolve: &'a dyn Fn(&str) -> Option<String>,
}

const SKIP_TAGS: &[&str] = &["script", "style", "head", "noscript", "template", "binary", "description"];

fn is_block_tag(name: &str, d: Dialect) -> bool {
    matches!(
        name,
        "p" | "div" | "section" | "article" | "aside" | "header" | "footer" | "nav" | "main"
            | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "li" | "ul" | "ol" | "dl" | "dt" | "dd"
            | "blockquote" | "pre" | "table" | "tr" | "td" | "th" | "figure" | "figcaption"
            | "body" | "center" | "address" | "caption" | "details" | "summary"
    ) || (d == Dialect::Fb2
        && matches!(
            name,
            "title" | "subtitle" | "epigraph" | "cite" | "poem" | "stanza" | "v" | "text-author"
                | "annotation" | "body"
        ))
}

impl<'a> P<'a> {
    fn has_text(&self) -> bool {
        self.spans.iter().any(|s| !s.text.trim().is_empty())
    }

    fn push_text(&mut self, t: &str) {
        if t.is_empty() {
            return;
        }
        let style = (self.bold > 0, self.italic > 0, self.mono > 0 && self.pre == 0);
        if let Some(last) = self.spans.last_mut() {
            if (last.bold, last.italic, last.mono) == style {
                last.text.push_str(t);
                return;
            }
        }
        self.spans.push(Span {
            text: t.to_string(),
            bold: style.0,
            italic: style.1,
            mono: style.2,
        });
    }

    fn text(&mut self, raw: &str) {
        if self.skip > 0 {
            if self.in_title_tag {
                self.doc_title.push_str(&decode_entities(raw));
            }
            return;
        }
        let decoded = decode_entities(raw);
        if self.pre > 0 {
            self.push_text(&decoded);
            return;
        }
        let mut out = String::with_capacity(decoded.len());
        let mut last_space = self
            .spans
            .last()
            .map(|s| s.text.ends_with([' ', '\n']))
            .unwrap_or(true);
        for c in decoded.chars() {
            if c.is_whitespace() && c != '\u{a0}' {
                if !last_space {
                    out.push(' ');
                    last_space = true;
                }
            } else {
                out.push(c);
                last_space = false;
            }
        }
        self.push_text(&out);
    }

    fn flush(&mut self) {
        if !self.has_text() {
            self.spans.clear();
            return;
        }
        let mut spans = std::mem::take(&mut self.spans);
        if self.pre == 0 {
            if let Some(f) = spans.first_mut() {
                f.text = f.text.trim_start().to_string();
            }
            if let Some(l) = spans.last_mut() {
                l.text = l.text.trim_end().to_string();
            }
            for s in &mut spans {
                s.text = s.text.replace('\u{a0}', " ");
            }
        } else {
            // trim leading/trailing blank lines of preformatted text
            if let Some(f) = spans.first_mut() {
                f.text = f.text.trim_start_matches(['\n', '\r']).to_string();
            }
            if let Some(l) = spans.last_mut() {
                l.text = l.text.trim_end().to_string();
            }
        }
        spans.retain(|s| !s.text.is_empty());
        let kind = if let Some(&l) = self.heading.last() {
            BlockKind::Heading(l)
        } else if self.pre > 0 {
            BlockKind::Pre
        } else if self.li > 0 {
            BlockKind::ListItem
        } else if self.quote > 0 {
            BlockKind::Quote
        } else {
            BlockKind::Paragraph
        };
        self.blocks.push(Block { kind, spans });
    }

    fn open(&mut self, name: &str, attrs: &[(String, String)], self_closing: bool) {
        if self.skip > 0 {
            if SKIP_TAGS.contains(&name) && !self_closing {
                self.skip += 1;
            }
            return;
        }
        if SKIP_TAGS.contains(&name) {
            if !self_closing {
                self.skip += 1;
            }
            return;
        }
        if name == "title" && self.dialect == Dialect::Html {
            if !self_closing {
                self.skip += 1;
                self.in_title_tag = true;
            }
            return;
        }
        if is_block_tag(name, self.dialect) {
            self.flush();
        }
        for (k, v) in attrs {
            if k == "id" || (k == "name" && name == "a") {
                let idx = self.blocks.len();
                self.anchors.entry(v.clone()).or_insert(idx);
            }
        }
        match (name, self.dialect) {
            ("h1", _) | ("h2", _) | ("h3", _) | ("h4", _) | ("h5", _) | ("h6", _) => {
                let l = name[1..].parse().unwrap_or(2);
                if !self_closing {
                    self.heading.push(l);
                }
            }
            ("title", Dialect::Fb2) => {
                if !self_closing {
                    self.heading.push(self.section_depth.clamp(1, 3) as u8);
                }
            }
            ("subtitle", Dialect::Fb2) => {
                if !self_closing {
                    self.heading.push(4);
                }
            }
            ("section", Dialect::Fb2) => self.section_depth += 1,
            ("li", _) | ("dd", _) => {
                if !self_closing {
                    self.li += 1
                }
            }
            ("blockquote", _) | ("epigraph", Dialect::Fb2) | ("cite", Dialect::Fb2) => {
                if !self_closing {
                    self.quote += 1
                }
            }
            ("pre", _) => {
                if !self_closing {
                    self.pre += 1
                }
            }
            ("b", _) | ("strong", _) | ("th", _) => {
                if !self_closing {
                    self.bold += 1
                }
            }
            ("i", _) | ("em", _) | ("emphasis", _) | ("cite", Dialect::Html) | ("var", _) | ("dfn", _) => {
                if !self_closing {
                    self.italic += 1
                }
            }
            ("code", _) | ("tt", _) | ("kbd", _) | ("samp", _) => {
                if !self_closing {
                    self.mono += 1
                }
            }
            ("br", _) => {
                if self.has_text() || self.pre > 0 {
                    self.push_text("\n");
                }
            }
            ("empty-line", Dialect::Fb2) => self.flush(),
            ("hr", _) => {
                self.flush();
                self.blocks.push(Block {
                    kind: BlockKind::Rule,
                    spans: vec![],
                });
            }
            ("img", _) | ("image", _) => {
                let src = attrs
                    .iter()
                    .find(|(k, _)| k == "src" || k == "href" || k.ends_with(":href"))
                    .map(|(_, v)| v.clone());
                if let Some(src) = src {
                    if let Some(key) = (self.resolve)(&src) {
                        self.flush();
                        self.images.push(key.clone());
                        self.blocks.push(Block {
                            kind: BlockKind::Image(key),
                            spans: vec![],
                        });
                    }
                }
            }
            _ => {}
        }
    }

    fn close(&mut self, name: &str) {
        if self.skip > 0 {
            if SKIP_TAGS.contains(&name) || (name == "title" && self.in_title_tag) {
                self.skip -= 1;
                if name == "title" {
                    self.in_title_tag = false;
                }
            }
            return;
        }
        if is_block_tag(name, self.dialect) {
            self.flush();
        }
        let dec = |v: &mut u32| *v = v.saturating_sub(1);
        match (name, self.dialect) {
            ("h1", _) | ("h2", _) | ("h3", _) | ("h4", _) | ("h5", _) | ("h6", _) => {
                self.heading.pop();
            }
            ("title", Dialect::Fb2) | ("subtitle", Dialect::Fb2) => {
                self.heading.pop();
            }
            ("section", Dialect::Fb2) => dec(&mut self.section_depth),
            ("li", _) | ("dd", _) => dec(&mut self.li),
            ("blockquote", _) | ("epigraph", Dialect::Fb2) | ("cite", Dialect::Fb2) => dec(&mut self.quote),
            ("pre", _) => dec(&mut self.pre),
            ("b", _) | ("strong", _) | ("th", _) => dec(&mut self.bold),
            ("i", _) | ("em", _) | ("emphasis", _) | ("cite", Dialect::Html) | ("var", _) | ("dfn", _) => {
                dec(&mut self.italic)
            }
            ("code", _) | ("tt", _) | ("kbd", _) | ("samp", _) => dec(&mut self.mono),
            _ => {}
        }
    }
}

fn find(s: &str, from: usize, pat: &str) -> Option<usize> {
    s.get(from..)?.find(pat).map(|i| i + from)
}

fn find_tag_end(b: &[u8], mut i: usize) -> usize {
    let mut quote: u8 = 0;
    while i < b.len() {
        let c = b[i];
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
        } else if c == b'"' || c == b'\'' {
            quote = c;
        } else if c == b'>' {
            return i;
        }
        i += 1;
    }
    b.len()
}

fn local_name(s: &str) -> String {
    let s = s.rsplit(':').next().unwrap_or(s);
    s.to_ascii_lowercase()
}

fn parse_attrs(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let ks = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' && b[i] != b'/' {
            i += 1;
        }
        if ks == i {
            i += 1;
            continue;
        }
        let key = s[ks..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut val = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i];
                i += 1;
                let vs = i;
                while i < b.len() && b[i] != q {
                    i += 1;
                }
                val = s[vs..i.min(b.len())].to_string();
                i += 1;
            } else {
                let vs = i;
                while i < b.len() && !b[i].is_ascii_whitespace() {
                    i += 1;
                }
                val = s[vs..i].to_string();
            }
        }
        out.push((key, decode_entities(&val)));
    }
    out
}

pub fn parse(src: &str, dialect: Dialect, resolve: &dyn Fn(&str) -> Option<String>) -> Parsed {
    let mut p = P {
        dialect,
        blocks: Vec::new(),
        anchors: HashMap::new(),
        images: Vec::new(),
        spans: Vec::new(),
        bold: 0,
        italic: 0,
        mono: 0,
        heading: Vec::new(),
        pre: 0,
        li: 0,
        quote: 0,
        skip: 0,
        section_depth: 0,
        in_title_tag: false,
        doc_title: String::new(),
        resolve,
    };
    let b = src.as_bytes();
    let mut i = 0;
    let mut text_start = 0;
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        let next = b.get(i + 1).copied().unwrap_or(b' ');
        if !(next.is_ascii_alphabetic() || next == b'/' || next == b'!' || next == b'?') {
            i += 1;
            continue;
        }
        if text_start < i {
            p.text(&src[text_start..i]);
        }
        let rest = &src[i..];
        if rest.starts_with("<!--") {
            i = find(src, i + 4, "-->").map(|j| j + 3).unwrap_or(b.len());
        } else if rest.starts_with("<![CDATA[") {
            let end = find(src, i + 9, "]]>").unwrap_or(b.len());
            p.text(&src[i + 9..end]);
            i = (end + 3).min(b.len());
        } else if next == b'!' || next == b'?' {
            i = find(src, i, ">").map(|j| j + 1).unwrap_or(b.len());
        } else {
            let end = find_tag_end(b, i + 1);
            let inner = src[i + 1..end].trim();
            i = (end + 1).min(b.len());
            if let Some(name) = inner.strip_prefix('/') {
                p.close(&local_name(name.trim()));
            } else {
                let self_closing = inner.ends_with('/');
                let inner = inner.trim_end_matches('/');
                let (name, rest) = match inner.find(|c: char| c.is_whitespace()) {
                    Some(k) => (&inner[..k], &inner[k..]),
                    None => (inner, ""),
                };
                let attrs = parse_attrs(rest);
                let name = local_name(name);
                p.open(&name, &attrs, self_closing);
                if self_closing {
                    // close block-ish self closing tags immediately
                    if matches!(name.as_str(), "p" | "div") {
                        p.flush();
                    }
                }
            }
        }
        text_start = i;
    }
    if text_start < b.len() {
        p.text(&src[text_start..]);
    }
    p.heading.clear();
    p.flush();
    let title = Some(p.doc_title.trim().to_string()).filter(|s| !s.is_empty());
    Parsed {
        blocks: p.blocks,
        anchors: p.anchors,
        images: p.images,
        title,
    }
}

pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let end = rest[..rest.len().min(12)].find(';');
        if let Some(end) = end {
            let ent = &rest[1..end];
            let rep: Option<String> = if let Some(num) = ent.strip_prefix('#') {
                let code = if let Some(hex) = num.strip_prefix(['x', 'X']) {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    num.parse().ok()
                };
                code.and_then(char::from_u32).map(|c| c.to_string())
            } else {
                named_entity(ent).map(|s| s.to_string())
            };
            if let Some(r) = rep {
                out.push_str(&r);
                rest = &rest[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

fn named_entity(e: &str) -> Option<&'static str> {
    Some(match e {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{a0}",
        "mdash" => "—",
        "ndash" => "–",
        "hellip" => "…",
        "lsquo" => "‘",
        "rsquo" => "’",
        "ldquo" => "“",
        "rdquo" => "”",
        "laquo" => "«",
        "raquo" => "»",
        "copy" => "©",
        "reg" => "®",
        "trade" => "™",
        "shy" => "",
        "zwnj" | "zwj" => "",
        "thinsp" | "ensp" | "emsp" => " ",
        "middot" => "·",
        "bull" => "•",
        "deg" => "°",
        "times" => "×",
        "divide" => "÷",
        "sect" => "§",
        "para" => "¶",
        "dagger" => "†",
        "Dagger" => "‡",
        "eacute" => "é",
        "egrave" => "è",
        "ecirc" => "ê",
        "aacute" => "á",
        "agrave" => "à",
        "acirc" => "â",
        "auml" => "ä",
        "ouml" => "ö",
        "uuml" => "ü",
        "Auml" => "Ä",
        "Ouml" => "Ö",
        "Uuml" => "Ü",
        "szlig" => "ß",
        "ccedil" => "ç",
        "ntilde" => "ñ",
        "iacute" => "í",
        "oacute" => "ó",
        "uacute" => "ú",
        "euro" => "€",
        "pound" => "£",
        "yen" => "¥",
        "cent" => "¢",
        "frac12" => "½",
        "frac14" => "¼",
        "frac34" => "¾",
        "prime" => "′",
        "Prime" => "″",
        "larr" => "←",
        "rarr" => "→",
        _ => return None,
    })
}
