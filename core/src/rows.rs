//! Splits a document into rows, one per source line. Tables are one row.
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Marker {
    Bullet,
    Number(u64),
    /// Checked or not, with the offset of the character between the brackets.
    Task(bool, usize),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Kind {
    Text,
    Heading(u8),
    /// First or last line of a group.
    Fence,
    Code,
    Rule,
    Image { alt: String, url: String },
    Table { aligns: Vec<Align>, cells: Vec<Vec<Range<usize>>> },
    /// An empty paragraph the user can type in.
    Empty,
    /// A line that only separates blocks. It has no caret position.
    Gap,
}

#[derive(Clone, PartialEq, Debug)]
pub enum GroupKind {
    Code(String),
    Math,
    Front,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Group {
    pub kind: GroupKind,
    pub range: Range<usize>,
    /// The lines between the fences.
    pub body: Range<usize>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    /// The line, without its line break.
    pub range: Range<usize>,
    /// The part the user edits, after quote marks, indents and list markers.
    pub content: Range<usize>,
    pub kind: Kind,
    pub quote: usize,
    /// End of the quote marks.
    pub quote_end: usize,
    /// List depth; 0 is outside any list.
    pub depth: usize,
    pub marker: Option<Marker>,
    pub group: Option<usize>,
}

impl Row {
    pub fn cells(&self) -> Vec<Range<usize>> {
        match &self.kind {
            Kind::Table { cells, .. } => cells.iter().flatten().cloned().collect(),
            _ => vec![],
        }
    }
}

#[derive(Clone, Default, Debug)]
pub struct Doc {
    pub rows: Vec<Row>,
    pub groups: Vec<Group>,
}

fn indent_of(s: &str) -> (usize, usize) {
    let (mut cols, mut bytes) = (0, 0);
    for b in s.bytes() {
        match b {
            b' ' => cols += 1,
            b'\t' => cols += 4 - cols % 4,
            _ => break,
        }
        bytes += 1;
    }
    (cols, bytes)
}

fn is_rule(s: &str) -> bool {
    let t: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    t.len() >= 3 && b"-*_".contains(&t[0]) && t.iter().all(|b| *b == t[0])
}

/// Length of the marker with its space, and the marker.
fn list_marker(s: &str) -> Option<(usize, Marker)> {
    let b = s.as_bytes();
    if b.len() >= 2 && b"-*+".contains(&b[0]) && b[1] == b' ' {
        return Some((2, Marker::Bullet));
    }
    let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if (1..=9).contains(&digits)
        && matches!(b.get(digits), Some(b'.' | b')'))
        && b.get(digits + 1) == Some(&b' ')
    {
        return Some((digits + 2, Marker::Number(s[..digits].parse().ok()?)));
    }
    None
}

fn fence(s: &str) -> Option<(&str, &str)> {
    let c = s.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let len = s.len() - s.trim_start_matches(c).len();
    let info = s[len..].trim();
    (len >= 3 && !(c == '`' && info.contains('`'))).then_some((&s[..len], info))
}

fn cells_of(line: &str, base: usize) -> Vec<Range<usize>> {
    let start = line.len() - line.trim_start().len();
    let trimmed = line.trim();
    let mut from = start + usize::from(trimmed.starts_with('|'));
    let end = start + trimmed.len();
    let mut cells = vec![];
    let (mut escaped, mut code) = (false, false);
    let mut push = |a: usize, b: usize| {
        let raw = &line[a..b];
        let lead = raw.len() - raw.trim_start().len();
        let text = raw.trim();
        // An empty cell keeps its caret one space in, when there is room.
        let s = a + if text.is_empty() { lead.min(1) } else { lead };
        cells.push(base + s..base + s + text.len());
    };
    for (i, c) in line.char_indices().filter(|(i, _)| *i >= start && *i < end) {
        if i < from {
            continue;
        }
        match c {
            '\\' => {
                escaped = !escaped;
                continue;
            }
            '`' if !escaped => code = !code,
            '|' if !escaped && !(code && line[i + 1..end].contains('`')) => {
                push(from, i);
                from = i + 1;
            }
            _ => {}
        }
        escaped = false;
    }
    if from < end {
        push(from, end);
    }
    cells
}

/// The trimmed cells of one table line.
pub fn split_cells(line: &str) -> Vec<String> {
    cells_of(line, 0).into_iter().map(|r| line[r].to_string()).collect()
}

fn table_aligns(line: &str) -> Option<Vec<Align>> {
    if !line.contains('|') || !line.contains('-') {
        return None;
    }
    let inner = line.trim().trim_start_matches('|').trim_end_matches('|');
    inner
        .split('|')
        .map(|c| {
            let c = c.trim();
            let core = c.trim_matches(':');
            if core.is_empty() || !core.bytes().all(|b| b == b'-') {
                return None;
            }
            Some(match (c.starts_with(':'), c.ends_with(':')) {
                (true, true) => Align::Center,
                (false, true) => Align::Right,
                _ => Align::Left,
            })
        })
        .collect()
}

/// `![alt](url)` alone on a line.
fn sole_image(s: &str) -> Option<(String, String)> {
    let rest = s.trim().strip_prefix("![")?;
    let (alt, rest) = rest.split_once("](")?;
    let url = rest.strip_suffix(')')?;
    if alt.contains('[') || url.contains("](") {
        return None;
    }
    let url = url.split(" \"").next()?.trim().trim_matches(['<', '>']);
    Some((alt.to_string(), url.to_string()))
}

struct Line {
    range: Range<usize>,
    quote: usize,
    body: usize,
}

fn split_lines(src: &str) -> Vec<Line> {
    let mut lines = vec![];
    let mut start = 0;
    for part in src.split('\n') {
        let end = start + part.trim_end_matches('\r').len();
        let (mut quote, mut body) = (0, start);
        loop {
            let (cols, bytes) = indent_of(&src[body..end]);
            if cols > 3 || src.as_bytes().get(body + bytes) != Some(&b'>') || body + bytes >= end {
                break;
            }
            body += bytes + 1;
            quote += 1;
            if body < end && src.as_bytes()[body] == b' ' {
                body += 1;
            }
        }
        lines.push(Line { range: start..end, quote, body });
        start += part.len() + 1;
    }
    lines
}

pub fn parse(src: &str) -> Doc {
    let lines = split_lines(src);
    let mut doc = Doc::default();
    // Content columns of the open list items, for the current quote level.
    let mut lists: Vec<usize> = vec![];
    let mut quote = 0;
    let mut i = 0;

    while i < lines.len() {
        let line = &lines[i];
        if line.quote != quote {
            quote = line.quote;
            lists.clear();
        }
        let body = &src[line.body..line.range.end];
        let row = |kind, content: Range<usize>, depth, marker, group| Row {
            range: line.range.clone(),
            content,
            kind,
            quote: line.quote,
            quote_end: line.body,
            depth,
            marker,
            group,
        };

        if i == 0
            && body == "---"
            && let Some(close) = (1..lines.len()).find(|j| &src[lines[*j].range.clone()] == "---")
        {
            push_group(&mut doc, &lines, 0, close, GroupKind::Front, 0, 0);
            i = close + 1;
            continue;
        }
        if body.trim().is_empty() {
            let mut row = row(Kind::Gap, line.range.end..line.range.end, 0, None, None);
            // Keep the depth so that text after a blank line stays in its item.
            row.depth = 0;
            doc.rows.push(row);
            i += 1;
            continue;
        }

        let (mut cols, bytes) = indent_of(body);
        let mut at = line.body + bytes;
        let after_blank = doc.rows.last().is_none_or(|r| r.kind == Kind::Gap);
        let text = &src[at..line.range.end];
        let starts_block = list_marker(text).is_some()
            || text.starts_with('#')
            || fence(text).is_some()
            || is_rule(text);
        let lazy = !after_blank
            && !starts_block
            && doc.rows.last().is_some_and(|r| r.kind == Kind::Text && r.quote == line.quote);
        if !lazy {
            while lists.last().is_some_and(|c| cols < *c) {
                lists.pop();
            }
        }

        // Four or more extra spaces after a blank line make a code line.
        let base = lists.last().copied().unwrap_or(0);
        if after_blank && cols >= base + 4 && list_marker(text).is_none() {
            let start = line.body + (base + 4).min(bytes);
            doc.rows.push(row(Kind::Code, start..line.range.end, lists.len(), None, None));
            i += 1;
            continue;
        }

        if let Some((mark, info)) = fence(text) {
            let close = (i + 1..lines.len())
                .take_while(|j| lines[*j].quote >= line.quote)
                .find(|j| {
                    let t = src[lines[*j].body..lines[*j].range.end].trim();
                    t.len() >= mark.len() && t.bytes().all(|b| b == mark.as_bytes()[0])
                });
            let last = close.unwrap_or_else(|| {
                (i + 1..lines.len())
                    .take_while(|j| lines[*j].quote >= line.quote)
                    .last()
                    .unwrap_or(i)
            });
            let kind = GroupKind::Code(info.to_string());
            push_group(&mut doc, &lines, i, last, kind, lists.len(), cols);
            if close.is_none() && last > i {
                doc.rows.last_mut().unwrap().kind = Kind::Code;
                let g = doc.groups.last_mut().unwrap();
                g.body.end = g.range.end;
            }
            i = last + 1;
            continue;
        }
        if text.trim_end() == "$$"
            && let Some(close) = (i + 1..lines.len())
                .find(|j| src[lines[*j].body..lines[*j].range.end].trim() == "$$")
        {
            push_group(&mut doc, &lines, i, close, GroupKind::Math, lists.len(), cols);
            i = close + 1;
            continue;
        }

        if is_rule(text) && !(text.starts_with('-') && lazy_setext(&doc, line)) {
            lists.clear();
            doc.rows.push(row(Kind::Rule, at..line.range.end, 0, None, None));
            i += 1;
            continue;
        }

        // Underlined headings
        let under = text.trim_end();
        if under.len() >= 3
            && (under.bytes().all(|b| b == b'=') || under.bytes().all(|b| b == b'-'))
            && lazy_setext(&doc, line)
        {
            let level = if under.starts_with('=') { 1 } else { 2 };
            doc.rows.last_mut().unwrap().kind = Kind::Heading(level);
            doc.rows.push(row(Kind::Gap, line.range.end..line.range.end, 0, None, None));
            i += 1;
            continue;
        }

        let mut marker = None;
        if let Some((len, m)) = list_marker(text) {
            at += len;
            cols += len;
            lists.push(cols);
            marker = Some(m);
            let rest = &src[at..line.range.end];
            let b = rest.as_bytes();
            if b.len() >= 3 && b[0] == b'[' && b[2] == b']' && matches!(b[1], b' ' | b'x' | b'X') && matches!(b.get(3), None | Some(b' ')) {
                marker = Some(Marker::Task(b[1] != b' ', at + 1));
                at += (rest.len()).min(4);
            }
        }
        let depth = lists.len();
        let content = at..line.range.end;
        let text = &src[content.clone()];

        let hashes = text.bytes().take_while(|b| *b == b'#').count();
        if (1..=6).contains(&hashes) && text.as_bytes().get(hashes) == Some(&b' ') {
            let kind = Kind::Heading(hashes as u8);
            let start = (content.start + hashes + 1).min(content.end);
            doc.rows.push(row(kind, start..content.end, depth, marker, None));
            i += 1;
            continue;
        }

        if marker.is_none()
            && text.contains('|')
            && let Some(next) = lines.get(i + 1).filter(|n| n.quote == line.quote)
            && let Some(aligns) = table_aligns(&src[next.body..next.range.end])
        {
            let head = cells_of(text, content.start);
            if head.len() == aligns.len() {
                let mut cells = vec![head];
                let mut j = i + 2;
                while let Some(l) = lines.get(j) {
                    let t = &src[l.body..l.range.end];
                    if l.quote != line.quote || t.trim().is_empty() || !t.contains('|') {
                        break;
                    }
                    let mut row = cells_of(t, l.body);
                    row.truncate(aligns.len());
                    cells.push(row);
                    j += 1;
                }
                let mut row = row(Kind::Table { aligns, cells }, content.clone(), depth, None, None);
                row.range.end = lines[j - 1].range.end;
                row.content.end = row.range.end;
                doc.rows.push(row);
                i = j;
                continue;
            }
        }

        let kind = match sole_image(text) {
            Some((alt, url)) => Kind::Image { alt, url },
            None => Kind::Text,
        };
        doc.rows.push(row(kind, content, depth, marker, None));
        i += 1;
    }
    open_empty_rows(src, &mut doc);
    doc
}

fn lazy_setext(doc: &Doc, line: &Line) -> bool {
    doc.rows.last().is_some_and(|r| {
        r.kind == Kind::Text && r.marker.is_none() && r.quote == line.quote && !r.content.is_empty()
    })
}

fn push_group(doc: &mut Doc, lines: &[Line], from: usize, to: usize, kind: GroupKind, depth: usize, strip: usize) {
    let index = doc.groups.len();
    let body = lines[(from + 1).min(to)].range.start
        ..if to > from + 1 { lines[to - 1].range.end } else { lines[(from + 1).min(to)].range.start };
    doc.groups.push(Group { kind, range: lines[from].range.start..lines[to].range.end, body });
    for (n, line) in lines[from..=to].iter().enumerate() {
        let edge = n == 0 || n == to - from;
        let room = line.range.end - line.body;
        let start = line.body + strip.min(room);
        doc.rows.push(Row {
            range: line.range.clone(),
            content: start..line.range.end,
            kind: if edge { Kind::Fence } else { Kind::Code },
            quote: lines[from].quote,
            quote_end: line.body,
            depth,
            marker: None,
            group: Some(index),
        });
    }
}

/// In a run of blank lines, one line separates two paragraphs. Each further
/// pair of lines holds one empty paragraph.
fn open_empty_rows(src: &str, doc: &mut Doc) {
    let n = doc.rows.len();
    let mut i = 0;
    while i < n {
        if doc.rows[i].kind != Kind::Gap || doc.rows[i].range.start > doc.rows[i].range.end {
            i += 1;
            continue;
        }
        let quote = doc.rows[i].quote;
        let blank = |r: &Row| r.kind == Kind::Gap && r.quote == quote;
        let mut end = i;
        while end < n && blank(&doc.rows[end]) {
            end += 1;
        }
        let at_start = i == 0 || doc.rows[i - 1].quote < quote || doc.rows[i - 1].kind == Kind::Gap;
        let at_end = end == n || doc.rows[end].quote < quote;
        // A hard break opens the line below it at once.
        let after_break = i > 0 && doc.rows[i - 1].kind == Kind::Text && src[doc.rows[i - 1].content.clone()].ends_with("  ");
        let first = if at_start || after_break { i } else { i + 1 };
        if after_break {
            doc.rows[i].kind = Kind::Empty;
        }
        for k in (first..end).step_by(2) {
            if k + 1 < end || at_end || (at_start && k == i && at_end) {
                doc.rows[k].kind = Kind::Empty;
            }
        }
        i = end;
    }
}

/// One plain row per line, for showing the source.
pub fn parse_raw(src: &str) -> Doc {
    let mut at = 0;
    let rows = src.split('\n').map(|line| {
        let range = at..at + line.len();
        at = range.end + 1;
        Row { content: range.clone(), quote_end: range.start, range, kind: Kind::Code, quote: 0, depth: 0, marker: None, group: None }
    });
    Doc { rows: rows.collect(), groups: vec![] }
}

impl Doc {
    /// The row that holds `offset`, or the nearest one with a caret position.
    pub fn row_at(&self, offset: usize) -> usize {
        self.rows.partition_point(|r| r.range.start <= offset).saturating_sub(1)
    }

    pub fn group_of(&self, row: &Row) -> Option<&Group> {
        row.group.map(|g| &self.groups[g])
    }

    /// Caret stretches of a row, in order.
    pub fn stretches(&self, row: usize) -> Vec<Range<usize>> {
        let row = &self.rows[row];
        match &row.kind {
            Kind::Gap => vec![],
            Kind::Table { .. } => row.cells(),
            _ => vec![row.content.clone()],
        }
    }

    /// Nearest valid caret position; prefers going `forward` on a tie.
    pub fn snap(&self, offset: usize, forward: bool) -> usize {
        let row = self.row_at(offset);
        let (mut before, mut after) = (None, None);
        for i in (0..=row).rev() {
            for s in self.stretches(i).into_iter().rev() {
                if s.start <= offset && offset <= s.end {
                    return offset;
                }
                if s.end < offset && before.is_none() {
                    before = Some(s.end);
                }
                if s.start > offset {
                    after = Some(s.start);
                }
            }
            if before.is_some() {
                break;
            }
        }
        for i in row + 1..self.rows.len() {
            if after.is_some() {
                break;
            }
            after = self.stretches(i).first().map(|s| s.start);
        }
        match (before, after) {
            (Some(b), Some(a)) => if forward { a } else { b },
            (b, a) => b.or(a).unwrap_or(0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(src: &str) -> Vec<String> {
        parse(src)
            .rows
            .iter()
            .map(|r| {
                let k = match &r.kind {
                    Kind::Table { cells, .. } => format!(
                        "table {:?}",
                        cells.iter().map(|r| r.iter().map(|c| &src[c.clone()]).collect::<Vec<_>>()).collect::<Vec<_>>()
                    ),
                    Kind::Image { url, .. } => format!("image {url}"),
                    k => format!("{k:?} {}", &src[r.content.clone()]),
                };
                let m = match &r.marker {
                    Some(Marker::Task(on, _)) => format!(" task={on}"),
                    Some(Marker::Number(n)) => format!(" n={n}"),
                    Some(Marker::Bullet) => " •".into(),
                    None => String::new(),
                };
                format!("{k}{m} q{} d{}", r.quote, r.depth)
            })
            .collect()
    }

    #[test]
    fn blocks() {
        assert_eq!(
            show("# T\n\nhi\n- a\n  - [x] b\n    more\n3. c\n> q\n> > r\n\n---\n"),
            [
                "Heading(1) T q0 d0", "Gap  q0 d0", "Text hi q0 d0", "Text a • q0 d1",
                "Text b task=true q0 d2", "Text more q0 d2", "Text c n=3 q0 d1", "Text q q1 d0",
                "Text r q2 d0", "Gap  q0 d0", "Rule --- q0 d0", "Gap  q0 d0",
            ]
        );
    }

    #[test]
    fn empty_paragraphs() {
        let kinds = |s: &str| parse(s).rows.iter().map(|r| match r.kind { Kind::Empty => 'E', Kind::Gap => 'g', _ => 't' }).collect::<String>();
        assert_eq!(kinds(""), "E");
        assert_eq!(kinds("a\n"), "tg");
        assert_eq!(kinds("a\n\n"), "tgE");
        assert_eq!(kinds("a\n\n\n"), "tgEg");
        assert_eq!(kinds("a\n\nb"), "tgt");
        assert_eq!(kinds("a\n\n\nb"), "tggt");
        assert_eq!(kinds("a\n\n\n\nb"), "tgEgt");
        assert_eq!(kinds("\n\nb"), "Egt");
    }

    #[test]
    fn code_table_math() {
        assert_eq!(show("```rs\nlet a;\n\n```\nx")[1..4], ["Code let a; q0 d0", "Code  q0 d0", "Fence ``` q0 d0"]);
        assert_eq!(show("| a | b |\n|---|:-:|\n| 1 \\| 2 |  |\n\nz")[0], r#"table [["a", "b"], ["1 \\| 2", ""]] q0 d0"#);
        assert_eq!(show("$$\nx^2\n$$")[1], "Code x^2 q0 d0");
        assert_eq!(show("```\nopen")[1], "Code open q0 d0");
        assert_eq!(show("---\na: 1\n---\nx").len(), 4);
        assert_eq!(show("Title\n===\nx")[0], "Heading(1) Title q0 d0");
    }

    #[test]
    fn crlf() {
        assert_eq!(show("# a\r\n\r\nb"), ["Heading(1) a q0 d0", "Gap  q0 d0", "Text b q0 d0"]);
    }
}
