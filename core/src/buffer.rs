//! Text, selection, undo, and the edits that understand Markdown.
use crate::inline::{self, Style};
use crate::rows::{self, Doc, GroupKind, Kind, Marker, Row};
use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

#[derive(Clone, Debug)]
struct Edit {
    at: usize,
    old: String,
    new: String,
}

#[derive(Clone, Debug)]
struct Step {
    edits: Vec<Edit>,
    before: (usize, usize),
    after: (usize, usize),
    typing: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Block {
    Text,
    Heading(u8),
    Bullet,
    Number,
    Task,
    Quote,
}

#[derive(Default)]
pub struct Buffer {
    text: String,
    doc: Doc,
    /// Selection: it runs from `anchor` to `head`, where the caret is.
    pub anchor: usize,
    pub head: usize,
    undo: Vec<Step>,
    redo: Vec<Step>,
    open: Option<Step>,
    /// Grows with each change of the text.
    pub version: u64,
    raw: bool,
}

impl Buffer {
    pub fn new(text: &str) -> Self {
        let text = text.replace("\r\n", "\n");
        let doc = rows::parse(&text);
        let start = doc.snap(0, true);
        Buffer { text, doc, anchor: start, head: start, ..Default::default() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn doc(&self) -> &Doc {
        &self.doc
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn row(&self) -> &Row {
        &self.doc.rows[self.doc.row_at(self.head)]
    }

    /// Replaces the text from outside, for example after a change on disk.
    pub fn reload(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n");
        if text == self.text {
            return;
        }
        let head = self.head.min(text.len());
        self.change(false, |b| {
            // Keep the unchanged start and end, so undo stays small.
            let same = b.text.bytes().zip(text.bytes()).take_while(|(a, c)| a == c).count();
            let same = floor(&b.text, same).min(floor(&text, same));
            let tail = b.text[same..].bytes().rev().zip(text[same..].bytes().rev()).take_while(|(a, c)| a == c).count();
            let (mut a, mut c) = (b.text.len() - tail, text.len() - tail);
            while !b.text.is_char_boundary(a) || !text.is_char_boundary(c) {
                a += 1;
                c += 1;
            }
            b.replace(same..a, &text[same..c]);
            b.select(floor(&text, head));
        });
    }

    // ---- change and undo

    fn replace(&mut self, range: Range<usize>, new: &str) {
        if range.is_empty() && new.is_empty() {
            return;
        }
        let old = self.text[range.clone()].to_string();
        self.text.replace_range(range.clone(), new);
        let shift = |p: usize| {
            if p >= range.end {
                p - range.len() + new.len()
            } else {
                p.min(range.start)
            }
        };
        self.anchor = shift(self.anchor);
        self.head = shift(self.head);
        if let Some(step) = &mut self.open {
            step.edits.push(Edit { at: range.start, old, new: new.to_string() });
        }
        self.reparse();
    }

    fn reparse(&mut self) {
        self.version += 1;
        self.doc = if self.raw { rows::parse_raw(&self.text) } else { rows::parse(&self.text) };
    }

    /// In raw mode each line shows its Markdown, and every position is open.
    pub fn set_raw(&mut self, raw: bool) {
        if self.raw != raw {
            self.raw = raw;
            self.reparse();
            self.set_caret(self.head, false);
        }
    }

    pub fn raw(&self) -> bool {
        self.raw
    }

    fn select(&mut self, at: usize) {
        self.anchor = at;
        self.head = at;
    }

    fn change(&mut self, typing: bool, f: impl FnOnce(&mut Self)) {
        let before = (self.anchor, self.head);
        self.open = Some(Step { edits: vec![], before, after: before, typing });
        f(self);
        self.anchor = self.doc.snap(floor(&self.text, self.anchor), true);
        self.head = self.doc.snap(floor(&self.text, self.head), true);
        let mut step = self.open.take().unwrap();
        if step.edits.is_empty() {
            return;
        }
        step.after = (self.anchor, self.head);
        self.redo.clear();
        if typing
            && let Some(last) = self.undo.last_mut()
            && last.typing
            && last.after == step.before
            && let (Some(a), Some(b)) = (last.edits.last(), step.edits.first())
            && !(a.new.ends_with(char::is_whitespace) && !b.new.starts_with(char::is_whitespace))
            && a.new.is_empty() == b.new.is_empty()
        {
            last.edits.extend(step.edits);
            last.after = step.after;
            return;
        }
        self.undo.push(step);
    }

    /// Ends the current run of typing, so the next change is its own undo step.
    pub fn break_undo(&mut self) {
        if let Some(last) = self.undo.last_mut() {
            last.typing = false;
        }
    }

    pub fn undo(&mut self) -> bool {
        let Some(step) = self.undo.pop() else { return false };
        for e in step.edits.iter().rev() {
            self.text.replace_range(e.at..e.at + e.new.len(), &e.old);
        }
        (self.anchor, self.head) = step.before;
        self.redo.push(step);
        self.reparse();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(step) = self.redo.pop() else { return false };
        for e in &step.edits {
            self.text.replace_range(e.at..e.at + e.old.len(), &e.new);
        }
        (self.anchor, self.head) = step.after;
        self.undo.push(step);
        self.reparse();
        true
    }

    // ---- caret

    pub fn set_caret(&mut self, at: usize, extend: bool) {
        self.break_undo();
        self.head = self.doc.snap(floor(&self.text, at.min(self.text.len())), true);
        if !extend {
            self.anchor = self.head;
        }
    }

    pub fn select_range(&mut self, range: Range<usize>) {
        self.set_caret(range.start, false);
        self.set_caret(range.end, true);
    }

    pub fn select_all(&mut self) {
        self.break_undo();
        self.anchor = self.doc.snap(0, true);
        self.head = self.doc.snap(self.text.len(), false);
    }

    fn stretch(&self, at: usize) -> Range<usize> {
        let row = self.doc.row_at(at);
        let all = self.doc.stretches(row);
        all.into_iter().find(|s| s.start <= at && at <= s.end).unwrap_or(at..at)
    }

    pub fn next(&self, at: usize) -> usize {
        let s = self.stretch(at);
        if at < s.end {
            return GraphemeCursor::new(at, self.text.len(), true)
                .next_boundary(&self.text, 0)
                .ok()
                .flatten()
                .unwrap_or(s.end)
                .min(s.end);
        }
        let row = self.doc.row_at(at);
        let within = self.doc.stretches(row).into_iter().find(|s| s.start > at);
        within
            .or_else(|| (row + 1..self.doc.rows.len()).find_map(|r| self.doc.stretches(r).first().cloned()))
            .map_or(at, |s| s.start)
    }

    pub fn prev(&self, at: usize) -> usize {
        let s = self.stretch(at);
        if at > s.start {
            return GraphemeCursor::new(at, self.text.len(), true)
                .prev_boundary(&self.text, 0)
                .ok()
                .flatten()
                .unwrap_or(s.start)
                .max(s.start);
        }
        let row = self.doc.row_at(at);
        let within = self.doc.stretches(row).into_iter().rev().find(|s| s.end < at);
        within
            .or_else(|| (0..row).rev().find_map(|r| self.doc.stretches(r).last().cloned()))
            .map_or(at, |s| s.end)
    }

    pub fn next_word(&self, at: usize) -> usize {
        let s = self.stretch(at);
        if at >= s.end {
            return self.next(at);
        }
        self.text[at..s.end]
            .split_word_bound_indices()
            .find(|(i, w)| *i + w.len() > 0 && !w.trim().is_empty())
            .map_or(s.end, |(i, w)| at + i + w.len())
    }

    pub fn prev_word(&self, at: usize) -> usize {
        let s = self.stretch(at);
        if at <= s.start {
            return self.prev(at);
        }
        self.text[s.start..at]
            .split_word_bound_indices()
            .rev()
            .find(|(_, w)| !w.trim().is_empty())
            .map_or(s.start, |(i, _)| s.start + i)
    }

    pub fn word_at(&self, at: usize) -> Range<usize> {
        let s = self.stretch(at);
        self.text[s.clone()]
            .split_word_bound_indices()
            .map(|(i, w)| s.start + i..s.start + i + w.len())
            .find(|r| r.start <= at && at < r.end || r.end == at && at == s.end)
            .unwrap_or(s)
    }

    pub fn line_at(&self, at: usize) -> Range<usize> {
        self.stretch(at)
    }

    // ---- edits

    /// Offsets of formatting in `row`, moved to the document.
    fn wraps(&self, row: &Row) -> Vec<inline::Wrap> {
        let mut out = vec![];
        for s in self.inline_stretches(row) {
            for mut w in inline::parse(&self.text[s.clone()]).wraps {
                w.outer = w.outer.start + s.start..w.outer.end + s.start;
                w.inner = w.inner.start + s.start..w.inner.end + s.start;
                out.push(w);
            }
        }
        out.retain(|w| w.outer != w.inner);
        out
    }

    fn inline_stretches(&self, row: &Row) -> Vec<Range<usize>> {
        match row.kind {
            Kind::Text | Kind::Heading(_) => vec![row.content.clone()],
            Kind::Table { .. } => row.cells(),
            _ => vec![],
        }
    }

    /// Removes a range but keeps the symbols of formatting it only partly covers.
    fn remove(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        let (first, last) = (self.doc.row_at(range.start), self.doc.row_at(range.end));
        let mut keep: Vec<Range<usize>> = vec![];
        for i in [first, last] {
            let row = &self.doc.rows[i];
            for w in self.wraps(row) {
                let whole = range.start <= w.inner.start && w.inner.end <= range.end;
                let touches = range.start < w.outer.end && w.outer.start < range.end;
                if touches && !whole {
                    keep.push(w.outer.start..w.inner.start);
                    keep.push(w.inner.end..w.outer.end);
                }
            }
        }
        if first == last && matches!(self.doc.rows[first].kind, Kind::Table { .. }) {
            let cells = self.doc.rows[first].cells();
            let hit = cells.iter().filter(|c| c.start <= range.end && range.start <= c.end);
            if hit.clone().count() > 1 {
                let parts: Vec<_> = hit.map(|c| c.start.max(range.start)..c.end.min(range.end)).collect();
                for p in parts.into_iter().rev() {
                    self.replace(p, "");
                }
                return;
            }
        }
        // Formatting that is covered completely goes with its symbols.
        let mut range = range;
        for i in [first, last] {
            for w in self.wraps(&self.doc.rows[i].clone()) {
                if range.start <= w.inner.start && w.inner.end <= range.end {
                    range.start = range.start.min(w.outer.start);
                    range.end = range.end.max(w.outer.end);
                }
            }
        }
        keep.sort_by_key(|r| (r.start, r.end));
        keep.dedup();
        let mut parts = vec![];
        let mut at = range.start;
        for k in keep {
            if k.start > at {
                parts.push(at..k.start.min(range.end));
            }
            at = at.max(k.end);
        }
        if at < range.end {
            parts.push(at..range.end);
        }
        for p in parts.into_iter().rev() {
            self.replace(p, "");
        }
    }

    fn remove_selection(&mut self) {
        let range = self.selection();
        self.remove(range.clone());
        self.select(self.head.min(self.anchor));
    }

    pub fn insert(&mut self, new: &str) {
        let typing = new.chars().count() == 1 && self.selection().is_empty();
        self.change(typing, |b| {
            b.remove_selection();
            let new = b.fit(new);
            let at = b.head;
            b.replace(at..at, &new);
            b.select(at + new.len());
        });
    }

    /// Makes text safe for the place of the caret.
    fn fit(&self, new: &str) -> String {
        let new = new.replace("\r\n", "\n");
        let row = self.row();
        if let Kind::Table { .. } = row.kind {
            let line = new.split('\n').map(str::trim).collect::<Vec<_>>().join(" ");
            let line = if new.contains('\n') { line } else { new };
            return line.replace("\\|", "|").replace('|', "\\|");
        }
        if new.contains('\n') && (row.quote > 0 || row.depth > 0) {
            let prefix = self.continuation(row);
            return new.replace('\n', &format!("\n{prefix}"));
        }
        new
    }

    /// Replaces a range as is. Used for input methods and for replace-in-note.
    pub fn splice(&mut self, range: Range<usize>, new: &str) {
        self.change(true, |b| {
            b.replace(range.clone(), new);
            b.select(range.start + new.len());
        });
    }

    pub fn splice_all(&mut self, ranges: &[Range<usize>], new: &str) {
        self.change(false, |b| {
            for r in ranges.iter().rev() {
                b.replace(r.clone(), new);
            }
        });
    }

    pub fn delete_selection(&mut self) {
        self.change(false, |b| b.remove_selection());
    }

    pub fn backspace(&mut self, word: bool) {
        if !self.selection().is_empty() {
            return self.delete_selection();
        }
        self.change(true, |b| {
            let at = b.head;
            let row = b.doc.row_at(at);
            let line = b.stretch(at);
            if at > line.start {
                let mut from = if word { b.prev_word(at) } else { b.prev(at) };
                from = b.over_symbols(row, from, at);
                let to = from.max(at.min(b.over_symbols_end(row, from, at)));
                b.remove(from..to);
                b.select(b.head.min(from.max(0)).max(from));
                return;
            }
            if matches!(b.doc.rows[row].kind, Kind::Table { .. }) {
                b.select(b.prev(at));
                return;
            }
            if !b.lift(row) {
                b.join_before(row);
            }
        });
    }

    /// If the character before the caret is a hidden symbol, step over it.
    fn over_symbols(&self, row: usize, from: usize, at: usize) -> usize {
        for w in self.wraps(&self.doc.rows[row]) {
            if w.style.link && at > w.inner.end && at <= w.outer.end {
                let end = w.inner.end;
                return if w.inner.is_empty() { w.outer.start } else { self.prev(end) };
            }
        }
        from
    }

    fn over_symbols_end(&self, row: usize, from: usize, at: usize) -> usize {
        for w in self.wraps(&self.doc.rows[row]) {
            if w.style.link && at > w.inner.end && at <= w.outer.end && from < w.inner.end {
                return w.inner.end;
            }
        }
        at
    }

    pub fn delete(&mut self, word: bool) {
        if !self.selection().is_empty() {
            return self.delete_selection();
        }
        self.change(true, |b| {
            let at = b.head;
            let row = b.doc.row_at(at);
            if at < b.stretch(at).end {
                let to = if word { b.next_word(at) } else { b.next(at) };
                b.remove(at..to);
                b.select(at);
                return;
            }
            if matches!(b.doc.rows[row].kind, Kind::Table { .. }) {
                return;
            }
            let next = (row + 1..b.doc.rows.len()).find(|r| b.doc.rows[*r].kind != Kind::Gap);
            if let Some(next) = next {
                match b.doc.rows[next].kind {
                    Kind::Table { .. } | Kind::Fence => {}
                    Kind::Rule | Kind::Image { .. } => {
                        let end = b.doc.rows[next].range.end;
                        b.replace(at..end, "");
                    }
                    _ => {
                        let start = b.doc.rows[next].content.start;
                        b.replace(at..start, "");
                        b.select(at);
                    }
                }
            }
        });
    }

    /// Takes one list, heading or quote mark off the row. False if it has none.
    fn lift(&mut self, index: usize) -> bool {
        let row = self.doc.rows[index].clone();
        if matches!(row.kind, Kind::Code | Kind::Fence) {
            return row.group.is_some() && row.content.start > 0 && self.lift_group(&row);
        }
        if let Kind::Heading(_) = row.kind {
            let mark = self.text[..row.content.start].rfind(|c| c != '#' && c != ' ').map_or(0, |i| i + 1);
            let mark = mark.max(row.quote_end);
            let mark = if row.marker.is_some() { self.marker_end(&row) } else { mark };
            self.replace(mark..row.content.start, "");
            // An underlined heading has its mark on the next line.
            if mark == row.content.start && let Some(next) = self.doc.rows.get(index + 1).cloned() {
                let line = &self.text[next.range.clone()];
                if line.trim().len() >= 3 && line.trim().bytes().all(|b| b == b'=' || b == b'-') {
                    self.replace(next.range.start - 1..next.range.end, "");
                }
            }
            return true;
        }
        if row.marker.is_some() {
            if row.depth > 1 {
                self.shift_row(index, false);
                return true;
            }
            self.replace(row.quote_end..row.content.start, "");
            self.separate(index);
            return true;
        }
        if row.quote > 0 {
            let marks = self.text[row.range.start..row.quote_end].rfind('>').unwrap_or(0) + row.range.start;
            self.replace(marks..row.quote_end, "");
            self.separate(index);
            return true;
        }
        false
    }

    fn lift_group(&mut self, row: &Row) -> bool {
        // Backspace in an empty code block removes the block.
        let group = self.doc.groups[row.group.unwrap()].clone();
        if self.text[group.body.clone()].trim().is_empty() && row.kind == Kind::Code {
            self.replace(group.range.clone(), "");
            self.select(group.range.start);
        }
        true
    }

    fn marker_end(&self, row: &Row) -> usize {
        let line = &self.text[row.quote_end..row.content.start];
        row.quote_end + line.find('#').unwrap_or(line.len())
    }

    /// Puts blank lines around a row that would otherwise join its neighbour.
    fn separate(&mut self, index: usize) {
        let quote = "> ".repeat(self.doc.rows[index].quote);
        let next = self.doc.rows.get(index + 1);
        if next.is_some_and(|n| n.kind == Kind::Text && n.marker.is_none()) {
            let end = self.doc.rows[index].range.end;
            self.replace(end..end, &format!("\n{}", quote.trim_end()));
        }
        if index > 0 && !matches!(self.doc.rows[index - 1].kind, Kind::Gap | Kind::Empty) {
            let start = self.doc.rows[index].range.start;
            self.replace(start..start, &format!("{}\n", quote.trim_end()));
        }
    }

    fn join_before(&mut self, index: usize) {
        let row = self.doc.rows[index].clone();
        let Some(prev) = (0..index).rev().find(|r| self.doc.rows[*r].kind != Kind::Gap) else {
            return;
        };
        let before = self.doc.rows[prev].clone();
        match before.kind {
            Kind::Rule | Kind::Image { .. } if row.kind != Kind::Empty => {
                self.replace(before.range.start..row.range.start, "");
            }
            Kind::Table { .. } | Kind::Fence | Kind::Rule | Kind::Image { .. } => {
                let end = self.doc.stretches(prev).last().map_or(before.range.end, |s| s.end);
                if row.kind == Kind::Empty && row.range.start > 0 {
                    self.replace(before.range.end..row.range.end, "");
                }
                self.select(end);
            }
            _ => {
                let at = before.content.end;
                self.replace(at..row.content.start, "");
                self.select(at);
            }
        }
    }

    /// What the next line needs in front to stay in the same quote and item.
    fn continuation(&self, row: &Row) -> String {
        let quote = &self.text[row.range.start..row.quote_end];
        let mut out = if row.quote > 0 { quote.trim_end().to_string() + " " } else { String::new() };
        if row.depth > 0 {
            let end = if row.marker.is_some() { self.item_text(row) } else { row.content.start };
            out.extend(self.text[row.quote_end..end].chars().map(|_| ' '));
        }
        out
    }

    /// Where the text of a list item starts, before any task brackets.
    fn item_text(&self, row: &Row) -> usize {
        match row.marker {
            Some(Marker::Task(_, mark)) => mark - 1,
            _ if matches!(row.kind, Kind::Heading(_)) => self.marker_end(row),
            _ => row.content.start,
        }
    }

    pub fn enter(&mut self) {
        self.change(false, |b| {
            b.remove_selection();
            let at = b.head;
            let index = b.doc.row_at(at);
            let row = b.doc.rows[index].clone();
            match &row.kind {
                Kind::Table { cells, .. } => return b.table_enter(cells.clone(), at),
                Kind::Code | Kind::Fence => return b.code_enter(&row, at),
                _ => {}
            }
            if row.marker.is_some() {
                if row.content.is_empty() {
                    b.lift(index);
                    return;
                }
                let lead = b.text[row.range.start..row.quote_end].to_string()
                    + &b.text[row.quote_end..b.item_text(&row)];
                let lead = match row.marker {
                    Some(Marker::Number(n)) => replace_number(&lead, n + 1),
                    Some(Marker::Task(..)) => lead + "[ ] ",
                    _ => lead,
                };
                b.split(&row, at, &format!("\n{lead}"));
                b.renumber(b.doc.row_at(b.head));
                return;
            }
            if row.kind == Kind::Empty && row.quote > 0 {
                b.lift(index);
                return;
            }
            let prefix = b.continuation(&row);
            let blank = prefix.trim_end().to_string();
            b.split(&row, at, &format!("\n{blank}\n{prefix}"));
        });
    }

    /// Breaks a row in two and keeps formatting intact on both sides.
    fn split(&mut self, row: &Row, at: usize, between: &str) {
        let (mut close, mut open) = (String::new(), String::new());
        let mut at = at;
        for w in self.wraps(row) {
            if at > w.outer.start && at <= w.inner.start {
                at = w.outer.start;
            } else if at >= w.inner.end && at < w.outer.end {
                at = w.outer.end;
            }
        }
        for w in self.wraps(row) {
            if w.inner.start < at && at < w.inner.end && !w.style.link {
                close.push_str(&self.text[w.inner.end..w.outer.end]);
                open.insert_str(0, &self.text[w.outer.start..w.inner.start]);
            }
        }
        // A space at the break would start the next line.
        let skip = self.text[at..row.content.end].len() - self.text[at..row.content.end].trim_start_matches(' ').len();
        // Two spaces before the break would make it a hard break.
        let before = &self.text[row.content.start.min(at)..at];
        let spaces = before.len() - before.trim_end_matches(' ').len();
        let trim = if spaces > 1 && close.is_empty() && between.starts_with('\n') { spaces } else { 0 };
        self.replace(at - trim..at + skip, &format!("{close}{between}{open}"));
        self.select(at - trim + close.len() + between.len() + open.len());
    }

    fn code_enter(&mut self, row: &Row, at: usize) {
        let line = &self.text[row.content.clone()];
        let group = self.doc.group_of(row).cloned();
        let open = group.as_ref().is_some_and(|g| {
            let end = self.doc.row_at(g.range.end);
            g.range == row.range || self.doc.rows[end].kind != Kind::Fence
        });
        if open && row.kind == Kind::Fence && at == row.content.end {
            let lead = self.text[row.range.start..row.content.start].to_string();
            self.replace(at..at, &format!("\n{lead}\n{lead}```"));
            self.select(at + 1 + lead.len());
            return;
        }
        let last = row.kind == Kind::Fence && self.doc.group_of(row).is_some_and(|g| g.range.end == row.range.end && g.range.start != row.range.start);
        if last {
            self.replace(at..at, "\n\n");
            self.select(at + 2);
            return;
        }
        let indent: String = if row.kind == Kind::Code {
            line.chars().take_while(|c| *c == ' ' || *c == '\t').collect()
        } else {
            String::new()
        };
        let lead = self.text[row.range.start..row.content.start].to_string();
        let new = format!("\n{lead}{indent}");
        self.replace(at..at, &new);
        self.select(at + new.len());
    }

    /// Leaves a code block, quote or table for a new paragraph below it.
    pub fn exit_block(&mut self) {
        self.change(false, |b| {
            let row = b.row().clone();
            let end = b.doc.group_of(&row).map_or(row.range.end, |g| g.range.end);
            b.replace(end..end, "\n\n");
            b.select(end + 2);
            if end + 2 < b.text.len() && b.text.as_bytes()[end + 2] != b'\n' {
                b.replace(end + 2..end + 2, "\n\n");
                b.select(end + 2);
            }
        });
    }

    /// A line break inside the same paragraph.
    pub fn soft_break(&mut self) {
        let row = self.row().clone();
        match row.kind {
            Kind::Table { .. } => self.insert("<br>"),
            Kind::Code | Kind::Fence => self.enter(),
            Kind::Heading(_) => self.enter(),
            _ => self.change(false, |b| {
                b.remove_selection();
                let row = b.row().clone();
                let prefix = format!("  \n{}", b.continuation(&row));
                b.split(&row, b.head, &prefix);
            }),
        }
    }

    fn renumber(&mut self, from: usize) {
        let row = &self.doc.rows[from];
        let (depth, quote) = (row.depth, row.quote);
        let Some(Marker::Number(mut n)) = row.marker else { return };
        for i in from + 1..self.doc.rows.len() {
            let row = self.doc.rows[i].clone();
            if row.kind == Kind::Gap || row.depth > depth {
                continue;
            }
            let Some(Marker::Number(old)) = row.marker.filter(|_| row.depth == depth && row.quote == quote) else {
                break;
            };
            n += 1;
            if old != n {
                let lead = &self.text[row.quote_end..row.content.start];
                let start = row.quote_end + lead.find(|c: char| c.is_ascii_digit()).unwrap_or(0);
                self.replace(start..start + old.to_string().len(), &n.to_string());
            }
        }
    }

    // ---- tables

    fn cell_index(cells: &[Vec<Range<usize>>], at: usize) -> Option<(usize, usize)> {
        cells.iter().enumerate().find_map(|(r, row)| {
            row.iter().position(|c| c.start <= at && at <= c.end).map(|c| (r, c))
        })
    }

    fn table_enter(&mut self, cells: Vec<Vec<Range<usize>>>, at: usize) {
        let Some((r, c)) = Self::cell_index(&cells, at) else { return };
        if r + 1 == cells.len() {
            self.table_row_after(r);
        }
        if let Kind::Table { cells, .. } = &self.row().kind
            && let Some(cell) = cells.get(r + 1).and_then(|row| row.get(c))
        {
            let end = cell.end;
            self.select(end);
        }
    }

    pub fn table_cell(&self) -> Option<(usize, usize)> {
        match &self.row().kind {
            Kind::Table { cells, .. } => Self::cell_index(cells, self.head),
            _ => None,
        }
    }

    /// Lines of the table at the caret, one per source line.
    fn table_lines(&self) -> Vec<Range<usize>> {
        let range = self.row().range.clone();
        let mut start = range.start;
        self.text[range]
            .split('\n')
            .map(|l| {
                let r = start..start + l.len();
                start += l.len() + 1;
                r
            })
            .collect()
    }

    fn table_row_after(&mut self, r: usize) {
        let Kind::Table { aligns, .. } = &self.row().kind else { return };
        let columns = aligns.len();
        let lines = self.table_lines();
        // The line under the header holds the alignment.
        let after = lines[if r == 0 { 1 } else { r + 1 }].end;
        let row = self.row();
        let lead = self.text[row.range.start..row.content.start].to_string();
        self.replace(after..after, &format!("\n{lead}|{}", "  |".repeat(columns)));
        self.anchor = self.anchor.min(after);
        self.head = self.head.min(after);
    }

    pub fn table_add_row(&mut self) {
        self.change(false, |b| {
            if let Some((r, c)) = b.table_cell() {
                b.table_row_after(r);
                b.go_to_cell(r + 1, c);
            }
        });
    }

    pub fn table_delete_row(&mut self) {
        self.change(false, |b| {
            let Some((r, c)) = b.table_cell() else { return };
            if r == 0 {
                return;
            }
            let line = b.table_lines()[r + 1].clone();
            b.select(b.row().range.start);
            b.replace(line.start - 1..line.end, "");
            b.go_to_cell(r.saturating_sub(1), c);
        });
    }

    pub fn table_add_column(&mut self) {
        self.edit_columns(|cells, c, r| cells.insert(c + 1, if r == 1 { "---".into() } else { String::new() }), 1);
    }

    pub fn table_delete_column(&mut self) {
        if let Kind::Table { aligns, .. } = &self.row().kind
            && aligns.len() < 2
        {
            return self.delete_table();
        }
        self.edit_columns(|cells, c, _| if c < cells.len() { drop(cells.remove(c)) }, 0);
    }

    pub fn table_align(&mut self, align: rows::Align) {
        let mark = match align {
            rows::Align::Left => ":--",
            rows::Align::Center => ":-:",
            rows::Align::Right => "--:",
        };
        self.edit_columns(|cells, c, r| if r == 1 { cells[c] = mark.into() }, 0);
    }

    pub fn delete_table(&mut self) {
        self.change(false, |b| {
            let row = b.row().clone();
            if matches!(row.kind, Kind::Table { .. }) {
                b.replace(row.range.clone(), "");
                b.select(row.range.start);
            }
        });
    }

    /// Rewrites each line of the table with `f(cells, column, line)`.
    fn edit_columns(&mut self, f: impl Fn(&mut Vec<String>, usize, usize), step: usize) {
        self.change(false, |b| {
            let Some((r, c)) = b.table_cell() else { return };
            let row = b.row().clone();
            let Kind::Table { aligns, .. } = &row.kind else { return };
            let lead = b.text[row.range.start..row.content.start].to_string();
            let lines: Vec<String> = b
                .table_lines()
                .into_iter()
                .enumerate()
                .map(|(i, line)| {
                    let line = &b.text[line];
                    let mut cells = rows::split_cells(line.strip_prefix(lead.as_str()).unwrap_or(line));
                    cells.resize(aligns.len(), String::new());
                    f(&mut cells, c, i);
                    format!("{lead}| {} |", cells.join(" | "))
                })
                .collect();
            b.replace(row.range.clone(), &lines.join("\n"));
            b.select(row.content.start);
            b.go_to_cell(r, c + step);
        });
    }

    fn go_to_cell(&mut self, r: usize, c: usize) {
        if let Kind::Table { cells, .. } = &self.row().kind
            && let Some(row) = cells.get(r)
            && let Some(cell) = row.get(c.min(row.len().saturating_sub(1)))
        {
            let end = cell.end;
            self.select(end);
        }
    }

    // ---- lists and block types

    pub fn tab(&mut self, back: bool) {
        let row = self.row().clone();
        if let Kind::Table { cells, .. } = &row.kind {
            let at = self.head;
            let all: Vec<_> = cells.iter().flatten().cloned().collect();
            let i = all.iter().position(|c| c.start <= at && at <= c.end).unwrap_or(0);
            if !back && i + 1 == all.len() {
                self.table_add_row();
                self.change(false, |b| {
                    if let Some((r, _)) = b.table_cell() {
                        b.go_to_cell(r, 0);
                    }
                });
            } else {
                let cell = &all[if back { i.saturating_sub(1) } else { i + 1 }];
                self.anchor = cell.start;
                self.head = cell.end;
            }
            return;
        }
        let sel = self.selection();
        let (a, z) = (self.doc.row_at(sel.start), self.doc.row_at(sel.end));
        if matches!(row.kind, Kind::Code) {
            self.change(false, |b| {
                if a == z && !back {
                    b.remove_selection();
                    let at = b.head;
                    b.replace(at..at, "  ");
                    b.select(at + 2);
                    return;
                }
                for i in (a..=z).rev() {
                    let start = b.doc.rows[i].content.start;
                    let spaces = b.text[start..b.doc.rows[i].content.end].bytes().take(2).take_while(|c| *c == b' ').count();
                    if back { b.replace(start..start + spaces, "") } else { b.replace(start..start, "  ") }
                }
            });
            return;
        }
        self.change(false, |b| {
            for i in a..=z {
                if b.doc.rows[i].marker.is_some() {
                    b.shift_row(i, !back);
                }
            }
        });
    }

    /// Moves a list item, with its children, one level in or out.
    fn shift_row(&mut self, index: usize, inward: bool) {
        let row = self.doc.rows[index].clone();
        let indent = |b: &Self, r: &Row| {
            let lead = &b.text[r.quote_end..r.range.end];
            lead.len() - lead.trim_start_matches(' ').len()
        };
        let own = indent(self, &row);
        let target = if inward {
            // The new parent is the item above on the same level.
            let parent = (0..index).rev().map(|i| &self.doc.rows[i]).take_while(|r| r.kind != Kind::Empty).find(|r| r.marker.is_some() && r.depth <= row.depth);
            match parent {
                Some(p) if p.depth == row.depth && p.quote == row.quote => self.item_text(p) - p.quote_end,
                _ => return,
            }
        } else {
            let parent = (0..index).rev().map(|i| &self.doc.rows[i]).find(|r| r.marker.is_some() && r.depth < row.depth);
            match parent {
                Some(p) => indent(self, p),
                None => return,
            }
        };
        let mut last = index;
        while self.doc.rows.get(last + 1).is_some_and(|r| r.depth > row.depth || r.depth == row.depth && r.marker.is_none() && r.kind != Kind::Gap) {
            last += 1;
        }
        for i in (index..=last).rev() {
            let r = self.doc.rows[i].clone();
            if r.kind == Kind::Gap {
                continue;
            }
            let start = r.quote_end;
            if target > own {
                self.replace(start..start, &" ".repeat(target - own));
            } else {
                let cut = (own - target).min(indent(self, &r));
                self.replace(start..start + cut, "");
            }
        }
        if let Some(Marker::Number(_)) = self.doc.rows[index].marker {
            self.renumber(index);
        }
    }

    pub fn block(&self) -> Block {
        let row = self.row();
        match (&row.kind, &row.marker) {
            (Kind::Heading(n), _) => Block::Heading(*n),
            (_, Some(Marker::Bullet)) => Block::Bullet,
            (_, Some(Marker::Number(_))) => Block::Number,
            (_, Some(Marker::Task(..))) => Block::Task,
            _ if row.quote > 0 => Block::Quote,
            _ => Block::Text,
        }
    }

    /// Turns the selected rows into `block`, or back to text if they are it.
    pub fn set_block(&mut self, block: Block) {
        let block = if self.block() == block { Block::Text } else { block };
        self.change(false, |b| {
            let sel = b.selection();
            let (a, z) = (b.doc.row_at(sel.start), b.doc.row_at(sel.end));
            let rows: Vec<usize> = (a..=z)
                .filter(|i| matches!(b.doc.rows[*i].kind, Kind::Text | Kind::Heading(_) | Kind::Empty))
                .collect();
            let many = rows.len();
            for (n, i) in rows.into_iter().enumerate().rev() {
                let row = b.doc.rows[i].clone();
                if block == Block::Quote {
                    b.replace(row.range.start..row.range.start, "> ");
                    continue;
                }
                let mark = match block {
                    Block::Heading(n) => "#".repeat(n as usize) + " ",
                    Block::Bullet => "- ".into(),
                    Block::Number => format!("{}. ", n + 1),
                    Block::Task => "- [ ] ".into(),
                    Block::Text | Block::Quote => String::new(),
                };
                let list = matches!(block, Block::Bullet | Block::Number | Block::Task);
                let from = if list || row.marker.is_none() { row.quote_end } else { row.quote_end };
                let was = row.marker.is_some();
                let at_mark = b.head == row.content.start;
                b.replace(from..row.content.start, &mark);
                if at_mark && many == 1 {
                    b.select(from + mark.len());
                }
                if block == Block::Text && row.quote > 0 && !was && !matches!(row.kind, Kind::Heading(_)) {
                    let i = b.doc.row_at(row.range.start);
                    b.lift(i);
                } else if !list && was {
                    let i = b.doc.row_at(from);
                    b.separate(i);
                }
            }
        });
    }

    pub fn toggle_task(&mut self, row: usize) {
        if let Some(Marker::Task(on, at)) = self.doc.rows[row].marker {
            let (anchor, head) = (self.anchor, self.head);
            self.change(false, |b| {
                b.replace(at..at + 1, if on { " " } else { "x" });
                (b.anchor, b.head) = (anchor, head);
            });
        }
    }

    // ---- inline formatting

    pub fn style(&self) -> Style {
        let sel = self.selection();
        let row = &self.doc.rows[self.doc.row_at(sel.start)];
        let mut style = Style::default();
        for w in self.wraps(row) {
            if w.outer.start <= sel.start && sel.end <= w.outer.end {
                style.bold |= w.style.bold;
                style.italic |= w.style.italic;
                style.strike |= w.style.strike;
                style.code |= w.style.code;
                style.link |= w.style.link;
            }
        }
        style
    }

    /// Adds or removes `mark` (`**`, `*`, `~~` or `` ` ``) around the selection.
    pub fn toggle_mark(&mut self, mark: &str) {
        let has = |s: &Style| match mark {
            "**" => s.bold,
            "*" => s.italic,
            "~~" => s.strike,
            _ => s.code,
        };
        self.change(false, |b| {
            let sel = b.selection();
            let row = b.doc.rows[b.doc.row_at(sel.start)].clone();
            let around = b.wraps(&row).into_iter().find(|w| {
                has(&w.style) && w.outer.start <= sel.start && sel.end <= w.outer.end
            });
            if let Some(w) = around {
                // At the edge the key steps out of the formatting, or back in.
                if sel.is_empty() && sel.start >= w.inner.end {
                    b.select(if sel.start < w.outer.end { w.outer.end } else { w.inner.end });
                    return;
                }
                b.replace(w.inner.end..w.outer.end, "");
                b.replace(w.outer.start..w.inner.start, "");
                return;
            }
            if sel.is_empty() {
                let (before, after) = (&b.text[..sel.start], &b.text[sel.start..]);
                let bold = mark == "*" && before.ends_with("**") && !before.ends_with("***");
                if before.ends_with(mark) && after.starts_with(mark) && !bold {
                    b.replace(sel.start - mark.len()..sel.start + mark.len(), "");
                    return;
                }
                let word = b.word_at(sel.start);
                let inside = word.start < sel.start && sel.start < word.end;
                if inside && !b.text[word.clone()].trim().is_empty() {
                    let (a, h) = (b.anchor, b.head);
                    b.replace(word.end..word.end, mark);
                    b.replace(word.start..word.start, mark);
                    (b.anchor, b.head) = (a + mark.len(), h + mark.len());
                } else {
                    b.replace(sel.start..sel.start, &mark.repeat(2));
                    b.select(sel.start + mark.len());
                }
                return;
            }
            let (first, last) = (b.doc.row_at(sel.start), b.doc.row_at(sel.end));
            let (mut from, mut to) = (sel.start, sel.end);
            for i in (first..=last).rev() {
                for s in b.inline_stretches(&b.doc.rows[i].clone()).into_iter().rev() {
                    let (mut x, mut y) = (s.start.max(sel.start), s.end.min(sel.end));
                    if x >= y {
                        continue;
                    }
                    let part = &b.text[x..y];
                    x += part.len() - part.trim_start().len();
                    y -= part.len() - part.trim_end().len();
                    if x >= y {
                        continue;
                    }
                    b.replace(y..y, mark);
                    b.replace(x..x, mark);
                    if i == last {
                        to = y + mark.len();
                    }
                    if i != last {
                        to += 2 * mark.len();
                    }
                    if i == first {
                        from = x + mark.len();
                    }
                }
            }
            b.anchor = from;
            b.head = to.min(b.text.len());
        });
    }

    /// The link at the caret: its whole range, its text and its address.
    pub fn link(&self) -> Option<(Range<usize>, String, String)> {
        self.link_at(self.head)
    }

    pub fn link_at(&self, at: usize) -> Option<(Range<usize>, String, String)> {
        let row = &self.doc.rows[self.doc.row_at(at)];
        for s in self.inline_stretches(row) {
            for l in inline::parse(&self.text[s.clone()]).links {
                let outer = l.outer.start + s.start..l.outer.end + s.start;
                if outer.start <= at && at <= outer.end {
                    let text = self.text[l.inner.start + s.start..l.inner.end + s.start].to_string();
                    let url = if l.wiki { format!("[[{}]]", l.url) } else { l.url };
                    return Some((outer, text, url));
                }
            }
        }
        None
    }

    pub fn set_link(&mut self, range: Range<usize>, text: &str, url: &str) {
        self.change(false, |b| {
            let new = if url.is_empty() { text.to_string() } else { format!("[{text}]({url})") };
            b.replace(range.clone(), &new);
            b.select(range.start + new.len());
        });
    }

    /// Inserts a block (table, rule, image, code) as its own paragraph. The
    /// caret goes to `caret` within it.
    pub fn insert_block(&mut self, block: &str, caret: usize) {
        self.change(false, |b| {
            b.remove_selection();
            let row = b.row().clone();
            let prefix = b.continuation(&row);
            let body = block.replace('\n', &format!("\n{prefix}"));
            let shift = block[..caret].matches('\n').count() * prefix.len();
            let empty = b.text[row.content.clone()].is_empty() && row.marker.is_none();
            let (at, lead) = if empty { (row.content.start, String::new()) } else { (row.range.end, format!("\n{}\n{prefix}", prefix.trim_end())) };
            let follow = b.text[at..].starts_with("\n\n") || at == b.text.len();
            let tail = if follow { "" } else { "\n" };
            b.replace(at..at, &format!("{lead}{body}{tail}"));
            b.select(at + lead.len() + caret + shift);
            if b.text.len() == at + lead.len() + body.len() {
                let end = b.text.len();
                b.replace(end..end, "\n");
                b.select(at + lead.len() + caret + shift);
            }
        });
    }

    pub fn set_code_language(&mut self, group: usize, language: &str) {
        let g = self.doc.groups[group].clone();
        if !matches!(g.kind, GroupKind::Code(_)) {
            return;
        }
        let line = self.text[g.range.start..].lines().next().unwrap_or("").to_string();
        let mark = line.find(['`', '~']).unwrap_or(0);
        let ticks = line[mark..].len() - line[mark..].trim_start_matches(['`', '~']).len();
        let start = g.range.start + mark + ticks;
        self.change(false, |b| b.replace(start..g.range.start + line.len(), language));
    }

    /// Every place where `query` occurs, ignoring case.
    pub fn find(&self, query: &str) -> Vec<Range<usize>> {
        let want: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
        if want.is_empty() {
            return vec![];
        }
        let mut out = vec![];
        let mut from = 0;
        while from < self.text.len() {
            let mut chars = self.text[from..].char_indices();
            let mut n = 0;
            let mut end = None;
            for (i, c) in chars.by_ref() {
                let lower: Vec<char> = c.to_lowercase().collect();
                if want[n..].starts_with(&lower) {
                    n += lower.len();
                    if n == want.len() {
                        end = Some(from + i + c.len_utf8());
                        break;
                    }
                } else {
                    break;
                }
            }
            match end {
                Some(end) => {
                    out.push(from..end);
                    from = end;
                }
                None => from += self.text[from..].chars().next().map_or(1, char::len_utf8),
            }
        }
        out
    }
}

fn floor(s: &str, mut at: usize) -> usize {
    at = at.min(s.len());
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn replace_number(lead: &str, n: u64) -> String {
    let start = lead.find(|c: char| c.is_ascii_digit()).unwrap_or(0);
    let len = lead[start..].bytes().take_while(u8::is_ascii_digit).count();
    format!("{}{n}{}", &lead[..start], &lead[start + len..])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `|` marks the caret; `^` marks the other end of a selection.
    fn at(s: &str) -> Buffer {
        let head = s.replace('^', "").find('¦').expect("caret");
        let anchor = s.replace('¦', "").find('^');
        let mut b = Buffer::new(&s.replace(['¦', '^'], ""));
        b.head = head;
        b.anchor = anchor.unwrap_or(head);
        b
    }

    fn show(b: &Buffer) -> String {
        let mut s = b.text().to_string();
        s.insert(b.head, '¦');
        if b.anchor != b.head {
            let a = b.anchor + if b.anchor > b.head { '¦'.len_utf8() } else { 0 };
            s.insert(a, '^');
        }
        s
    }

    #[track_caller]
    fn check(from: &str, f: impl FnOnce(&mut Buffer), to: &str) {
        let mut b = at(from);
        let start = b.text().to_string();
        f(&mut b);
        assert_eq!(show(&b), to);
        let end = b.text().to_string();
        while b.undo() {}
        assert_eq!(b.text(), start, "undo");
        while b.redo() {}
        assert_eq!(b.text(), end, "redo");
    }

    #[test]
    fn enter() {
        check("a¦", |b| b.enter(), "a\n\n¦");
        check("a¦\n", |b| b.enter(), "a\n\n¦\n");
        check("a¦\n\nb", |b| b.enter(), "a\n\n¦\n\nb");
        check("ab ¦cd", |b| b.enter(), "ab \n\n¦cd");
        check("# He¦ad", |b| b.enter(), "# He\n\n¦ad");
        check("- a¦\n- b", |b| b.enter(), "- a\n- ¦\n- b");
        check("1. a¦\n2. b\n3. c", |b| b.enter(), "1. a\n2. ¦\n3. b\n4. c");
        check("- [x] a¦", |b| b.enter(), "- [x] a\n- [ ] ¦");
        check("- a\n- ¦", |b| b.enter(), "- a\n\n¦");
        check("- a\n  - ¦", |b| b.enter(), "- a\n- ¦");
        check("> a¦", |b| b.enter(), "> a\n>\n> ¦");
        check("> a\n>\n> ¦", |b| b.enter(), "> a\n>\n¦");
        check("**bo¦ld**", |b| b.enter(), "**bo**\n\n**¦ld**");
        check("```rs¦", |b| b.enter(), "```rs\n¦\n```");
        check("```\n  a¦\n```", |b| b.enter(), "```\n  a\n  ¦\n```");
        check("a¦b", |b| b.soft_break(), "a  \n¦b");
        check("- a¦", |b| b.soft_break(), "- a  \n  ¦");
    }

    #[test]
    fn mark_at_the_edge() {
        check("**bo¦**", |b| b.toggle_mark("**"), "**bo**¦");
        check("**bo**¦", |b| b.toggle_mark("**"), "**bo¦**");
        check("a ¦", |b| b.toggle_mark("**"), "a **¦**");
        check("a **¦**", |b| b.toggle_mark("**"), "a ¦");
        check("a **¦**", |b| b.toggle_mark("*"), "a ***¦***");
        check("**b¦o**", |b| b.toggle_mark("**"), "b¦o");
    }

    #[test]
    fn backspace() {
        check("ab¦", |b| b.backspace(false), "a¦");
        check("a\n\n¦b", |b| b.backspace(false), "a¦b");
        check("a\n\n¦", |b| b.backspace(false), "a¦");
        check("a\n\n¦\n\nb", |b| b.backspace(false), "a¦\n\nb");
        check("# ¦a", |b| b.backspace(false), "¦a");
        check("- a\n- ¦b", |b| b.backspace(false), "- a\n\n¦b");
        check("- a\n  - ¦b", |b| b.backspace(false), "- a\n- ¦b");
        check("> ¦a", |b| b.backspace(false), "¦a");
        check("é🙂¦", |b| b.backspace(false), "é¦");
        check("one two¦", |b| b.backspace(true), "one ¦");
        check("- ¦", |b| b.backspace(false), "¦");
        check("a¦\n\nb", |b| b.delete(false), "a¦b");
    }

    #[test]
    fn removing_part_of_formatting_keeps_the_symbols() {
        check("**bo^ld** x¦y", |b| b.delete_selection(), "**bo¦**y");
        check("a ^**bold**¦ c", |b| b.delete_selection(), "a ¦ c");
        check("a **^bold¦** c", |b| b.delete_selection(), "a ¦ c");
        check("^a\n\nb¦c", |b| b.delete_selection(), "¦c");
    }

    #[test]
    fn marks() {
        check("a ^b¦ c", |b| b.toggle_mark("**"), "a **^b¦** c");
        check("a **^b¦** c", |b| b.toggle_mark("**"), "a ^b¦ c");
        check("he¦llo", |b| b.toggle_mark("*"), "*he¦llo*");
        check("a ¦", |b| b.toggle_mark("`"), "a `¦`");
        check("^one\n\ntwo¦", |b| b.toggle_mark("**"), "**^one**\n\n**two¦**");
    }

    #[test]
    fn lists() {
        check("- a\n- ¦b", |b| b.tab(false), "- a\n  - ¦b");
        check("1. a\n2. ¦b", |b| b.tab(false), "1. a\n   2. ¦b");
        check("- a\n  - ¦b\n    - c", |b| b.tab(true), "- a\n- ¦b\n  - c");
        check("¦a", |b| b.set_block(Block::Bullet), "- ¦a");
        check("- ¦a", |b| b.set_block(Block::Bullet), "¦a");
        check("- ¦a", |b| b.set_block(Block::Task), "- [ ] ¦a");
        check("## a¦", |b| b.set_block(Block::Heading(1)), "# a¦");
        check("a¦", |b| b.set_block(Block::Quote), "> a¦");
        check("- [ ] a¦", |b| b.toggle_task(0), "- [x] a¦");
    }

    #[test]
    fn tables() {
        let t = "| a | b |\n| --- | --- |\n| c | d¦ |";
        check(t, |b| b.tab(false), "| a | b |\n| --- | --- |\n| c | d |\n| ¦ |  |");
        check("| a¦ | b |\n|---|---|\n| c | d |", |b| b.enter(), "| a | b |\n|---|---|\n| c¦ | d |");
        check(t, |b| b.table_delete_row(), "| a | b¦ |\n| --- | --- |");
        check("| a¦ | b |\n|---|---|\n| c | d |", |b| b.table_add_column(), "| a | ¦ | b |\n| --- | --- | --- |\n| c |  | d |");
        check(t, |b| b.table_delete_column(), "| a |\n| --- |\n| c¦ |");
        check(t, |b| b.insert("|"), "| a | b |\n| --- | --- |\n| c | d\\|¦ |");
        check("| ^a | b¦ |\n|---|---|", |b| b.delete_selection(), "| ¦ |  |\n|---|---|");
    }

    #[test]
    fn moves() {
        let b = at("a¦\n\n- b");
        assert_eq!(b.next(1), 5);
        assert_eq!(b.prev(5), 1);
        let b = at("| a¦ | b |\n|---|---|");
        assert_eq!(b.next(3), 6);
        assert_eq!(b.prev(6), 3);
    }

    #[test]
    fn typing_is_one_undo_step() {
        let mut b = at("¦");
        for c in ["h", "i", " ", "y", "o"] {
            b.insert(c);
        }
        assert_eq!(b.text(), "hi yo");
        b.undo();
        assert_eq!(b.text(), "hi ");
        b.undo();
        assert_eq!(b.text(), "");
    }

    #[test]
    fn blocks_and_find() {
        check("a¦", |b| b.insert_block("---", 3), "a\n\n---¦\n");
        check("¦\n\nb", |b| b.insert_block("```\n\n```", 4), "```\n¦\n```\n\nb");
        assert_eq!(Buffer::new("Ab aB éÉ").find("ab"), vec![0..2, 3..5]);
        assert_eq!(Buffer::new("Ab aB éÉ").find("é").len(), 2);
    }

    #[test]
    fn reload_keeps_the_caret() {
        check("one two¦ three", |b| b.reload("one 2 two three"), "one 2 t¦wo three");
    }

    /// Random edits must never panic, and undo must always restore the text.
    #[test]
    fn random_edits() {
        let samples = [
            "# T\n\n- a\n  - [ ] **b** `c`\n\n> q *i*\n\n| a | b |\n|---|---|\n| é | 🙂 |\n\n```rs\nx\n```\n",
            "1. a\n2. b\n\n---\n\n![x](y)\n$$\nx\n$$\n[l](u) **un",
        ];
        let mut seed = 7u64;
        let mut rnd = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for round in 0..400 {
            let mut b = Buffer::new(samples[round % 2]);
            for _ in 0..40 {
                let len = b.text().len() + 1;
                match rnd(22) {
                    0 | 1 => b.set_caret(rnd(len), false),
                    2 | 3 => b.set_caret(rnd(len), true),
                    4 => b.enter(),
                    5 => b.backspace(false),
                    6 => b.backspace(true),
                    7 => b.delete(false),
                    8 => b.insert(["a", " ", "*", "`", "|", "\n", "é", "- ", "#", ">"][rnd(10)]),
                    9 => b.tab(false),
                    10 => b.tab(true),
                    11 => b.toggle_mark(["**", "*", "`", "~~"][rnd(4)]),
                    12 => b.set_block([Block::Text, Block::Heading(2), Block::Number, Block::Task, Block::Quote][rnd(5)]),
                    13 => b.soft_break(),
                    14 => b.table_add_column(),
                    15 => b.table_delete_column(),
                    16 => b.table_delete_row(),
                    17 => { b.undo(); }
                    18 => { b.redo(); }
                    19 => b.insert_block("---", 3),
                    20 => b.exit_block(),
                    _ => b.delete_selection(),
                }
                assert!(b.text().is_char_boundary(b.head) && b.text().is_char_boundary(b.anchor));
                let sel = b.selection();
                crate::copy::markdown(&b, sel.clone());
                crate::copy::plain(&b, sel.clone());
                crate::copy::html(&b, sel);
            }
            while b.undo() {}
            assert_eq!(b.text(), samples[round % 2]);
        }
    }
}
