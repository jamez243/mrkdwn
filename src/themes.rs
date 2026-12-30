//! The colour themes. Each one colours the whole window, not only the note.

#[derive(PartialEq, Eq, Hash, Debug)]
pub struct Colors {
    pub name: &'static str,
    pub dark: bool,
    pub back: u32,
    /// Notes list and title bar.
    pub side: u32,
    /// Code blocks, table heads, buttons.
    pub panel: u32,
    pub hover: u32,
    pub border: u32,
    pub text: u32,
    pub muted: u32,
    /// Links and switches.
    pub accent: u32,
    pub select: u32,
    pub found: u32,
    /// Code: keyword, string, comment, number, name.
    pub code: [u32; 5],
}

/// The first light one and the first dark one are the usual colours.
#[rustfmt::skip]
pub static THEMES: &[Colors] = &[
    Colors { name: "Paper", dark: false, back: 0xffffff, side: 0xfafaf9, panel: 0xf5f5f4, hover: 0xeeecea, border: 0xe3e1df, text: 0x1c1917, muted: 0x78716c, accent: 0x44403c, select: 0xfeedb0, found: 0xfacc15, code: [0x9333ea, 0x15803d, 0x8a817c, 0xb45309, 0x1d4ed8] },
    Colors { name: "Linen", dark: false, back: 0xfaf4e8, side: 0xf3ebdb, panel: 0xf1e8d6, hover: 0xe9dec8, border: 0xddd0b8, text: 0x3b3024, muted: 0x74634e, accent: 0x9a4f1c, select: 0xf0d9a8, found: 0xe5b04a, code: [0x8a3a6e, 0x4f6d1f, 0x8d7c66, 0xa4501a, 0x2f5d86] },
    Colors { name: "Solarized Light", dark: false, back: 0xfdf6e3, side: 0xf5eedb, panel: 0xeee8d5, hover: 0xe6dfca, border: 0xdbd3bd, text: 0x3f545c, muted: 0x5a6a70, accent: 0x1f74b0, select: 0xe9dca9, found: 0xe0b93a, code: [0x6b7a00, 0x1f8078, 0x737f81, 0xc23a78, 0x1f74b0] },
    Colors { name: "Sage", dark: false, back: 0xf7faf5, side: 0xeef3ea, panel: 0xeaf0e5, hover: 0xdfe8d9, border: 0xd0dbc8, text: 0x22301f, muted: 0x63735c, accent: 0x3b6f3a, select: 0xd3e6b8, found: 0xe2c14a, code: [0x7a3f8f, 0x3b6f3a, 0x788672, 0xa3541d, 0x24658a] },
    Colors { name: "Rose", dark: false, back: 0xfdf6f5, side: 0xf7ecea, panel: 0xf5e9e7, hover: 0xeeddda, border: 0xe4cfcb, text: 0x3a2627, muted: 0x7a5f60, accent: 0xa63d57, select: 0xf6d0d3, found: 0xf0b75c, code: [0x8c3d8f, 0x4d7034, 0x937b7b, 0xb04f22, 0x3a5f98] },

    Colors { name: "Charcoal", dark: true, back: 0x161413, side: 0x0e0c0b, panel: 0x24211f, hover: 0x2c2826, border: 0x3a3634, text: 0xfafaf9, muted: 0xa8a29e, accent: 0xe7e5e4, select: 0x583610, found: 0xca8a04, code: [0xc792ea, 0xa5d6a7, 0x8a817c, 0xf6b26b, 0x82aaff] },
    Colors { name: "Black", dark: true, back: 0x000000, side: 0x000000, panel: 0x141414, hover: 0x222222, border: 0x2c2c2c, text: 0xededed, muted: 0x9a9a9a, accent: 0xffffff, select: 0x3d3d3d, found: 0xb98900, code: [0xc792ea, 0xa5d6a7, 0x7f7f7f, 0xf6b26b, 0x82aaff] },
    Colors { name: "Graphite", dark: true, back: 0x26272a, side: 0x1e1f21, panel: 0x313236, hover: 0x3a3b40, border: 0x46474d, text: 0xe6e6e8, muted: 0xa5a6ac, accent: 0xf0a35e, select: 0x5a4632, found: 0xc48a1a, code: [0xd19adf, 0xa8cf8e, 0x8f9097, 0xf0a35e, 0x8db8ea] },
    Colors { name: "Ember", dark: true, back: 0x1d1512, side: 0x15100d, panel: 0x2b201b, hover: 0x372923, border: 0x473630, text: 0xf4e6dc, muted: 0xb49a8b, accent: 0xff8a5b, select: 0x5e2f1f, found: 0xc27b12, code: [0xff9e7a, 0xc9cf7e, 0x94796b, 0xf4bf5f, 0xe7a6c4] },
    Colors { name: "Forest", dark: true, back: 0x1b211c, side: 0x141915, panel: 0x263029, hover: 0x303c33, border: 0x3d4b40, text: 0xe2e8dc, muted: 0x9dab9c, accent: 0xa7c080, select: 0x3d5236, found: 0xa98a1f, code: [0xe69875, 0xa7c080, 0x7f8f80, 0xdbbc7f, 0x83c092] },
    Colors { name: "Gruvbox", dark: true, back: 0x282828, side: 0x1d2021, panel: 0x32302f, hover: 0x3c3836, border: 0x504945, text: 0xebdbb2, muted: 0xa89984, accent: 0xfabd2f, select: 0x5b4a1e, found: 0xb57614, code: [0xfb6a55, 0xb8bb26, 0x928374, 0xd3869b, 0x8ec07c] },
    Colors { name: "Dracula", dark: true, back: 0x282a36, side: 0x21222c, panel: 0x343746, hover: 0x3d4052, border: 0x4a4e64, text: 0xf8f8f2, muted: 0xa9aec8, accent: 0xbd93f9, select: 0x4f4a78, found: 0xb0862a, code: [0xff79c6, 0xf1fa8c, 0x7f8cb8, 0xbd93f9, 0x50fa7b] },
    Colors { name: "Nord", dark: true, back: 0x2e3440, side: 0x272c36, panel: 0x3b4252, hover: 0x434c5e, border: 0x505a6e, text: 0xeceff4, muted: 0xadb7c9, accent: 0x88c0d0, select: 0x4a617d, found: 0xa8873c, code: [0x9fbbdb, 0xa3be8c, 0x8d99b0, 0xcfa3c7, 0x88c0d0] },
    Colors { name: "Solarized Dark", dark: true, back: 0x002b36, side: 0x00232c, panel: 0x073642, hover: 0x0e4552, border: 0x1b5260, text: 0xcfd8d6, muted: 0x8fa3a6, accent: 0x47a6e6, select: 0x1d5a5c, found: 0x9a7800, code: [0xa3b51a, 0x3dbdb2, 0x728b91, 0xe8679f, 0x47a6e6] },
    Colors { name: "Tokyo Night", dark: true, back: 0x1a1b26, side: 0x15161f, panel: 0x24283b, hover: 0x2e3349, border: 0x3b4060, text: 0xd5dbf5, muted: 0x949dc4, accent: 0x7aa2f7, select: 0x33467c, found: 0xa77b22, code: [0xbb9af7, 0x9ece6a, 0x6f7aa8, 0xff9e64, 0x7aa2f7] },
    Colors { name: "Catppuccin", dark: true, back: 0x1e1e2e, side: 0x181825, panel: 0x2a2b3c, hover: 0x363749, border: 0x45475a, text: 0xcdd6f4, muted: 0xa6adc8, accent: 0xcba6f7, select: 0x4a4468, found: 0xa98430, code: [0xcba6f7, 0xa6e3a1, 0x7f849c, 0xfab387, 0x89b4fa] },
];

/// The theme with this name, or the usual one if there is none.
pub fn find(name: &str, dark: bool) -> &'static Colors {
    let mut fit = THEMES.iter().filter(|t| t.dark == dark);
    fit.clone().find(|t| t.name == name).or_else(|| fit.next()).expect("a light and a dark theme")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: u32, b: u32) -> f32 {
        let light = |c: u32| {
            let part = |shift: u32| {
                let v = (c >> shift & 0xff) as f32 / 255.;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn all_themes_are_easy_to_read() {
        let mut bad = vec![];
        for t in THEMES {
            let mut need = |what: &str, a: u32, b: u32, least: f32| {
                if contrast(a, b) < least {
                    bad.push(format!("{} {what}: {:.1}, needs {least}", t.name, contrast(a, b)));
                }
            };
            need("text", t.text, t.back, 7.);
            need("text in the list", t.text, t.hover, 5.);
            need("selected text", t.text, t.select, 4.5);
            need("quiet text", t.muted, t.back, 4.5);
            need("quiet text in the list", t.muted, t.side, 4.5);
            need("accent", t.accent, t.back, 4.5);
            for c in t.code {
                need("code", c, t.panel, 3.);
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn unknown_names_give_the_usual_colours() {
        assert_eq!((find("Nord", true).name, find("Nord", false).name, find("", true).name), ("Nord", "Paper", "Charcoal"));
    }
}
