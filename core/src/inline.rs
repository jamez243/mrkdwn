//! Formatting inside one line of text.
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use std::ops::Range;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Hash)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
}

/// Symbols that stay hidden until the caret touches `owner`.
#[derive(Clone, PartialEq, Debug)]
pub struct Hide {
    pub range: Range<usize>,
    pub owner: Range<usize>,
}

/// A formatted stretch: `open` and `close` are its symbols, around `range`.
#[derive(Clone, PartialEq, Debug)]
pub struct Wrap {
    pub outer: Range<usize>,
    pub inner: Range<usize>,
    pub style: Style,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Link {
    pub outer: Range<usize>,
    pub inner: Range<usize>,
    pub url: String,
    pub wiki: bool,
    pub image: bool,
}

/// Offsets are relative to the parsed text.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Inline {
    pub hides: Vec<Hide>,
    pub wraps: Vec<Wrap>,
    pub links: Vec<Link>,
}

struct Open {
    outer: Range<usize>,
    inner: Option<Range<usize>>,
    style: Style,
    link: Option<(String, bool, bool)>,
}

pub fn parse(text: &str) -> Inline {
    let mut out = Inline::default();
    if !text.contains(['*', '_', '`', '[', '\\', '~', '<', ':', '!']) {
        return out;
    }
    // A leading dot keeps text such as "1. a" or "# a" from starting a block.
    let source = format!(".{text}");
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_WIKILINKS;
    let shift = |r: Range<usize>| r.start.saturating_sub(1)..r.end.saturating_sub(1);
    let mut stack: Vec<Open> = Vec::new();
    let mut last_text_end = 0;

    for (event, range) in Parser::new_ext(&source, options).into_offset_iter() {
        let range = shift(range);
        let mut open = |style: Style, link| {
            stack.push(Open { outer: range.clone(), inner: None, style, link })
        };
        match event {
            Event::Start(Tag::Strong) => open(Style { bold: true, ..Default::default() }, None),
            Event::Start(Tag::Emphasis) => open(Style { italic: true, ..Default::default() }, None),
            Event::Start(Tag::Strikethrough) => {
                open(Style { strike: true, ..Default::default() }, None)
            }
            Event::Start(Tag::Link { link_type, dest_url, .. }) => {
                let wiki = matches!(link_type, LinkType::WikiLink { .. });
                let style = Style { link: true, ..Default::default() };
                open(style, Some((dest_url.to_string(), wiki, false)))
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                let style = Style { link: true, ..Default::default() };
                open(style, Some((dest_url.to_string(), false, true)))
            }
            Event::End(
                TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough | TagEnd::Link | TagEnd::Image,
            ) => {
                let Some(open) = stack.pop() else { continue };
                let outer = open.outer;
                let inner = open.inner.unwrap_or(outer.end..outer.end);
                grow(&mut stack, &outer);
                for range in [outer.start..inner.start, inner.end..outer.end] {
                    if !range.is_empty() && !inner.is_empty() {
                        out.hides.push(Hide { range, owner: outer.clone() });
                    }
                }
                if let Some((url, wiki, image)) = open.link {
                    out.links.push(Link { outer: outer.clone(), inner: inner.clone(), url, wiki, image });
                }
                out.wraps.push(Wrap { outer, inner, style: open.style });
            }
            Event::Code(_) => {
                grow(&mut stack, &range);
                let raw = &text[range.clone()];
                let ticks = raw.bytes().take_while(|b| *b == b'`').count();
                let inner = range.start + ticks..range.end - ticks;
                out.hides.push(Hide { range: range.start..inner.start, owner: range.clone() });
                out.hides.push(Hide { range: inner.end..range.end, owner: range.clone() });
                let style = Style { code: true, ..Default::default() };
                out.wraps.push(Wrap { outer: range.clone(), inner, style });
                last_text_end = range.end;
            }
            Event::Text(_) | Event::InlineHtml(_) | Event::Html(_) => {
                // A backslash that escapes a symbol belongs to no text event.
                if range.start > last_text_end
                    && range.start - last_text_end == 1
                    && text.as_bytes().get(last_text_end) == Some(&b'\\')
                {
                    out.hides.push(Hide {
                        range: last_text_end..range.start,
                        owner: last_text_end..range.start + 1,
                    });
                }
                last_text_end = range.end;
                grow(&mut stack, &range);
            }
            _ => {}
        }
    }
    bare_urls(text, &mut out);
    out.hides.sort_by_key(|h| h.range.start);
    out
}

fn grow(stack: &mut [Open], range: &Range<usize>) {
    if let Some(top) = stack.last_mut() {
        top.inner = Some(match top.inner.take() {
            Some(r) => r.start.min(range.start)..r.end.max(range.end),
            None => range.clone(),
        });
    }
}

fn bare_urls(text: &str, out: &mut Inline) {
    for scheme in ["https://", "http://"] {
        for (start, _) in text.match_indices(scheme) {
            let taken = |r: &Range<usize>| r.start <= start && start < r.end;
            if out.links.iter().any(|l| taken(&l.outer))
                || out.wraps.iter().any(|w| w.style.code && taken(&w.outer))
            {
                continue;
            }
            let rest = &text[start..];
            let end = rest
                .find(|c: char| c.is_whitespace() || "<>\"`|*".contains(c))
                .unwrap_or(rest.len());
            let url = rest[..end].trim_end_matches(['.', ',', ')', ';', ':', '!', '?', '\'']);
            if url.len() <= scheme.len() {
                continue;
            }
            let range = start..start + url.len();
            out.links.push(Link {
                outer: range.clone(),
                inner: range.clone(),
                url: url.to_string(),
                wiki: false,
                image: false,
            });
            let style = Style { link: true, ..Default::default() };
            out.wraps.push(Wrap { outer: range.clone(), inner: range, style });
        }
    }
}

impl Inline {
    pub fn style_at(&self, offset: usize) -> Style {
        let mut style = Style::default();
        for w in self.wraps.iter().filter(|w| w.outer.start <= offset && offset < w.outer.end) {
            style.bold |= w.style.bold;
            style.italic |= w.style.italic;
            style.strike |= w.style.strike;
            style.code |= w.style.code;
            style.link |= w.style.link;
        }
        style
    }

    /// Hidden ranges, given the caret position (or `None` to hide them all).
    pub fn hidden(&self, caret: Option<usize>) -> Vec<Range<usize>> {
        let mut ranges: Vec<Range<usize>> = self
            .hides
            .iter()
            .filter(|h| caret.is_none_or(|c| c < h.owner.start || c > h.owner.end))
            .map(|h| h.range.clone())
            .collect();
        ranges.sort_by_key(|r| r.start);
        ranges
    }

    /// The text without its symbols.
    pub fn plain(&self, text: &str, range: Range<usize>) -> String {
        let mut out = String::new();
        let mut at = range.start;
        for hide in self.hidden(None) {
            let (s, e) = (hide.start.max(at), hide.end.min(range.end));
            if s < e || (hide.start >= at && hide.start < range.end) {
                out.push_str(&text[at..s.max(at)]);
                at = at.max(e);
            }
        }
        if at < range.end {
            out.push_str(&text[at..range.end]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> String {
        parse(text).plain(text, 0..text.len())
    }

    #[test]
    fn hides_symbols() {
        assert_eq!(plain("a **bold** and *it* `c` ~~s~~"), "a bold and it c s");
        assert_eq!(plain("***both***"), "both");
        assert_eq!(plain("[text](https://x.y) end"), "text end");
        assert_eq!(plain("see [[My note]]"), "see My note");
        assert_eq!(plain(r"5 \* 3"), "5 * 3");
        assert_eq!(plain("snake_case_name 2 * 3 * 4"), "snake_case_name 2 * 3 * 4");
        assert_eq!(plain("**a *b* c**"), "a b c");
        assert_eq!(plain("# not a heading **x**"), "# not a heading x");
        assert_eq!(plain("é **ü** 🙂 *x*"), "é ü 🙂 x");
        assert_eq!(plain("**unclosed"), "**unclosed");
    }

    #[test]
    fn finds_links() {
        let i = parse("go https://a.b/c, or [x](y)");
        let urls: Vec<_> = i.links.iter().map(|l| l.url.as_str()).collect();
        assert_eq!(urls, ["y", "https://a.b/c"]);
    }

    #[test]
    fn caret_reveals_only_its_own_symbols() {
        let i = parse("**a** **b**");
        assert_eq!(i.hidden(Some(2)), vec![6..8, 9..11]);
    }
}
