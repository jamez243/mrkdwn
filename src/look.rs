//! Colours and sizes of the note text.
use crate::themes::Colors;
use gpui::*;

#[derive(Clone, PartialEq)]
pub struct Look {
    pub font: SharedString,
    pub weight: FontWeight,
    pub mono: SharedString,
    pub mono_weight: FontWeight,
    pub size: f32,
    pub line_height: f32,
    pub theme: &'static Colors,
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
        color(self.theme.back)
    }

    pub fn code(&self, class: Class) -> Hsla {
        color(self.theme.code[class as usize])
    }
}

pub fn color(c: u32) -> Hsla {
    rgb(c).into()
}

/// In the order of `Colors::code`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Class {
    Keyword,
    Text,
    Comment,
    Number,
    Name,
}
