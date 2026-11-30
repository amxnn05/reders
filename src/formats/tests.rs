use std::io::Write;
use std::path::PathBuf;

use super::*;
use crate::model::Format;

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("reders-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn make_epub(path: &PathBuf) {
    let f = std::fs::File::create(path).unwrap();
    let mut z = zip::ZipWriter::new(f);
    let o = zip::write::SimpleFileOptions::default();
    let files: &[(&str, &str)] = &[
        ("mimetype", "application/epub+zip"),
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
        ),
        (
            "OEBPS/content.opf",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
 <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
  <dc:title>The Quiet Sea</dc:title><dc:creator>Ada Lin</dc:creator><dc:creator>Bo Chen</dc:creator>
  <dc:description>&lt;p&gt;A &lt;b&gt;calm&lt;/b&gt; story.&lt;/p&gt;</dc:description>
  <dc:language>en</dc:language><dc:date>2019-04-01</dc:date>
 </metadata>
 <manifest>
  <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
  <item id="c0" href="text/cover.xhtml" media-type="application/xhtml+xml"/>
  <item id="c1" href="text/ch%201.xhtml" media-type="application/xhtml+xml"/>
  <item id="c2" href="text/ch2.xhtml" media-type="application/xhtml+xml"/>
 </manifest>
 <spine><itemref idref="c0"/><itemref idref="c1"/><itemref idref="c2"/></spine>
</package>"#,
        ),
        (
            "OEBPS/nav.xhtml",
            r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="toc"><ol><li><a href="text/ch%201.xhtml">One</a><ol><li><a href="text/ch%201.xhtml#deep">One, part two</a></li></ol></li><li><a href="text/ch2.xhtml">Two</a></li></ol></nav></body></html>"#,
        ),
        ("OEBPS/text/cover.xhtml", "<html><body><div></div></body></html>"),
        (
            "OEBPS/text/ch 1.xhtml",
            r#"<html><head><title>x</title><style>p{}</style></head><body>
<h1>Chapter One</h1>
<p>It was a <em>quiet</em> night &mdash; the sea   was&nbsp;calm &amp; still.</p>
<p>Second<br/>line.</p>
<blockquote><p>A quote.</p></blockquote>
<h2 id="deep">Part two</h2>
<ul><li>apples</li><li>pears</li></ul>
<hr/>
<p>Code: <code>x = 1</code> and <strong>bold</strong>.</p>
</body></html>"#,
        ),
        ("OEBPS/text/ch2.xhtml", "<html><body><h1>Chapter Two</h1><p>The end.</p></body></html>"),
    ];
    for (name, data) in files {
        z.start_file(*name, o).unwrap();
        z.write_all(data.as_bytes()).unwrap();
    }
    z.finish().unwrap();
}

#[test]
fn epub_meta_and_structure() {
    let p = tmp("book.epub");
    make_epub(&p);
    let m = read_meta(&p, Format::Epub);
    assert_eq!(m.title.as_deref(), Some("The Quiet Sea"));
    assert_eq!(m.author.as_deref(), Some("Ada Lin, Bo Chen"));
    assert_eq!(m.description.as_deref(), Some("A calm story."));
    assert_eq!(m.year.as_deref(), Some("2019"));

    let d = load(&p, Format::Epub, false).unwrap();
    let Content::Text(ch) = &d.content else { panic!() };
    assert_eq!(ch.len(), 2, "empty cover chapter should be dropped");
    assert_eq!(ch[0].title, "One");
    let b = &ch[0].blocks;
    assert_eq!(b[0].kind, BlockKind::Heading(1));
    assert_eq!(b[1].plain(), "It was a quiet night — the sea was calm & still.");
    assert!(b[1].spans.iter().any(|s| s.italic && s.text == "quiet"));
    assert_eq!(b[2].plain(), "Second\nline.");
    assert_eq!(b[3].kind, BlockKind::Quote);
    assert_eq!(b[4].kind, BlockKind::Heading(2));
    assert_eq!(b[5].kind, BlockKind::ListItem);
    assert_eq!(b[7].kind, BlockKind::Rule);
    assert!(b[8].spans.iter().any(|s| s.mono && s.text == "x = 1"));
    assert!(b[8].spans.iter().any(|s| s.bold && s.text == "bold"));

    assert_eq!(d.toc.len(), 3);
    assert_eq!((d.toc[1].chapter, d.toc[1].block, d.toc[1].level), (0, 4, 1));
    assert_eq!(d.toc[2].chapter, 1);
}

#[test]
fn markdown_and_text() {
    let p = tmp("notes.md");
    std::fs::write(&p, "# Title\n\nSome **bold** and *it*.\n\n- one\n- two\n\n```\ncode\n```\n\n## Next\n\nMore text\nwrapped.\n").unwrap();
    let d = load(&p, Format::Markdown, false).unwrap();
    let Content::Text(ch) = &d.content else { panic!() };
    assert_eq!(ch.len(), 2);
    assert!(ch[0].blocks[1].spans.iter().any(|s| s.bold && s.text == "bold"));
    assert_eq!(ch[1].blocks[1].plain(), "More text wrapped.");

    let p = tmp("novel.txt");
    std::fs::write(&p, "CHAPTER I\n\nIt was the best of times,\nit was the worst of times.\n\nCHAPTER II\n\nAnother part.\n").unwrap();
    let d = load(&p, Format::Txt, false).unwrap();
    let Content::Text(ch) = &d.content else { panic!() };
    assert_eq!(ch.len(), 2);
    assert_eq!(ch[0].title, "CHAPTER I");
    assert_eq!(ch[0].blocks[1].plain(), "It was the best of times, it was the worst of times.");
}

#[test]
fn fb2_parsing() {
    let p = tmp("book.fb2");
    std::fs::write(
        &p,
        r##"<?xml version="1.0" encoding="utf-8"?><FictionBook xmlns:l="http://www.w3.org/1999/xlink"><description><title-info><author><first-name>Leo</first-name><last-name>Tolstoy</last-name></author><book-title>Short</book-title><coverpage><image l:href="#c.png"/></coverpage></title-info></description>
<body><section><title><p>Part 1</p></title><p>Hello <emphasis>world</emphasis>.</p></section><section><title><p>Part 2</p></title><p>Bye.</p></section></body></FictionBook>"##,
    )
    .unwrap();
    let m = read_meta(&p, Format::Fb2);
    assert_eq!(m.title.as_deref(), Some("Short"));
    assert_eq!(m.author.as_deref(), Some("Leo Tolstoy"));
    let d = load(&p, Format::Fb2, false).unwrap();
    let Content::Text(ch) = &d.content else { panic!() };
    assert_eq!(ch.len(), 2);
    assert_eq!(ch[0].title, "Part 1");
    assert!(ch[0].blocks[1].spans.iter().any(|s| s.italic && s.text == "world"));
}

#[test]
fn pdf_reflow() {
    let blocks = pdf::reflow("This is a long line of text that wraps over to the\nnext line and ends here.\nShort.\n\nNew para-\ngraph here.");
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[2].plain(), "New paragraph here.");
}

#[test]
fn entities_and_join() {
    assert_eq!(html::decode_entities("a&amp;b &#233; &#x41; &bogus; &"), "a&b é A &bogus; &");
    assert_eq!(epub::join("OEBPS/text", "../img/a%20b.png#x"), "OEBPS/img/a b.png");
}
