//! What goes on the clipboard: Markdown, plain text, or HTML.
use crate::buffer::Buffer;
use crate::inline;
use crate::rows::{GroupKind, Kind, Marker, Row};
use std::ops::Range;

fn clip(a: &Range<usize>, b: &Range<usize>) -> Range<usize> {
    let start = a.start.max(b.start).min(a.end);
    start..a.end.min(b.end).max(start)
}

fn rows(b: &Buffer, range: &Range<usize>) -> (usize, usize) {
    (b.doc().row_at(range.start), b.doc().row_at(range.end))
}

/// Part of a line, with the symbols of formatting that the cut goes through.
fn whole_marks(text: &str, line: &Range<usize>, range: &Range<usize>) -> String {
    let base = line.start;
    let part = clip(line, range);
    let (mut open, mut close) = (String::new(), String::new());
    let (mut start, mut end) = (part.start, part.end);
    let mut wraps = inline::parse(&text[line.clone()]).wraps;
    wraps.sort_by_key(|w| (w.outer.start, std::cmp::Reverse(w.outer.end)));
    for w in wraps.iter().filter(|w| w.outer != w.inner) {
        let outer = w.outer.start + base..w.outer.end + base;
        let inner = w.inner.start + base..w.inner.end + base;
        if part.start >= inner.end || part.end <= inner.start {
            continue;
        }
        if part.start > outer.start {
            open.push_str(&text[outer.start..inner.start]);
            start = start.max(inner.start);
        }
        if part.end < outer.end {
            close.insert_str(0, &text[inner.end..outer.end]);
            end = end.min(inner.end);
        }
    }
    format!("{open}{}{close}", &text[start..end.max(start)])
}

fn is_inline(row: &Row) -> bool {
    matches!(row.kind, Kind::Text | Kind::Heading(_) | Kind::Empty)
}

pub fn markdown(b: &Buffer, range: Range<usize>) -> String {
    if range.is_empty() {
        return String::new();
    }
    let text = b.text();
    let (first, last) = rows(b, &range);
    let row = &b.doc().rows[first];
    if first == last {
        if let Kind::Table { .. } = row.kind {
            let cells = row.cells();
            let hit: Vec<_> = cells.iter().filter(|c| c.end >= range.start && c.start <= range.end).collect();
            return match hit[..] {
                [cell] => whole_marks(text, cell, &range),
                _ => text[row.range.clone()].to_string(),
            };
        }
        if is_inline(row) {
            let part = whole_marks(text, &row.content, &range);
            let whole = range.start <= row.content.start && range.end >= row.content.end;
            return if whole { format!("{}{part}", &text[row.quote_end..row.content.start]) } else { part };
        }
        return text[range].to_string();
    }
    let tail = &b.doc().rows[last];
    let from = if range.start <= row.content.start || !is_inline(row) { row.range.start } else { range.start };
    let mut out = String::new();
    if is_inline(row) {
        if from == row.range.start {
            out.push_str(&text[from..row.content.start]);
        }
        out.push_str(&whole_marks(text, &row.content, &range));
    } else {
        out.push_str(&text[from..row.range.end]);
    }
    out.push_str(&text[row.range.end..tail.range.start]);
    if is_inline(tail) {
        out.push_str(&text[tail.range.start..tail.content.start]);
        out.push_str(&whole_marks(text, &tail.content, &range));
    } else {
        out.push_str(&text[tail.range.clone()]);
    }
    out
}

/// The selection without Markdown symbols.
pub fn plain(b: &Buffer, range: Range<usize>) -> String {
    if range.is_empty() {
        return String::new();
    }
    let text = b.text();
    let (first, last) = rows(b, &range);
    let line = |stretch: &Range<usize>| {
        let part = clip(stretch, &range);
        let local = part.start - stretch.start..part.end - stretch.start;
        let source = &text[stretch.clone()];
        inline::parse(source).plain(source, local)
    };
    let mut out: Vec<String> = vec![];
    for i in first..=last {
        let row = &b.doc().rows[i];
        let front = b.doc().group_of(row).is_some_and(|g| g.kind == GroupKind::Front);
        let body = match &row.kind {
            Kind::Fence | Kind::Rule => continue,
            Kind::Code if front && first != last => continue,
            Kind::Gap | Kind::Empty => {
                if out.last().is_some_and(|l| !l.is_empty()) {
                    out.push(String::new());
                }
                continue;
            }
            Kind::Code => text[clip(&row.content, &range)].to_string(),
            Kind::Image { alt, .. } => {
                if alt.is_empty() {
                    continue;
                }
                alt.clone()
            }
            Kind::Table { cells, .. } => cells
                .iter()
                .map(|r| r.iter().filter(|c| c.end >= range.start && c.start <= range.end).map(line).collect::<Vec<_>>())
                .filter(|r| !r.is_empty())
                .map(|r| r.join("\t").replace("<br>", " "))
                .collect::<Vec<_>>()
                .join("\n"),
            Kind::Text | Kind::Heading(_) => {
                let body = line(&row.content);
                body.trim_end_matches([' ', '\\']).to_string()
                    + if first == last && body.ends_with(' ') { " " } else { "" }
            }
        };
        let started = range.start <= row.content.start;
        if first == last || row.depth == 0 || !started {
            out.push(body);
            continue;
        }
        let pad = "  ".repeat(row.depth - 1);
        out.push(match &row.marker {
            Some(Marker::Bullet) => format!("{pad}• {body}"),
            Some(Marker::Number(n)) => format!("{pad}{n}. {body}"),
            Some(Marker::Task(on, _)) => format!("{pad}{} {body}", if *on { '☑' } else { '☐' }),
            None => format!("{pad}  {body}"),
        });
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

/// The selection as HTML, for apps that keep headings, bold and lists.
pub fn html(b: &Buffer, range: Range<usize>) -> String {
    to_html(&markdown(b, range))
}

pub fn to_html(markdown: &str) -> String {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, html};
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_WIKILINKS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut out = String::new();
    let events = Parser::new_ext(markdown, options).map(|e| match e {
        Event::SoftBreak => Event::HardBreak,
        // Raw HTML in a note is shown as text, so that a paste can't run it.
        Event::Html(h) | Event::InlineHtml(h) if !h.trim().eq_ignore_ascii_case("<br>") => Event::Text(h),
        Event::Start(Tag::HtmlBlock) => Event::Start(Tag::Paragraph),
        Event::End(TagEnd::HtmlBlock) => Event::End(TagEnd::Paragraph),
        e => e,
    });
    html::push_html(&mut out, events);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn both(src: &str, from: &str, to: &str) -> (String, String) {
        let b = Buffer::new(src);
        let range = src.find(from).unwrap()..src.rfind(to).unwrap() + to.len();
        (markdown(&b, range.clone()), plain(&b, range))
    }

    #[test]
    fn whole_note() {
        let src = "# Title\n\nSome **bold** and [a link](https://x.y).\n\n- one\n  - two\n- [x] done\n1. first\n\n> quote\n\n```rs\nlet a = 1;\n```\n\n| a | b |\n|---|---|\n| 1 | *2* |\n";
        let mut b = Buffer::new(src);
        b.select_all();
        assert_eq!(markdown(&b, b.selection()), src.trim_end());
        assert_eq!(
            plain(&b, b.selection()),
            "Title\n\nSome bold and a link.\n\n• one\n  • two\n☑ done\n1. first\n\nquote\n\nlet a = 1;\n\na\tb\n1\t2"
        );
    }

    #[test]
    fn parts() {
        assert_eq!(both("a **bold word** c", "word", "c"), ("**word** c".into(), "word c".into()));
        assert_eq!(both("- one two", "two", "two"), ("two".into(), "two".into()));
        assert_eq!(both("## Head", "Head", "Head"), ("## Head".into(), "Head".into()));
        assert_eq!(both("## Head", "ea", "ea"), ("ea".into(), "ea".into()));
        assert_eq!(both("- one\n- two", "ne", "tw"), ("ne\n- tw".into(), "ne\n• tw".into()));
        assert_eq!(both("| a | b |\n|---|---|\n| c | d |", "d", "d"), ("d".into(), "d".into()));
    }

    #[test]
    fn html_is_safe_and_rich() {
        let b = Buffer::new("# A\n\n**b** <script>x</script>");
        let h = html(&b, 2..b.text().len());
        assert!(h.contains("<h1>A</h1>") && h.contains("<strong>b</strong>") && !h.contains("<script>"), "{h}");
    }
}
