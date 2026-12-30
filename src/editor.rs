//! The note editor: it shows Markdown as formatted text while you type.
use crate::{
    clip, code,
    layout::{self, Grid, InGroup, Mark, Shared, Shaper},
    look::{Class, Look},
    pictures::{self, Picture, Source},
};
use gpui::{prelude::*, *};
use gpui_component::{h_flex, v_flex, ActiveTheme};
use mrkdwn_core::{
    buffer::{Block, Buffer},
    copy,
    rows::{GroupKind, Kind},
};
use std::{
    collections::{hash_map::DefaultHasher, HashMap},
    hash::{Hash, Hasher},
    ops::Range,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

actions!(
    editor,
    [
        Left, Right, Up, Down, SelectLeft, SelectRight, SelectUp, SelectDown, WordLeft, WordRight, SelectWordLeft,
        SelectWordRight, Home, End, SelectHome, SelectEnd, Top, Bottom, SelectTop, SelectBottom, PageUp, PageDown,
        SelectPageUp, SelectPageDown, SelectAll, Backspace, Delete, DeleteWordLeft, DeleteWordRight, Enter, SoftBreak,
        ExitBlock, Tab, BackTab, Escape, Undo, Redo, Copy, Cut, Paste, PastePlain, CopyPlain, CopyMarkdown, CopyHtml,
        Bold, Italic, Strike, Code, Heading1, Heading2, Heading3, Heading4, Paragraph, Bullets, Numbers, Tasks, Quote,
        CodeBlock, EditLink, AddRow, DeleteRow, AddColumn, DeleteColumn, DeleteTable, AlignLeft, AlignCenter, AlignRight
    ]
);

const CONTEXT: &str = "NoteEditor";

pub fn keys() -> Vec<KeyBinding> {
    macro_rules! keys {
        ($($key:literal $action:expr),* $(,)?) => { vec![$(KeyBinding::new($key, $action, Some(CONTEXT))),*] };
    }
    keys![
        "left" Left, "right" Right, "up" Up, "down" Down,
        "shift-left" SelectLeft, "shift-right" SelectRight, "shift-up" SelectUp, "shift-down" SelectDown,
        "ctrl-left" WordLeft, "ctrl-right" WordRight, "ctrl-shift-left" SelectWordLeft, "ctrl-shift-right" SelectWordRight,
        "home" Home, "end" End, "shift-home" SelectHome, "shift-end" SelectEnd,
        "ctrl-home" Top, "ctrl-end" Bottom, "ctrl-shift-home" SelectTop, "ctrl-shift-end" SelectBottom,
        "pageup" PageUp, "pagedown" PageDown, "shift-pageup" SelectPageUp, "shift-pagedown" SelectPageDown,
        "ctrl-a" SelectAll, "backspace" Backspace, "shift-backspace" Backspace, "delete" Delete,
        "ctrl-backspace" DeleteWordLeft, "ctrl-delete" DeleteWordRight,
        "enter" Enter, "shift-enter" SoftBreak, "ctrl-enter" ExitBlock, "tab" Tab, "shift-tab" BackTab, "escape" Escape,
        "ctrl-z" Undo, "ctrl-y" Redo, "ctrl-shift-z" Redo,
        "ctrl-insert" Copy, "ctrl-c" Copy, "ctrl-x" Cut, "shift-insert" Paste, "ctrl-v" Paste, "ctrl-shift-v" PastePlain,
        "ctrl-b" Bold, "ctrl-i" Italic, "ctrl-shift-x" Strike, "ctrl-e" Code,
        "ctrl-alt-1" Heading1, "ctrl-alt-2" Heading2, "ctrl-alt-3" Heading3, "ctrl-alt-4" Heading4, "ctrl-alt-0" Paragraph,
        "ctrl-shift-8" Bullets, "ctrl-shift-7" Numbers, "ctrl-shift-9" Tasks, "ctrl-shift-b" Quote,
        "ctrl-alt-c" CodeBlock, "ctrl-k" EditLink,
    ]
}

pub enum Event {
    Changed,
    Open(String),
    OpenNote(String),
    EditLink,
    PickImage,
    PasteImage(Arc<Image>),
    Say(String),
}

enum Drawn {
    Busy,
    Ready(Picture),
    Failed,
}

struct Popup {
    /// Offset of the `/` or `[[` that opened it.
    from: usize,
    wiki: bool,
    items: Vec<(SharedString, SharedString)>,
    at: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Letter,
    Word,
    Line,
}

const COMMANDS: &[(&str, &str)] = &[
    ("Heading 1", "Large heading"),
    ("Heading 2", "Medium heading"),
    ("Heading 3", "Small heading"),
    ("Text", "Plain paragraph"),
    ("Bulleted list", "List with dots"),
    ("Numbered list", "List with numbers"),
    ("Task list", "List with check boxes"),
    ("Quote", "Quoted text"),
    ("Code block", "Code with colors"),
    ("Table", "Rows and columns"),
    ("Image", "Add a picture file"),
    ("Math", "Formula in LaTeX"),
    ("Diagram", "Mermaid diagram"),
    ("Divider", "Line across the page"),
    ("Note link", "Link to another note"),
];

pub struct Editor {
    pub buffer: Buffer,
    pub focus: FocusHandle,
    pub scroll: ScrollHandle,
    look: Arc<Look>,
    /// Folder that image paths start from.
    base: PathBuf,
    /// Copied text leaves out Markdown symbols.
    pub plain_copy: bool,
    /// Titles offered after `[[`.
    pub titles: Vec<SharedString>,
    pub matches: Vec<Range<usize>>,
    pub current_match: usize,

    rows: Vec<(Pixels, Shared)>,
    height: Pixels,
    width: Pixels,
    laid_for: u64,
    cache: HashMap<u64, Shared>,
    colours: HashMap<u64, Rc<Vec<(Range<usize>, Class)>>>,
    drawn: HashMap<Source, Drawn>,
    drawn_version: u64,

    reveal: Option<usize>,
    drag: Option<(Range<usize>, Unit)>,
    goal: Option<Pixels>,
    marked: Option<Range<usize>>,
    origin: Point<Pixels>,
    follow: bool,
    caret_on: bool,
    popup: Option<Popup>,
    popup_scroll: ScrollHandle,
    over_link: bool,
    _tasks: Vec<Task<()>>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<Event> for Editor {}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Editor {
    pub fn new(look: Look, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let blink = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(530)).await;
                let done = this.update_in(cx, |this, window, cx| {
                    if this.focus.is_focused(window) && window.is_window_active() {
                        this.caret_on = !this.caret_on;
                        cx.notify();
                    }
                });
                if done.is_err() {
                    break;
                }
            }
        });
        let subs = vec![
            cx.on_focus(&focus, window, |this, _, cx| {
                this.caret_on = true;
                this.set_reveal();
                cx.notify();
            }),
            cx.on_blur(&focus, window, |this, _, cx| {
                this.popup = None;
                this.reveal = None;
                cx.notify();
            }),
        ];
        Editor {
            buffer: Buffer::new(""),
            focus,
            scroll: ScrollHandle::new(),
            look: Arc::new(look),
            base: PathBuf::new(),
            plain_copy: false,
            titles: vec![],
            matches: vec![],
            current_match: 0,
            rows: vec![],
            height: px(0.),
            width: px(0.),
            laid_for: 0,
            cache: HashMap::new(),
            colours: HashMap::new(),
            drawn: HashMap::new(),
            drawn_version: 0,
            reveal: None,
            drag: None,
            goal: None,
            marked: None,
            origin: Point::default(),
            follow: false,
            caret_on: true,
            popup: None,
            popup_scroll: ScrollHandle::new(),
            over_link: false,
            _tasks: vec![blink],
            _subs: subs,
        }
    }

    /// Opens another text. `raw` shows the Markdown source.
    pub fn open(&mut self, text: &str, base: PathBuf, raw: bool, cx: &mut Context<Self>) {
        self.buffer = Buffer::new(text);
        self.buffer.set_raw(raw);
        self.base = base;
        self.matches.clear();
        self.popup = None;
        self.marked = None;
        self.reveal = None;
        self.laid_for = 0;
        self.drawn.clear();
        self.colours.clear();
        self.scroll.set_offset(Point::default());
        cx.notify();
    }

    pub fn set_raw(&mut self, raw: bool, cx: &mut Context<Self>) {
        self.buffer.set_raw(raw);
        self.laid_for = 0;
        self.popup = None;
        self.settle(cx);
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        if *self.look != look {
            self.look = Arc::new(look);
            self.cache.clear();
            self.laid_for = 0;
            cx.notify();
        }
    }

    /// Changes the text or the caret, then brings everything else in line.
    pub fn act(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Buffer)) {
        let before = self.buffer.version;
        f(&mut self.buffer);
        if self.buffer.version != before {
            self.marked = None;
            cx.emit(Event::Changed);
        }
        self.goal = None;
        self.settle(cx);
        self.update_popup(self.buffer.version != before);
    }

    fn settle(&mut self, cx: &mut Context<Self>) {
        self.caret_on = true;
        self.follow = true;
        self.set_reveal();
        cx.notify();
    }

    fn set_reveal(&mut self) {
        if self.drag.is_none() {
            self.reveal = self.buffer.selection().is_empty().then_some(self.buffer.head);
        }
    }

    /// Scrolls to and selects a range.
    pub fn show(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        self.buffer.select_range(range);
        self.settle(cx);
    }

    // ---- layout

    fn layout(&mut self, width: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let reveal = self.reveal.filter(|_| !self.buffer.raw() && self.focus.is_focused(window));
        let state = hash(&(self.buffer.version, f32::from(width).to_bits(), reveal, self.drawn_version)) | 1;
        if state == self.laid_for {
            return;
        }
        self.laid_for = state;
        self.width = width;
        let look = self.look.clone();
        let doc = self.buffer.doc().clone();
        let mut old = std::mem::take(&mut self.cache);
        let mut colours_old = std::mem::take(&mut self.colours);
        let mut y = px(0.);
        let mut before = None;
        let mut gap = false;
        self.rows.clear();
        for (n, row) in doc.rows.iter().enumerate() {
            let caret = reveal.filter(|c| row.range.start <= *c && *c <= row.range.end).map(|c| c - row.range.start);
            let mut in_group = None;
            let mut picture = None;
            let mut picture_key = 0;
            if let Some(index) = row.group {
                let group = &doc.groups[index];
                let open = reveal.is_some_and(|c| group.range.start <= c && c <= group.range.end);
                let body = self.buffer.text()[group.body.clone()].to_string();
                let source = match &group.kind {
                    _ if open || body.trim().is_empty() => None,
                    GroupKind::Math => Some(pictures::math_source(&body, &look)),
                    GroupKind::Code(l) if l == "mermaid" => Some(Source::Diagram { code: body.clone(), theme: look.theme }),
                    _ => None,
                };
                let drawn = source.and_then(|s| self.picture(s, window, cx));
                picture_key = drawn.as_ref().map_or(0, |p| p.image.id.0 + 1);
                let mut colours = vec![];
                if let GroupKind::Code(language) = &group.kind
                    && row.kind == Kind::Code
                {
                    let key = hash(&(&body, language));
                    let all = self
                        .colours
                        .entry(key)
                        .or_insert_with(|| {
                            colours_old.remove(&key).unwrap_or_else(|| Rc::new(code::colour(&body, language)))
                        })
                        .clone();
                    // From offsets in the body to offsets in the row.
                    let (from, to) = (row.range.start as isize - group.body.start as isize, row.range.end as isize - group.body.start as isize);
                    let first = all.partition_point(|(r, _)| (r.end as isize) <= from);
                    for (r, class) in &all[first..] {
                        if r.start as isize >= to {
                            break;
                        }
                        let (s, e) = ((r.start as isize - from).max(0), (r.end as isize).min(to) - from);
                        colours.push((s as usize..e as usize, *class));
                    }
                }
                let first = doc.rows.get(n.wrapping_sub(1)).is_none_or(|r| r.group != row.group);
                in_group = Some(InGroup { kind: &group.kind, first, open, picture: drawn, colours });
            } else if let Kind::Image { url, .. } = &row.kind
                && let Some(path) = self.image_path(url)
            {
                picture = self.picture(Source::File(path), window, cx);
                picture_key = picture.as_ref().map_or(0, |p| p.image.id.0 + 1);
            }
            let text = &self.buffer.text()[row.range.clone()];
            let state = in_group.as_ref().map(|g| (g.first, g.open, g.colours.clone(), format!("{:?}", g.kind)));
            let key = hash(&(
                text,
                caret,
                picture_key,
                f32::from(width).to_bits(),
                (row.quote, row.depth, format!("{:?}", row.marker.as_ref().map(std::mem::discriminant))),
                state,
                std::mem::discriminant(&row.kind),
            ));
            let laid = old.get(&key).or_else(|| self.cache.get(&key)).cloned().unwrap_or_else(|| {
                let shaper = Shaper { look: &look, width, window };
                Rc::new(shaper.row(text, row, caret, in_group, picture))
            });
            old.remove(&key);
            self.cache.insert(key, laid.clone());
            if !self.buffer.raw() {
                y += layout::space_above(before, row, gap, look.size);
            }
            gap = row.kind == Kind::Gap;
            if !gap {
                before = Some(row);
            }
            self.rows.push((y, laid.clone()));
            y += laid.height;
        }
        self.height = y;
    }

    pub fn image_path(&self, url: &str) -> Option<PathBuf> {
        if url.is_empty() || url.starts_with("http:") || url.starts_with("https:") || url.starts_with("data:") {
            return None;
        }
        let url = url.strip_prefix("file:///").unwrap_or(url);
        Some(self.base.join(mrkdwn_core::store::unescape_url(url)))
    }

    fn picture(&mut self, source: Source, window: &mut Window, cx: &mut Context<Self>) -> Option<Picture> {
        match self.drawn.get(&source) {
            Some(Drawn::Ready(p)) => return Some(p.clone()),
            Some(_) => return None,
            None => {}
        }
        self.drawn.insert(source.clone(), Drawn::Busy);
        let (scale, svg) = (window.scale_factor(), cx.svg_renderer());
        cx.spawn(async move |this, cx| {
            let work = {
                let source = source.clone();
                cx.background_executor().spawn(async move {
                    // A drawing library must not be able to take the app down.
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pictures::draw(&source, scale, &svg)))
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("drawing failed")))
                })
            };
            let result = work.await;
            this.update(cx, |this, cx| {
                this.drawn.insert(source, result.map_or(Drawn::Failed, Drawn::Ready));
                this.drawn_version += 1;
                cx.notify();
            })
            .ok();
        })
        .detach();
        None
    }

    // ---- positions

    fn row_top(&self, row: usize) -> Pixels {
        self.rows.get(row).map_or(px(0.), |r| r.0)
    }

    /// Caret box, inside the element.
    fn caret_box(&self, at: usize) -> Option<Bounds<Pixels>> {
        let doc = self.buffer.doc();
        let n = doc.row_at(at);
        let (row, (top, laid)) = (doc.rows.get(n)?, self.rows.get(n)?);
        let rel = at.checked_sub(row.range.start)?;
        let piece = laid.pieces.iter().find(|p| p.src.start <= rel && rel <= p.src.end)?;
        let p = piece.position(rel);
        Some(Bounds::new(point(p.x, *top + p.y), size(px(2.), piece.line_height)))
    }

    /// Text position nearest to a point inside the element.
    fn hit(&self, p: Point<Pixels>) -> usize {
        let doc = self.buffer.doc();
        let mut best: Option<(Pixels, Pixels, usize)> = None;
        let start = self.rows.partition_point(|(top, laid)| *top + laid.height < p.y).saturating_sub(2);
        for n in start..self.rows.len().min(doc.rows.len()) {
            let (top, laid) = &self.rows[n];
            if best.is_some_and(|b| *top - p.y > b.0) {
                break;
            }
            for piece in &laid.pieces {
                let y = *top + piece.at.y;
                let dy = (y - p.y).max(p.y - y - piece.height()).max(px(0.));
                let dx = (piece.at.x - p.x).max(p.x - piece.at.x - piece.width).max(px(0.));
                let dx = if laid.grid.is_some() { dx } else { px(0.) };
                if best.is_none_or(|b| (dy, dx) < (b.0, b.1)) {
                    let at = piece.hit(point(p.x, p.y - *top));
                    best = Some((dy, dx, doc.rows[n].range.start + at));
                }
            }
        }
        best.map_or(0, |b| b.2)
    }

    fn link_at(&self, p: Point<Pixels>) -> Option<(String, bool)> {
        let n = self.rows.partition_point(|(top, _)| *top <= p.y).checked_sub(1)?;
        let (top, laid) = &self.rows[n];
        let inside = point(p.x, p.y - *top);
        for link in &laid.links {
            for piece in laid.pieces.iter().filter(|x| x.src.start <= link.outer.start && link.outer.end <= x.src.end) {
                if piece.boxes(link.inner.clone()).iter().any(|b| b.contains(&inside)) {
                    return Some((link.url.clone(), link.wiki));
                }
            }
        }
        None
    }

    fn task_at(&self, p: Point<Pixels>) -> Option<usize> {
        let n = self.rows.partition_point(|(top, _)| *top <= p.y).checked_sub(1)?;
        let (top, laid) = &self.rows[n];
        let Some((Mark::Task { .. }, x, line)) = &laid.mark else { return None };
        let y = p.y - *top;
        (y <= *line && p.x > *x - px(28.) && p.x < *x).then_some(n)
    }

    /// Caret position `lines` screen lines away.
    fn vertical(&mut self, up: bool, lines: usize) -> usize {
        let Some(caret) = self.caret_box(self.buffer.head) else { return self.buffer.head };
        let x = *self.goal.get_or_insert(caret.origin.x);
        let mut y = caret.center().y;
        let mut at = self.buffer.head;
        for _ in 0..lines {
            let mut next: Option<Pixels> = None;
            let near = self.buffer.doc().row_at(at);
            let rows: Box<dyn Iterator<Item = usize>> =
                if up { Box::new((0..=near).rev()) } else { Box::new(near..self.rows.len()) };
            for n in rows {
                let (top, laid) = &self.rows[n];
                for m in laid.pieces.iter().filter(|p| p.line_height > px(3.) || laid.picture.is_some()).flat_map(|p| p.middles()) {
                    let m = *top + m;
                    let beyond = if up { m < y - px(1.) } else { m > y + px(1.) };
                    if beyond && next.is_none_or(|b| if up { m > b } else { m < b }) {
                        next = Some(m);
                    }
                }
                if next.is_some() {
                    break;
                }
            }
            let Some(m) = next else {
                let text = self.buffer.text().len();
                return self.buffer.doc().snap(if up { 0 } else { text }, up);
            };
            y = m;
            at = self.hit(point(x, m));
        }
        at
    }

    fn go(&mut self, up: bool, lines: usize, extend: bool, cx: &mut Context<Self>) {
        if self.popup_move(up, cx) {
            return;
        }
        let at = self.vertical(up, lines);
        let goal = self.goal;
        self.act(cx, |b| b.set_caret(at, extend));
        self.goal = goal;
    }

    fn page(&self) -> usize {
        let line = px(self.look.size * self.look.line_height);
        ((self.scroll.bounds().size.height / line) as usize).saturating_sub(2).max(1)
    }

    fn sideways(&mut self, forward: bool, word: bool, extend: bool, cx: &mut Context<Self>) {
        self.act(cx, |b| {
            let selection = b.selection();
            let at = match (forward, word) {
                _ if !extend && !word && !selection.is_empty() => {
                    if forward { selection.end } else { selection.start }
                }
                (true, false) => b.next(b.head),
                (false, false) => b.prev(b.head),
                (true, true) => b.next_word(b.head),
                (false, true) => b.prev_word(b.head),
            };
            b.set_caret(at, extend);
        });
    }

    fn line_edge(&mut self, end: bool, extend: bool, cx: &mut Context<Self>) {
        let at = self.buffer.head;
        let doc = self.buffer.doc();
        let n = doc.row_at(at);
        let start = doc.rows[n].range.start;
        let edge = self.rows.get(n).and_then(|(_, laid)| {
            let rel = at.checked_sub(start)?;
            let piece = laid.pieces.iter().find(|p| p.src.start <= rel && rel <= p.src.end)?;
            let ends = piece.line_ends(rel);
            Some(start + if end { ends.end } else { ends.start })
        });
        self.act(cx, |b| b.set_caret(edge.unwrap_or(at), extend));
    }

    // ---- popup

    fn update_popup(&mut self, typed: bool) {
        let head = self.buffer.head;
        let row = self.buffer.row();
        let old = self.popup.take();
        if (!typed && old.is_none()) || !self.buffer.selection().is_empty() || self.buffer.raw() {
            return;
        }
        if !matches!(row.kind, Kind::Text | Kind::Heading(_) | Kind::Table { .. }) || head < row.content.start {
            return;
        }
        let line = &self.buffer.text()[row.content.start..head];
        let (from, wiki, query) = if let Some(n) = line.rfind("[[").filter(|n| !line[*n..].contains("]]")) {
            (row.content.start + n, true, &line[n + 2..])
        } else if let Some(query) = line.strip_prefix('/').filter(|q| q.len() < 20 && !q.contains('/')) {
            (row.content.start, false, query)
        } else {
            return;
        };
        let find = query.to_lowercase();
        let mut items: Vec<(SharedString, SharedString)> = if wiki {
            self.titles.iter().filter(|t| t.to_lowercase().contains(&find)).take(50).map(|t| (t.clone(), "".into())).collect()
        } else {
            COMMANDS
                .iter()
                .filter(|(name, about)| {
                    name.to_lowercase().split(' ').any(|w| w.starts_with(&find))
                        || name.to_lowercase().starts_with(&find)
                        || (find.len() > 2 && about.to_lowercase().contains(&find))
                })
                .map(|(a, b)| ((*a).into(), (*b).into()))
                .collect()
        };
        if wiki {
            items.sort_by_key(|(t, _)| !t.to_lowercase().starts_with(&find));
        }
        if items.is_empty() {
            return;
        }
        let at = old.filter(|o| o.items == items).map_or(0, |o| o.at);
        self.popup = Some(Popup { from, wiki, items, at });
    }

    fn popup_move(&mut self, up: bool, cx: &mut Context<Self>) -> bool {
        let Some(popup) = &mut self.popup else { return false };
        let n = popup.items.len();
        popup.at = if up { (popup.at + n - 1) % n } else { (popup.at + 1) % n };
        self.popup_scroll.scroll_to_item(popup.at);
        cx.notify();
        true
    }

    fn popup_pick(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(popup) = self.popup.take() else { return false };
        let name = popup.items[popup.at].0.clone();
        let range = popup.from..self.buffer.head;
        if popup.wiki {
            self.act(cx, |b| {
                let mut range = range;
                if b.text()[range.end..].starts_with("]]") {
                    range.end += 2;
                }
                b.splice(range, &format!("[[{name}]]"));
            });
            self.popup = None;
            return true;
        }
        self.act(cx, |b| b.splice(range, ""));
        match name.as_ref() {
            "Image" => cx.emit(Event::PickImage),
            "Note link" => self.act(cx, |b| b.insert("[[")),
            name => self.act(cx, |b| match name {
                "Heading 1" => b.set_block(Block::Heading(1)),
                "Heading 2" => b.set_block(Block::Heading(2)),
                "Heading 3" => b.set_block(Block::Heading(3)),
                "Bulleted list" => b.set_block(Block::Bullet),
                "Numbered list" => b.set_block(Block::Number),
                "Task list" => b.set_block(Block::Task),
                "Quote" => b.set_block(Block::Quote),
                "Code block" => b.insert_block("```\n\n```", 4),
                "Table" => b.insert_block("|  |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |", 2),
                "Math" => b.insert_block("$$\n\n$$", 3),
                "Diagram" => b.insert_block("```mermaid\nflowchart LR\n  A[Start] --> B[End]\n```", 24),
                "Divider" => b.insert_block("---\n\n", 5),
                _ => b.set_block(Block::Text),
            }),
        }
        true
    }

    // ---- clipboard

    pub fn copy(&mut self, plain: Option<bool>, cx: &mut Context<Self>) -> bool {
        let range = self.buffer.selection();
        if range.is_empty() {
            return false;
        }
        // The source view copies the source, unless asked for something else.
        let source;
        let (buffer, range, plain) = if self.buffer.raw() {
            source = Buffer::new(&self.buffer.text()[range]);
            (&source, 0..source.text().len(), plain.unwrap_or(false))
        } else {
            (&self.buffer, range, plain.unwrap_or(self.plain_copy))
        };
        let markdown = copy::markdown(buffer, range.clone());
        let text = if plain { copy::plain(buffer, range.clone()) } else { markdown.clone() };
        let html = copy::html(buffer, range);
        if let Err(e) = clip::put(&text, Some(&html), &markdown) {
            cx.emit(Event::Say(format!("Could not copy: {e}")));
            return false;
        }
        true
    }

    fn paste(&mut self, plain: bool, cx: &mut Context<Self>) {
        let raw = self.buffer.raw();
        if let Some(text) = clip::get(plain || raw) {
            let text = text.replace("\r\n", "\n");
            let selection = self.buffer.selection();
            let is_url = !text.contains(char::is_whitespace) && (text.starts_with("https://") || text.starts_with("http://"));
            if is_url && !selection.is_empty() && !raw && !matches!(self.buffer.row().kind, Kind::Code) {
                let label = self.buffer.text()[selection.clone()].to_string();
                if !label.contains('\n') {
                    return self.act(cx, |b| b.set_link(selection, &label, &text));
                }
            }
            return self.act(cx, |b| b.insert(&text));
        }
        let image = cx.read_from_clipboard().and_then(|item| {
            item.entries().iter().find_map(|e| match e {
                ClipboardEntry::Image(image) => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = image {
            cx.emit(Event::PasteImage(Arc::new(image)));
        }
    }

    // ---- mouse

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let p = event.position - self.origin;
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        self.popup = None;
        if event.button == MouseButton::Right {
            cx.propagate();
            let at = self.hit(p);
            let s = self.buffer.selection();
            if at < s.start || at > s.end || s.is_empty() {
                self.act(cx, |b| b.set_caret(at, false));
            }
            return;
        }
        if let Some(row) = self.task_at(p) {
            return self.act(cx, |b| b.toggle_task(row));
        }
        if event.modifiers.control
            && let Some((url, wiki)) = self.link_at(p)
        {
            cx.emit(if wiki { Event::OpenNote(url) } else { Event::Open(url) });
            return;
        }
        let at = self.hit(p);
        let unit = match event.click_count {
            1 => Unit::Letter,
            2 => Unit::Word,
            _ => Unit::Line,
        };
        if event.modifiers.shift {
            self.act(cx, |b| b.set_caret(at, true));
            let anchor = self.buffer.anchor;
            self.drag = Some((anchor..anchor, Unit::Letter));
            return;
        }
        let range = self.unit(at, unit);
        self.act(cx, |b| b.select_range(range.clone()));
        self.follow = false;
        self.drag = Some((range, unit));
    }

    /// A click in the margin or below the text.
    pub fn press_outside(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.mouse_down(event, window, cx);
    }

    fn unit(&self, at: usize, unit: Unit) -> Range<usize> {
        match unit {
            Unit::Letter => at..at,
            Unit::Word => self.buffer.word_at(at),
            Unit::Line => self.buffer.line_at(at),
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let p = event.position - self.origin;
        let Some((from, unit)) = self.drag.clone() else {
            let over = event.modifiers.control && self.link_at(p).is_some() || self.task_at(p).is_some();
            if over != self.over_link {
                self.over_link = over;
                cx.notify();
            }
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            return self.mouse_up(cx);
        }
        let to = self.unit(self.hit(p), unit);
        let head = self.buffer.head;
        self.act(cx, |b| {
            if to.start < from.start {
                b.set_caret(from.end, false);
                b.set_caret(to.start, true);
            } else {
                b.set_caret(from.start, false);
                b.set_caret(to.end.max(from.end), true);
            }
        });
        self.follow = head != self.buffer.head;
    }

    fn mouse_up(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.set_reveal();
            cx.notify();
        }
    }

    // ---- text input helpers

    fn to16(&self, at: usize) -> usize {
        self.buffer.text()[..at].encode_utf16().count()
    }

    fn from16(&self, at: usize) -> usize {
        let mut left = at;
        for (i, c) in self.buffer.text().char_indices() {
            if left == 0 {
                return i;
            }
            left = left.saturating_sub(c.len_utf16());
        }
        self.buffer.text().len()
    }

    fn range16(&self, r: &Range<usize>) -> Range<usize> {
        self.to16(r.start)..self.to16(r.end)
    }

    fn on_enter(&mut self, _: &Enter, _: &mut Window, cx: &mut Context<Self>) {
        if !self.popup_pick(cx) {
            self.act(cx, |b| b.enter());
            self.popup = None;
        }
    }

    fn on_tab(&mut self, _: &Tab, _: &mut Window, cx: &mut Context<Self>) {
        if !self.popup_pick(cx) {
            self.act(cx, |b| b.tab(false));
        }
    }

    fn on_escape(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        if self.popup.take().is_none() {
            cx.propagate();
        }
        cx.notify();
    }

    fn on_code_block(&mut self, _: &CodeBlock, _: &mut Window, cx: &mut Context<Self>) {
        self.act(cx, |b| b.insert_block("```\n\n```", 4));
    }

    fn popup_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let popup = self.popup.as_ref()?;
        let caret = self.caret_box(popup.from)?;
        let at = self.origin + caret.origin;
        let theme = cx.theme();
        let list = v_flex()
            .id("popup")
            .occlude()
            .w(px(280.))
            .max_h(px(300.))
            .overflow_y_scroll()
            .track_scroll(&self.popup_scroll)
            .p_1()
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .shadow_lg()
            .text_sm()
            .children(popup.items.iter().enumerate().map(|(n, (name, about))| {
                h_flex()
                    .id(n)
                    .justify_between()
                    .gap_3()
                    .px_2()
                    .py_1()
                    .rounded(theme.radius)
                    .when(n == popup.at, |d| d.bg(theme.accent))
                    .hover(|d| d.bg(theme.accent))
                    .child(div().truncate().child(name.clone()))
                    .child(div().text_xs().whitespace_nowrap().text_color(theme.muted_foreground).child(about.clone()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(p) = &mut this.popup {
                                p.at = n;
                            }
                            this.popup_pick(cx);
                        }),
                    )
            }));
        Some(deferred(
            anchored().position(at + point(px(0.), caret.size.height + px(4.))).snap_to_window_with_margin(px(8.)).child(list),
        ))
    }
}

pub fn hash(value: &impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

impl EntityInputHandler for Editor {
    fn text_for_range(&mut self, range: Range<usize>, actual: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let range = self.from16(range.start)..self.from16(range.end);
        actual.replace(self.range16(&range));
        Some(self.buffer.text()[range].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let range = self.buffer.selection();
        Some(UTF16Selection { range: self.range16(&range), reversed: self.buffer.head < self.buffer.anchor })
    }

    fn set_selected_text_range(&mut self, range: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        let range = self.from16(range.start)..self.from16(range.end);
        self.act(cx, |b| b.select_range(range));
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.buffer.text().encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.range16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        let range = range.map(|r| self.from16(r.start)..self.from16(r.end)).or(self.marked.take());
        self.act(cx, |b| match range {
            Some(r) => b.splice(r, text),
            None => b.insert(text),
        });
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range.map(|r| self.from16(r.start)..self.from16(r.end)).or(self.marked.take()).unwrap_or(self.buffer.selection());
        let start = range.start;
        self.act(cx, |b| b.splice(range, text));
        self.marked = (!text.is_empty()).then(|| start..start + text.len());
        if let Some(s) = selected {
            let base = self.to16(start);
            let at = self.from16(base + s.end);
            self.buffer.set_caret(at, false);
        }
    }

    fn bounds_for_range(&mut self, range: Range<usize>, _: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let caret = self.caret_box(self.from16(range.start))?;
        Some(Bounds::new(self.origin + caret.origin, caret.size))
    }

    fn character_index_for_point(&mut self, p: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.to16(self.hit(p - self.origin)))
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        macro_rules! on {
            ($div:expr, $($action:ident => |$this:ident, $cx:ident| $body:expr),* $(,)?) => {
                $div$(.on_action(cx.listener(|$this, _: &$action, _, $cx| { $body; })))*
            };
        }
        let area = div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .on_action(cx.listener(Self::on_enter))
            .on_action(cx.listener(Self::on_tab))
            .on_action(cx.listener(Self::on_escape))
            .on_action(cx.listener(Self::on_code_block));
        let area = on!(area,
            Left => |t, cx| t.sideways(false, false, false, cx),
            Right => |t, cx| t.sideways(true, false, false, cx),
            SelectLeft => |t, cx| t.sideways(false, false, true, cx),
            SelectRight => |t, cx| t.sideways(true, false, true, cx),
            WordLeft => |t, cx| t.sideways(false, true, false, cx),
            WordRight => |t, cx| t.sideways(true, true, false, cx),
            SelectWordLeft => |t, cx| t.sideways(false, true, true, cx),
            SelectWordRight => |t, cx| t.sideways(true, true, true, cx),
            Up => |t, cx| t.go(true, 1, false, cx),
            Down => |t, cx| t.go(false, 1, false, cx),
            SelectUp => |t, cx| t.go(true, 1, true, cx),
            SelectDown => |t, cx| t.go(false, 1, true, cx),
            PageUp => |t, cx| t.go(true, t.page(), false, cx),
            PageDown => |t, cx| t.go(false, t.page(), false, cx),
            SelectPageUp => |t, cx| t.go(true, t.page(), true, cx),
            SelectPageDown => |t, cx| t.go(false, t.page(), true, cx),
            Home => |t, cx| t.line_edge(false, false, cx),
            End => |t, cx| t.line_edge(true, false, cx),
            SelectHome => |t, cx| t.line_edge(false, true, cx),
            SelectEnd => |t, cx| t.line_edge(true, true, cx),
            Top => |t, cx| t.act(cx, |b| b.set_caret(0, false)),
            Bottom => |t, cx| t.act(cx, |b| b.set_caret(usize::MAX, false)),
            SelectTop => |t, cx| t.act(cx, |b| b.set_caret(0, true)),
            SelectBottom => |t, cx| t.act(cx, |b| b.set_caret(usize::MAX, true)),
            SelectAll => |t, cx| {
                t.act(cx, |b| b.select_all());
                t.follow = false;
            },
        );
        let area = on!(area,
            Backspace => |t, cx| t.act(cx, |b| b.backspace(false)),
            Delete => |t, cx| t.act(cx, |b| b.delete(false)),
            DeleteWordLeft => |t, cx| t.act(cx, |b| b.backspace(true)),
            DeleteWordRight => |t, cx| t.act(cx, |b| b.delete(true)),
            SoftBreak => |t, cx| t.act(cx, |b| b.soft_break()),
            ExitBlock => |t, cx| t.act(cx, |b| b.exit_block()),
            BackTab => |t, cx| t.act(cx, |b| b.tab(true)),
            Undo => |t, cx| t.act(cx, |b| { b.undo(); }),
            Redo => |t, cx| t.act(cx, |b| { b.redo(); }),
            Copy => |t, cx| t.copy(None, cx),
            Cut => |t, cx| if t.copy(None, cx) { t.act(cx, |b| b.delete_selection()) },
            CopyPlain => |t, cx| t.copy(Some(true), cx),
            CopyMarkdown => |t, cx| t.copy(Some(false), cx),
            Paste => |t, cx| t.paste(false, cx),
            PastePlain => |t, cx| t.paste(true, cx),
            Bold => |t, cx| t.act(cx, |b| b.toggle_mark("**")),
            Italic => |t, cx| t.act(cx, |b| b.toggle_mark("*")),
            Strike => |t, cx| t.act(cx, |b| b.toggle_mark("~~")),
            Code => |t, cx| t.act(cx, |b| b.toggle_mark("`")),
        );
        let area = on!(area,
            Heading1 => |t, cx| t.act(cx, |b| b.set_block(Block::Heading(1))),
            Heading2 => |t, cx| t.act(cx, |b| b.set_block(Block::Heading(2))),
            Heading3 => |t, cx| t.act(cx, |b| b.set_block(Block::Heading(3))),
            Heading4 => |t, cx| t.act(cx, |b| b.set_block(Block::Heading(4))),
            Paragraph => |t, cx| t.act(cx, |b| b.set_block(Block::Text)),
            Bullets => |t, cx| t.act(cx, |b| b.set_block(Block::Bullet)),
            Numbers => |t, cx| t.act(cx, |b| b.set_block(Block::Number)),
            Tasks => |t, cx| t.act(cx, |b| b.set_block(Block::Task)),
            Quote => |t, cx| t.act(cx, |b| b.set_block(Block::Quote)),
            EditLink => |_t, cx| cx.emit(Event::EditLink),
            AddRow => |t, cx| t.act(cx, |b| b.table_add_row()),
            DeleteRow => |t, cx| t.act(cx, |b| b.table_delete_row()),
            AddColumn => |t, cx| t.act(cx, |b| b.table_add_column()),
            DeleteColumn => |t, cx| t.act(cx, |b| b.table_delete_column()),
            DeleteTable => |t, cx| t.act(cx, |b| b.delete_table()),
            AlignLeft => |t, cx| t.act(cx, |b| b.table_align(mrkdwn_core::rows::Align::Left)),
            AlignCenter => |t, cx| t.act(cx, |b| b.table_align(mrkdwn_core::rows::Align::Center)),
            AlignRight => |t, cx| t.act(cx, |b| b.table_align(mrkdwn_core::rows::Align::Right)),
        );
        area.cursor(if self.over_link { CursorStyle::PointingHand } else { CursorStyle::IBeam })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(|t, _, _, cx| t.mouse_up(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|t, _, _, cx| t.mouse_up(cx)))
            .child(Surface { editor: cx.entity() })
            .children(self.popup_view(cx))
    }
}

/// Paints the note.
struct Surface {
    editor: Entity<Editor>,
}

impl Element for Surface {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, _: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let editor = self.editor.clone();
        let id = window.request_measured_layout(style, move |known, space, window, cx| {
            let width = known.width.unwrap_or(match space.width {
                AvailableSpace::Definite(w) => w,
                _ => px(600.),
            });
            let height = editor.update(cx, |e, cx| {
                e.layout(width, window, cx);
                e.height
            });
            size(width, height)
        });
        (id, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.editor.update(cx, |e, cx| {
            e.layout(bounds.size.width, window, cx);
            e.origin = bounds.origin;
            if !std::mem::take(&mut e.follow) {
                return;
            }
            let Some(caret) = e.caret_box(e.buffer.head) else { return };
            let view = e.scroll.bounds();
            let (top, bottom) = (e.origin.y + caret.top() - px(24.), e.origin.y + caret.bottom() + px(32.));
            let by = if top < view.top() {
                view.top() - top
            } else if bottom > view.bottom() {
                view.bottom() - bottom
            } else {
                return;
            };
            let old = e.scroll.offset();
            let y = (old.y + by).min(px(0.));
            if y != old.y && view.size.height > px(0.) {
                e.scroll.set_offset(point(old.x, y));
                cx.on_next_frame(window, |_, _, cx| cx.notify());
            }
        });
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let focus = self.editor.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.editor.clone()), cx);
        let view = window.content_mask().bounds;
        let (from, to) = (view.top() - bounds.top(), view.bottom() - bounds.top());

        let e = self.editor.read(cx);
        let look = e.look.clone();
        let doc = e.buffer.doc();
        let first = e.rows.partition_point(|(top, laid)| *top + laid.height < from - px(40.));
        let shown: Vec<(usize, Pixels, Shared)> = e.rows[first..]
            .iter()
            .enumerate()
            .take_while(|(_, (top, _))| *top < to)
            .map(|(n, (top, laid))| (first + n, *top, laid.clone()))
            .collect();
        let selection = e.buffer.selection();
        let caret = (focus.is_focused(window) && e.caret_on && window.is_window_active()).then(|| e.caret_box(e.buffer.head)).flatten();

        // Backgrounds: code blocks and quote bars.
        let mut quads = vec![];
        let mut seen = None;
        for (n, _, laid) in &shown {
            let row = &doc.rows[*n];
            if row.quote > 0 {
                let last = doc.rows.get(n + 1).is_some_and(|r| r.quote == row.quote);
                let top = e.row_top(*n);
                let bottom = if last { e.row_top(n + 1) } else { top + laid.height };
                for q in 0..row.quote {
                    let at = bounds.origin + point(px(18. * q as f32), top);
                    quads.push(fill(Bounds::new(at, size(px(3.), bottom - top)), look.border));
                }
            }
            if row.group.is_some() && row.group != seen {
                seen = row.group;
                let start = doc.rows[..*n].iter().rposition(|r| r.group != row.group).map_or(0, |i| i + 1);
                let end = n + doc.rows[*n..].iter().take_while(|r| r.group == row.group).count() - 1;
                if e.rows[start].1.picture.is_none() {
                    let left = px(layout::INDENT * row.depth as f32 + 18. * row.quote as f32);
                    let (top, bottom) = (e.rows[start].0, e.rows[end].0 + e.rows[end].1.height);
                    let area = Bounds::from_corners(bounds.origin + point(left, top), bounds.origin + point(bounds.size.width, bottom));
                    quads.push(fill(area, look.panel).corner_radii(px(6.)));
                }
            }
        }
        for (n, top, laid) in &shown {
            let at = bounds.origin + point(px(0.), *top);
            if let Some(Grid { columns, rows }) = &laid.grid {
                let (left, right) = (columns[0], *columns.last().unwrap());
                let area = |a, b, c, d| Bounds::from_corners(at + point(a, b), at + point(c, d));
                quads.push(fill(area(left, rows[0], right, rows[1]), look.panel));
                for y in rows {
                    quads.push(fill(area(left, *y, right + px(1.), *y + px(1.)), look.border));
                }
                for x in columns {
                    quads.push(fill(area(*x, px(0.), *x + px(1.), *rows.last().unwrap()), look.border));
                }
            }
            let row = &doc.rows[*n];
            let rel = |r: &Range<usize>| {
                (r.start <= row.range.end && r.end >= row.range.start)
                    .then(|| r.start.saturating_sub(row.range.start)..r.end - row.range.start)
            };
            let mut mark = |range: &Range<usize>, color: Hsla| {
                let Some(r) = rel(range) else { return };
                if let Some((_, area)) = &laid.picture
                    && r.start == 0
                    && range.end >= row.range.end
                    && !range.is_empty()
                {
                    quads.push(fill(Bounds::new(at + area.origin - point(px(4.), px(4.)), area.size + size(px(8.), px(8.))), color));
                    return;
                }
                for piece in &laid.pieces {
                    for b in piece.boxes(r.clone()) {
                        quads.push(fill(Bounds::new(at + b.origin, b.size), color));
                    }
                }
            };
            for (i, found) in e.matches.iter().enumerate() {
                mark(found, if i == e.current_match { look.found } else { look.found.opacity(0.4) });
            }
            if !selection.is_empty() {
                mark(&selection, look.selection);
            }
            if let Some(marked) = &e.marked
                && let Some(r) = rel(marked)
            {
                for b in laid.pieces.iter().flat_map(|p| p.boxes(r.clone())) {
                    quads.push(fill(Bounds::new(at + b.origin + point(px(0.), b.size.height - px(3.)), size(b.size.width, px(1.))), look.text));
                }
            }
            if laid.rule {
                let y = laid.height / 2.;
                quads.push(fill(Bounds::new(at + point(px(0.), y), size(bounds.size.width, px(1.))), look.border));
            }
            match &laid.mark {
                Some((Mark::Bullet(depth), x, line)) => {
                    let c = at + point(*x - px(14.), *line / 2.);
                    let r = px(look.size * 0.17);
                    let dot = Bounds::new(c - point(r, r), size(r * 2., r * 2.));
                    quads.push(match depth % 3 {
                        2 => outline(dot, look.muted, BorderStyle::Solid).corner_radii(r),
                        0 => fill(dot, look.muted),
                        _ => fill(dot, look.muted).corner_radii(r),
                    });
                }
                Some((Mark::Task { done }, x, line)) => {
                    let s = px((look.size * 1.05).round());
                    let area = Bounds::new(at + point(*x - s - px(7.), (*line - s) / 2.), size(s, s));
                    quads.push(if *done {
                        fill(area, look.text).corner_radii(px(4.))
                    } else {
                        outline(area, look.muted, BorderStyle::Solid).corner_radii(px(4.))
                    });
                }
                _ => {}
            }
        }
        let background = look.background();
        for q in quads {
            window.paint_quad(q);
        }
        for (_, top, laid) in &shown {
            let at = bounds.origin + point(px(0.), *top);
            if let Some((picture, area)) = &laid.picture {
                let area = Bounds::new(at + area.origin, area.size);
                window.paint_image(area, area, Corners::all(px(4.)), picture.image.clone(), 0, false).ok();
            }
            for piece in &laid.pieces {
                piece.paint(at, window, cx);
            }
            match &laid.mark {
                Some((Mark::Number(line), x, tall)) => {
                    line.paint(at + point(*x - px(7.) - line.width(), px(0.)), *tall, TextAlign::Left, None, window, cx).ok();
                }
                Some((Mark::Task { done: true }, x, tall)) => {
                    let s = (look.size * 1.05).round();
                    let o = at + point(*x - px(s) - px(7.), (*tall - px(s)) / 2.);
                    let mut path = PathBuilder::stroke(px(1.8));
                    path.move_to(o + point(px(s * 0.24), px(s * 0.52)));
                    path.line_to(o + point(px(s * 0.43), px(s * 0.7)));
                    path.line_to(o + point(px(s * 0.77), px(s * 0.32)));
                    if let Ok(path) = path.build() {
                        window.paint_path(path, background);
                    }
                }
                _ => {}
            }
            if let Some(label) = &laid.label {
                let x = bounds.size.width - label.width() - px(layout::PAD);
                label.paint(at + point(x, px(6.)), px(look.size), TextAlign::Left, None, window, cx).ok();
            }
        }
        if let Some(caret) = caret {
            window.paint_quad(fill(Bounds::new(bounds.origin + caret.origin + point(px(-1.), px(2.)), caret.size - size(px(0.5), px(4.))), look.text));
        }
    }
}
