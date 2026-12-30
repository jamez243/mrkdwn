//! Turns one row of a note into shaped text with known positions.
use crate::look::{Class, Look};
use crate::pictures::Picture;
use gpui::*;
use mrkdwn_core::{
    inline::{self, Inline},
    rows::{Align, GroupKind, Kind, Marker, Row},
};
use std::ops::Range;
use std::rc::Rc;

/// A run of characters that is the same on screen and in the source, or one
/// stand-in (such as a line break for `<br>`).
struct Seg {
    shown: usize,
    shown_len: usize,
    src: usize,
    src_len: usize,
}

/// One line on screen.
struct Line {
    shaped: usize,
    /// Offsets in the shown text.
    start: usize,
    end: usize,
    /// Where the shaped line starts in the shown text.
    base: usize,
    y: Pixels,
    /// Add this to a position in the shaped line to get x inside the piece.
    shift: Pixels,
}

/// A stretch of text that holds caret positions. Offsets count from the start of the row.
pub struct Piece {
    pub src: Range<usize>,
    pub at: Point<Pixels>,
    pub width: Pixels,
    pub line_height: Pixels,
    segs: Vec<Seg>,
    shaped: Vec<(WrappedLine, Pixels)>,
    lines: Vec<Line>,
    align: TextAlign,
}

impl Piece {
    pub fn height(&self) -> Pixels {
        self.line_height * self.lines.len() as f32
    }

    fn shown(&self, src: usize) -> usize {
        for s in &self.segs {
            if src < s.src {
                return s.shown;
            }
            if src <= s.src + s.src_len {
                return if s.shown_len == s.src_len {
                    s.shown + src - s.src
                } else if src == s.src {
                    s.shown
                } else {
                    s.shown + s.shown_len
                };
            }
        }
        self.segs.last().map_or(0, |s| s.shown + s.shown_len)
    }

    fn source(&self, shown: usize) -> usize {
        for s in &self.segs {
            if shown <= s.shown + s.shown_len {
                return if s.shown_len == s.src_len {
                    s.src + shown.saturating_sub(s.shown)
                } else if shown == s.shown {
                    s.src
                } else {
                    s.src + s.src_len
                };
            }
        }
        self.src.end
    }

    fn x(&self, line: &Line, shown: usize) -> Pixels {
        self.shaped[line.shaped].0.unwrapped_layout.x_for_index(shown.saturating_sub(line.base)) + line.shift
    }

    fn line_of(&self, shown: usize) -> usize {
        self.lines.iter().rposition(|l| l.start <= shown).unwrap_or(0)
    }

    /// Top of the caret, inside the row.
    pub fn position(&self, src: usize) -> Point<Pixels> {
        let shown = self.shown(src);
        let line = &self.lines[self.line_of(shown)];
        self.at + point(self.x(line, shown), line.y)
    }

    /// Source offset nearest to a point inside the row.
    pub fn hit(&self, p: Point<Pixels>) -> usize {
        let p = p - self.at;
        let n = ((p.y / self.line_height).max(0.) as usize).min(self.lines.len() - 1);
        let line = &self.lines[n];
        let shaped = &self.shaped[line.shaped].0.unwrapped_layout;
        let mut shown = (line.base + shaped.closest_index_for_x(p.x - line.shift)).clamp(line.start, line.end);
        // The end of a wrapped line is the start of the next one.
        if shown == line.end && self.lines.get(n + 1).is_some_and(|l| l.start == shown) && shown > line.start {
            let text = &self.shaped[line.shaped].0.text;
            shown = line.base + text.floor_char_boundary(shown - line.base - 1);
        }
        self.source(shown)
    }

    /// First and last source offset of the screen line that holds `src`.
    pub fn line_ends(&self, src: usize) -> Range<usize> {
        let n = self.line_of(self.shown(src));
        let last = n + 1 == self.lines.len();
        let start = if n == 0 { self.src.start } else { self.source(self.lines[n].start) };
        let end = if last { self.src.end } else { self.hit(self.at + point(self.width + px(9999.), self.lines[n].y)) };
        start..end
    }

    /// Vertical middles of the screen lines, inside the row.
    pub fn middles(&self) -> impl Iterator<Item = Pixels> + '_ {
        self.lines.iter().map(|l| self.at.y + l.y + self.line_height / 2.)
    }

    /// Boxes that cover a source range.
    pub fn boxes(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        let (from, to) = (self.shown(range.start.max(self.src.start)), self.shown(range.end.min(self.src.end)));
        let through = range.end > self.src.end;
        let mut out = vec![];
        if !self.src.is_empty() && self.segs.iter().all(|s| s.shown_len == 0) {
            return out; // all of it is hidden symbols
        }
        for (n, line) in self.lines.iter().enumerate() {
            let (s, e) = (from.max(line.start), to.min(line.end));
            let last = n + 1 == self.lines.len();
            if s > e || (s == e && !(through && last)) {
                continue;
            }
            let (left, mut right) = (self.x(line, s), self.x(line, e));
            if through && last {
                right += px(5.);
            }
            out.push(Bounds::new(self.at + point(left, line.y), size(right - left, self.line_height)));
        }
        out
    }

    pub fn paint(&self, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        for (line, y) in &self.shaped {
            let at = origin + self.at + point(px(0.), *y);
            let bounds = Bounds::new(at, size(self.width, self.line_height));
            line.paint_background(at, self.line_height, self.align, Some(bounds), window, cx).ok();
            line.paint(at, self.line_height, self.align, Some(bounds), window, cx).ok();
        }
    }
}

pub enum Mark {
    Bullet(usize),
    Number(ShapedLine),
    Task { done: bool },
}

pub struct Grid {
    pub columns: Vec<Pixels>,
    pub rows: Vec<Pixels>,
}

pub struct Laid {
    pub height: Pixels,
    pub pieces: Vec<Piece>,
    pub mark: Option<(Mark, Pixels, Pixels)>,
    pub picture: Option<(Picture, Bounds<Pixels>)>,
    pub grid: Option<Grid>,
    pub rule: bool,
    /// A small word at the top right of a code block.
    pub label: Option<ShapedLine>,
    /// Links as source ranges, with their targets.
    pub links: Vec<inline::Link>,
}

/// What a row needs to know about its group.
pub struct InGroup<'a> {
    pub kind: &'a GroupKind,
    pub first: bool,
    /// The caret is in the group, so its fences show.
    pub open: bool,
    pub picture: Option<Picture>,
    /// Colours inside this row.
    pub colours: Vec<(Range<usize>, Class)>,
}

pub struct Shaper<'a> {
    pub look: &'a Look,
    pub width: Pixels,
    pub window: &'a Window,
}

pub const INDENT: f32 = 24.;
pub const PAD: f32 = 12.;

struct Tone {
    size: f32,
    weight: FontWeight,
    color: Hsla,
    mono: bool,
    strike: bool,
}

impl Shaper<'_> {
    fn run(&self, len: usize, tone: &Tone) -> TextRun {
        let family = if tone.mono { &self.look.mono } else { &self.look.font };
        let font = Font { weight: tone.weight, ..font(family.clone()) };
        TextRun { len, font, color: tone.color, background_color: None, underline: None, strikethrough: None }
    }

    fn small(&self, text: &str, size: f32, color: Hsla, mono: bool) -> ShapedLine {
        let weight = if mono { self.look.mono_weight } else { self.look.weight };
        let tone = Tone { size, weight, color, mono, strike: false };
        let text = SharedString::from(text.to_string());
        let run = self.run(text.len(), &tone);
        self.window.text_system().shape_line(text, px(size), &[run], None)
    }

    fn body(&self) -> Tone {
        Tone { size: self.look.size, weight: self.look.weight, color: self.look.text, mono: false, strike: false }
    }

    /// Shapes `row[src]`. `caret` shows the symbols that it touches.
    #[allow(clippy::too_many_arguments)]
    fn piece(
        &self,
        row: &str,
        src: Range<usize>,
        inline: &Inline,
        caret: Option<usize>,
        colours: &[(Range<usize>, Class)],
        tone: Tone,
        at: Point<Pixels>,
        width: Option<Pixels>,
        align: TextAlign,
    ) -> Piece {
        let text = &row[src.clone()];
        let hidden = inline.hidden(caret.filter(|c| src.start <= *c && *c <= src.end).map(|c| c - src.start));
        let mut cuts = vec![0, text.len()];
        for w in &inline.wraps {
            cuts.extend([w.outer.start, w.outer.end, w.inner.start, w.inner.end]);
        }
        for h in &inline.hides {
            cuts.extend([h.range.start, h.range.end]);
        }
        for (r, _) in colours {
            cuts.extend([r.start.clamp(src.start, src.end) - src.start, r.end.clamp(src.start, src.end) - src.start]);
        }
        let breaks: Vec<usize> = if caret.is_none_or(|c| c < src.start || c > src.end) || !text.contains("<br") {
            text.match_indices("<br>").map(|(i, _)| i).collect()
        } else {
            vec![]
        };
        cuts.extend(breaks.iter().flat_map(|b| [*b, b + 4]));
        cuts.retain(|c| *c <= text.len());
        cuts.sort();
        cuts.dedup();

        let (mut shown, mut segs, mut runs) = (String::new(), Vec::<Seg>::new(), vec![]);
        for pair in cuts.windows(2) {
            let r = pair[0]..pair[1];
            if hidden.iter().any(|h| h.start <= r.start && r.end <= h.end) {
                continue;
            }
            if breaks.contains(&r.start) {
                segs.push(Seg { shown: shown.len(), shown_len: 1, src: src.start + r.start, src_len: 4 });
                shown.push('\n');
                runs.push(self.run(1, &tone));
                continue;
            }
            let part = &text[r.clone()];
            segs.push(Seg { shown: shown.len(), shown_len: part.len(), src: src.start + r.start, src_len: part.len() });
            shown.push_str(part);
            let style = inline.style_at(r.start);
            let mut run = self.run(part.len(), &tone);
            if style.bold {
                run.font.weight = FontWeight::BOLD;
            }
            if style.italic {
                run.font.style = FontStyle::Italic;
            }
            if style.code {
                run.font.family = self.look.mono.clone();
                if !style.bold {
                    run.font.weight = self.look.mono_weight;
                }
                run.background_color = Some(self.look.panel);
            }
            if style.strike || tone.strike {
                run.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: None });
            }
            if style.link {
                run.color = self.look.accent;
                run.underline = Some(UnderlineStyle { thickness: px(1.), color: Some(self.look.accent.opacity(0.4)), wavy: false });
            }
            if inline.hides.iter().any(|h| h.range.start <= r.start && r.end <= h.range.end) {
                run.color = self.look.muted;
                run.underline = None;
            }
            let from = src.start + r.start;
            if let Some((_, class)) = colours.iter().find(|(c, _)| c.start <= from && from < c.end) {
                run.color = self.look.code(*class);
            }
            runs.push(run);
        }
        if segs.is_empty() {
            segs.push(Seg { shown: 0, shown_len: 0, src: src.start, src_len: 0 });
        }

        let line_height = px((tone.size * self.look.line_height).round());
        let ends: Vec<&str> = shown.split('\n').collect();
        let lines = self
            .window
            .text_system()
            .shape_text(shown.clone().into(), px(tone.size), &runs, width, None)
            .unwrap_or_default();
        let mut piece = Piece { src, at, width: width.unwrap_or(px(0.)), line_height, segs, shaped: vec![], lines: vec![], align };
        let (mut base, mut y) = (0, px(0.));
        let mut natural = px(0.);
        for (n, shaped) in lines.into_iter().enumerate() {
            let len = ends.get(n).map_or(0, |t| t.len());
            let layout = &shaped.unwrapped_layout;
            let mut starts = vec![(0, px(0.))];
            for b in shaped.wrap_boundaries() {
                let glyph = &layout.runs[b.run_ix].glyphs[b.glyph_ix];
                starts.push((glyph.index, glyph.position.x));
            }
            natural = natural.max(layout.width);
            let top = y;
            for (i, (start, x)) in starts.iter().enumerate() {
                let (end, right) = starts.get(i + 1).copied().unwrap_or((len, layout.width));
                let free = width.map_or(px(0.), |w| (w - (right - *x)).max(px(0.)));
                let shift = match align {
                    TextAlign::Center => free / 2.,
                    TextAlign::Right => free,
                    _ => px(0.),
                };
                piece.lines.push(Line { shaped: n, start: base + start, end: base + end, base, y, shift: shift - *x });
                y += line_height;
            }
            piece.shaped.push((shaped, top));
            base += len + 1;
        }
        if width.is_none() {
            piece.width = natural;
        }
        piece
    }

    pub fn row(&self, text: &str, row: &Row, caret: Option<usize>, group: Option<InGroup>, picture: Option<Picture>) -> Laid {
        let rel = |r: &Range<usize>| r.start - row.range.start..r.end - row.range.start;
        let content = rel(&row.content);
        let left = px(INDENT * row.depth as f32 + 18. * row.quote as f32);
        let width = (self.width - left).max(px(60.));
        let mut laid = Laid {
            height: px(0.),
            pieces: vec![],
            mark: None,
            picture: None,
            grid: None,
            rule: false,
            label: None,
            links: vec![],
        };
        let none = Inline::default();
        let em = self.look.size;

        if let Some(group) = group {
            return self.group_row(text, content, caret, group, left, width, laid, row.kind == Kind::Fence);
        }
        match &row.kind {
            Kind::Gap => {}
            Kind::Rule if caret.is_none() => {
                laid.rule = true;
                laid.height = px((em * self.look.line_height).round());
                // The rule keeps a caret position, so that clicks can reach it.
                let tone = Tone { color: transparent_black(), ..self.body() };
                laid.pieces.push(self.piece(text, content, &none, None, &[], tone, point(left, px(0.)), Some(width), TextAlign::Left));
            }
            Kind::Table { aligns, cells } => self.table(text, row, aligns, cells, caret, left, width, &mut laid),
            Kind::Code => {
                let tone = Tone { mono: true, weight: self.look.mono_weight, size: em * 0.92, ..self.body() };
                laid.pieces.push(self.piece(text, content, &none, None, &[], tone, point(left, px(0.)), Some(width), TextAlign::Left));
                laid.height = laid.pieces[0].height();
            }
            Kind::Image { alt, .. } => {
                let mut top = px(0.);
                if caret.is_some() || picture.is_none() {
                    let tone = Tone { color: self.look.muted, size: em * 0.92, ..self.body() };
                    let piece = self.piece(text, content.clone(), &none, None, &[], tone, point(left, px(0.)), Some(width), TextAlign::Left);
                    top = piece.height() + px(4.);
                    laid.pieces.push(piece);
                } else {
                    let tone = Tone { size: 1., color: transparent_black(), ..self.body() };
                    laid.pieces.push(self.piece(text, content.clone(), &none, None, &[], tone, point(left, px(0.)), None, TextAlign::Left));
                }
                laid.height = top;
                if let Some(picture) = picture {
                    let shown = fit(picture.size, width, px(720.));
                    laid.height += shown.height;
                    laid.picture = Some((picture, Bounds::new(point(left, top), shown)));
                }
                let _ = alt;
            }
            kind => {
                let mut tone = self.body();
                if let Kind::Heading(level) = kind {
                    tone.size = em * [1.85, 1.5, 1.25, 1.1, 1.0, 0.9][(*level as usize).clamp(1, 6) - 1];
                    tone.weight = FontWeight::BOLD;
                }
                if row.quote > 0 {
                    tone.color = self.look.muted;
                }
                if let Some(Marker::Task(true, _)) = row.marker {
                    tone.color = self.look.muted;
                    tone.strike = true;
                }
                let inline = inline::parse(&text[content.clone()]);
                laid.links = shift_links(&inline, content.start);
                let size = tone.size;
                let piece = self.piece(text, content, &inline, caret, &[], tone, point(left, px(0.)), Some(width), TextAlign::Left);
                laid.height = piece.height();
                let line = piece.line_height;
                laid.pieces.push(piece);
                laid.mark = row.marker.as_ref().map(|m| {
                    let mark = match m {
                        Marker::Bullet => Mark::Bullet(row.depth),
                        Marker::Number(n) => Mark::Number(self.small(&format!("{n}."), size, self.look.muted, false)),
                        Marker::Task(done, _) => Mark::Task { done: *done },
                    };
                    (mark, left, line)
                });
            }
        }
        laid
    }

    #[allow(clippy::too_many_arguments)]
    fn group_row(
        &self,
        text: &str,
        content: Range<usize>,
        caret: Option<usize>,
        group: InGroup,
        left: Pixels,
        width: Pixels,
        mut laid: Laid,
        fence: bool,
    ) -> Laid {
        let em = self.look.size;
        let at = point(left + px(PAD), px(0.));
        let inner = (width - px(2. * PAD)).max(px(40.));
        let none = Inline::default();
        if let Some(picture) = group.picture {
            // The picture stands in for the whole group and sits in its first row.
            let tone = Tone { size: 1., color: transparent_black(), ..self.body() };
            laid.pieces.push(self.piece(text, content, &none, None, &[], tone, at, None, TextAlign::Left));
            if group.first {
                let shown = fit(picture.size, width, px(900.));
                let bounds = Bounds::new(point(left + (width - shown.width) / 2., px(8.)), shown);
                laid.height = shown.height + px(16.);
                laid.picture = Some((picture, bounds));
            }
            return laid;
        }
        let hide = fence && !group.open;
        let tone = Tone {
            mono: true,
            weight: self.look.mono_weight,
            size: em * 0.88,
            color: if hide {
                transparent_black()
            } else if fence {
                self.look.muted
            } else {
                self.look.text
            },
            ..self.body()
        };
        let piece = self.piece(text, content, &none, caret, &group.colours, tone, at, Some(inner), TextAlign::Left);
        laid.height = if hide { px(PAD) } else { piece.height() };
        laid.pieces.push(piece);
        if group.first && !group.open {
            let word = match group.kind {
                GroupKind::Code(language) => language.as_str(),
                GroupKind::Math => "math",
                GroupKind::Front => "properties",
            };
            if !word.is_empty() {
                laid.label = Some(self.small(word, em * 0.75, self.look.muted, false));
            }
        }
        laid
    }

    #[allow(clippy::too_many_arguments)]
    fn table(
        &self,
        text: &str,
        row: &Row,
        aligns: &[Align],
        cells: &[Vec<Range<usize>>],
        caret: Option<usize>,
        left: Pixels,
        width: Pixels,
        laid: &mut Laid,
    ) {
        let (px_x, px_y) = (px(10.), px(6.));
        let count = cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let cell = |r: usize, c: usize, at, width, align| {
            let src = cells[r][c].start - row.range.start..cells[r][c].end - row.range.start;
            let inline = inline::parse(&text[src.clone()]);
            let mut tone = self.body();
            if r == 0 {
                tone.weight = FontWeight::SEMIBOLD;
            }
            (self.piece(text, src.clone(), &inline, caret, &[], tone, at, width, align), shift_links(&inline, src.start))
        };
        let mut natural = vec![px(36.); count];
        for (r, line) in cells.iter().enumerate() {
            for c in 0..line.len() {
                natural[c] = natural[c].max(cell(r, c, Point::default(), None, TextAlign::Left).0.width.ceil() + px(1.));
            }
        }
        let room = (width - px_x * 2. * count as f32).max(px(40. * count as f32));
        let total = natural.iter().fold(px(0.), |a, b| a + *b);
        if total > room {
            // Narrow columns keep their width; wide ones share the rest.
            let mut left_over = room;
            let mut wide: Vec<usize> = (0..count).collect();
            loop {
                let share = left_over / wide.len().max(1) as f32;
                let (small, big): (Vec<_>, Vec<_>) = wide.iter().partition(|c| natural[**c] <= share);
                if small.is_empty() || big.is_empty() {
                    for c in wide {
                        natural[c] = natural[c].min(share);
                    }
                    break;
                }
                for c in small {
                    left_over -= natural[c];
                }
                wide = big;
            }
        }
        let mut columns = vec![left];
        for w in &natural {
            columns.push(*columns.last().unwrap() + *w + px_x * 2.);
        }
        let mut rows = vec![px(0.)];
        for (r, line) in cells.iter().enumerate() {
            let top = *rows.last().unwrap();
            let mut tall = px((self.look.size * self.look.line_height).round());
            for c in 0..line.len() {
                let align = match aligns.get(c) {
                    Some(Align::Center) => TextAlign::Center,
                    Some(Align::Right) => TextAlign::Right,
                    _ => TextAlign::Left,
                };
                let (piece, links) = cell(r, c, point(columns[c] + px_x, top + px_y), Some(natural[c]), align);
                tall = tall.max(piece.height());
                laid.pieces.push(piece);
                laid.links.extend(links);
            }
            rows.push(top + tall + px_y * 2.);
        }
        laid.height = *rows.last().unwrap();
        laid.grid = Some(Grid { columns, rows });
    }
}

fn shift_links(inline: &Inline, by: usize) -> Vec<inline::Link> {
    inline
        .links
        .iter()
        .cloned()
        .map(|mut l| {
            l.outer = l.outer.start + by..l.outer.end + by;
            l.inner = l.inner.start + by..l.inner.end + by;
            l
        })
        .collect()
}

pub fn fit(natural: Size<Pixels>, width: Pixels, height: Pixels) -> Size<Pixels> {
    let scale = (width / natural.width).min(height / natural.height).min(1.);
    size(natural.width * scale, natural.height * scale)
}

/// Space above a row, given the row before it.
pub fn space_above(before: Option<&Row>, row: &Row, gap: bool, em: f32) -> Pixels {
    let Some(before) = before else { return px(0.) };
    let units = if before.group.is_some() && before.group == row.group || row.kind == Kind::Gap {
        0.
    } else if let Kind::Heading(level) = row.kind {
        if level <= 2 { 1.4 } else { 1.1 }
    } else if matches!(before.kind, Kind::Heading(_)) {
        0.5
    } else if row.marker.is_some() && (before.marker.is_some() || before.depth > 0) {
        if gap { 0.5 } else { 0.2 }
    } else if gap || before.group.is_some() || row.group.is_some() || row.marker.is_some() || before.marker.is_some() && row.depth == 0 {
        0.75
    } else {
        0.
    };
    px((units * em).round())
}

pub type Shared = Rc<Laid>;
