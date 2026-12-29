//! Colours and sizes of the note text.
use gpui::*;

#[derive(Clone, PartialEq)]
pub struct Look {
    pub font: SharedString,
    pub mono: SharedString,
    pub size: f32,
    pub line_height: f32,
    pub dark: bool,
    pub text: Hsla,
    pub muted: Hsla,
    pub border: Hsla,
    pub panel: Hsla,
    pub accent: Hsla,
    pub selection: Hsla,
    pub found: Hsla,
}

impl Look {
    pub fn background(&self) -> Hsla {
        if self.dark { rgb(0x161413).into() } else { white() }
    }

    /// Colours for code: keyword, string, comment, number, name.
    pub fn code(&self, class: Class) -> Hsla {
        let (light, dark) = match class {
            Class::Keyword => (0x9333ea, 0xc792ea),
            Class::Text => (0x15803d, 0xa5d6a7),
            Class::Comment => (0x8a817c, 0x8a817c),
            Class::Number => (0xb45309, 0xf6b26b),
            Class::Name => (0x1d4ed8, 0x82aaff),
        };
        rgb(if self.dark { dark } else { light }).into()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Class {
    Keyword,
    Text,
    Comment,
    Number,
    Name,
}
