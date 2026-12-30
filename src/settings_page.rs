//! The settings page.
use crate::{app::App, run};
use gpui_kit_assets::IconName;
use gpui::{prelude::*, *};
use gpui_component::{
    button::{Button, ButtonVariants},
    h_flex,
    switch::Switch,
    v_flex, ActiveTheme, Selectable, Sizable,
};
use crate::{app, look::color, themes};
use mrkdwn_core::store::Settings;

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    General,
    Editor,
    Git,
    Ai,
    Shortcuts,
    About,
}

const PAGES: [(Page, &str); 6] =
    [(Page::General, "General"), (Page::Editor, "Editor"), (Page::Git, "Git"), (Page::Ai, "AI"), (Page::Shortcuts, "Shortcuts"), (Page::About, "About")];

/// The fonts that are always there: value, name, and whether it is for code.
pub const FONTS: &[(&str, &str, bool)] =
    &[("system-sans", "Sans", false), ("serif", "Serif", false), ("monospace", "Mono", false), ("", "Mono", true)];

const KEYS: &[(&str, &str)] = &[
    ("Ctrl+N", "New note"),
    ("Ctrl+P", "Commands and notes"),
    ("Ctrl+Shift+F", "Search all notes"),
    ("Ctrl+F / Ctrl+H", "Find / replace in note"),
    ("Alt+Up / Alt+Down", "Previous / next note"),
    ("Ctrl+\\", "Show or hide the notes list"),
    ("Ctrl+Shift+Enter", "Focus mode"),
    ("Ctrl+Shift+M", "Markdown source"),
    ("Ctrl+B / I / E", "Bold / italic / code"),
    ("Ctrl+Shift+X", "Strikethrough"),
    ("Ctrl+K", "Link"),
    ("Ctrl+Alt+1 to 4, 0", "Headings, plain text"),
    ("Ctrl+Shift+7 / 8 / 9", "Numbered / bulleted / task list"),
    ("Ctrl+Shift+B", "Quote"),
    ("Ctrl+Alt+C", "Code block"),
    ("/", "Add a block, at the start of a line"),
    ("[[", "Link to another note"),
    ("Shift+Enter", "New line in the same paragraph"),
    ("Ctrl+Enter", "Leave a code block, quote or table"),
    ("Tab / Shift+Tab", "Indent, or move between table cells"),
    ("Ctrl+click", "Open a link"),
    ("Ctrl+Shift+V", "Paste as plain text"),
    ("Ctrl+J", "Edit the note with AI"),
    ("Ctrl+plus / minus / 0", "Zoom"),
    ("Ctrl+,", "Settings"),
];

impl App {
    /// One setting: name, short explanation, control.
    pub fn line(&self, name: &str, about: &str, control: impl IntoElement, cx: &Context<Self>) -> Div {
        h_flex()
            .py_3()
            .gap_4()
            .justify_between()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(name.to_string()))
                    .when(!about.is_empty(), |d| d.child(div().text_xs().text_color(cx.theme().muted_foreground).child(about.to_string()))),
            )
            .child(div().flex_none().child(control))
    }

    /// A row of buttons of which one is on.
    fn choice(
        &self,
        id: &'static str,
        options: &[(&'static str, &'static str)],
        now: &str,
        cx: &mut Context<Self>,
        set: fn(&mut Settings, &'static str),
    ) -> impl IntoElement + use<> {
        h_flex().gap_1().children(options.iter().enumerate().map(|(n, (value, label))| {
            let value = *value;
            Button::new((id, n)).small().outline().label(*label).selected(value == now).on_click(cx.listener(move |t, _, w, cx| t.change(w, cx, |s| set(s, value))))
        }))
    }

    /// Small pictures of the light or the dark themes. A click picks one and shows it.
    fn themes(&self, title: &'static str, dark: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chosen = &self.settings.theme;
        let now = themes::find(if dark { &chosen.dark } else { &chosen.light }, dark).name;
        let ring = cx.theme().foreground;
        let cards = themes::THEMES.iter().filter(|t| t.dark == dark).map(|t| {
            let on = t.name == now;
            let dots = t.code.iter().take(4).map(|c| div().size(px(8.)).rounded_full().bg(color(*c)));
            let picture = h_flex()
                .h(px(52.))
                .rounded(px(6.))
                .overflow_hidden()
                .border_2()
                .border_color(if on { ring } else { color(t.border) })
                .bg(color(t.back))
                .child(div().w(px(22.)).h_full().bg(color(t.side)).border_r_1().border_color(color(t.border)))
                .child(v_flex().flex_1().px_2().gap_1().child(div().text_sm().font_weight(FontWeight::BOLD).text_color(color(t.text)).child("Aa")).child(h_flex().gap_1().children(dots)));
            v_flex()
                .id(t.name)
                .w(px(116.))
                .gap_1()
                .cursor_pointer()
                .child(picture)
                .child(div().text_xs().text_center().when(on, |d| d.font_weight(FontWeight::BOLD)).child(t.name))
                .on_click(cx.listener(move |app, _, w, cx| app.pick_theme(t.name, w, cx)))
        });
        v_flex()
            .py_3()
            .gap_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(div().text_sm().child(title))
            .child(h_flex().flex_wrap().gap_3().children(cards))
    }

    pub fn pick_theme(&mut self, name: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let dark = themes::THEMES.iter().any(|t| t.name == name && t.dark);
        let shown = app::dark(&self.settings, window) == dark;
        self.change(window, cx, |s| {
            *(if dark { &mut s.theme.dark } else { &mut s.theme.light }) = name.into();
            if !shown {
                s.theme.mode = if dark { "dark" } else { "light" }.into();
            }
        });
    }

    /// The name of a font, which opens the list of fonts, and its weight.
    fn font(&self, code: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let f = &self.settings.editor_font;
        let id = if code { "code font" } else { "text font" };
        let (family, weight) = if code { (&f.code_font_family, f.code_font_weight) } else { (&f.base_font_family, f.base_font_weight) };
        let name = FONTS.iter().find(|(value, _, for_code)| value == family && *for_code == code).map_or(family.clone(), |f| f.1.into());
        let weights = [(400., "Regular"), (500., "Medium"), (600., "Semibold")];
        h_flex()
            .gap_1()
            .child(Button::new(id).small().outline().label(name).icon(IconName::ChevronsUpDown).on_click(cx.listener(move |t, _, w, cx| t.open_fonts(code, w, cx))))
            .child(div().w_2())
            .children(weights.into_iter().enumerate().map(|(n, (value, label))| {
                Button::new((id, n)).small().outline().label(label).selected(value == weight).on_click(cx.listener(move |t, _, w, cx| {
                    t.change(w, cx, |s| *(if code { &mut s.editor_font.code_font_weight } else { &mut s.editor_font.base_font_weight }) = value)
                }))
            }))
    }

    /// A number with smaller and bigger buttons.
    fn stepper(&self, id: &'static str, text: String, cx: &mut Context<Self>, step: fn(&mut Settings, f32)) -> impl IntoElement + use<> {
        h_flex()
            .gap_1()
            .child(Button::new((id, 0usize)).small().outline().icon(IconName::Minus).on_click(cx.listener(move |t, _, w, cx| t.change(w, cx, |s| step(s, -1.)))))
            .child(div().w_12().text_center().text_sm().child(text))
            .child(Button::new((id, 1usize)).small().outline().icon(IconName::Plus).on_click(cx.listener(move |t, _, w, cx| t.change(w, cx, |s| step(s, 1.)))))
    }

    pub fn settings_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = self.page.unwrap_or(Page::General);
        let s = &self.settings;
        let muted = cx.theme().muted_foreground;
        let tabs = h_flex().gap_1().pb_4().children(PAGES.map(|(p, name)| {
            Button::new(name).ghost().small().label(name).selected(p == page).on_click(cx.listener(move |t, _, _, cx| {
                t.page = Some(p);
                cx.notify();
            }))
        }));
        let body = v_flex();
        let body = match page {
            Page::General => {
                let folder = self.store.as_ref().map_or("None".into(), |s| s.root.to_string_lossy().into_owned());
                body.child(self.line("Notes folder", &folder, Button::new("folder").small().outline().label("Change…").on_click(cx.listener(|t, _, w, cx| t.choose_folder(w, cx))), cx))
                    .child(self.line(
                        "Name of new notes",
                        "Tags: {date} {time} {year} {month} {day} {monthName} {weekday} {dayOrdinal} {counter}",
                        Button::new("name").small().outline().label(s.default_note_name.clone()).on_click(cx.listener(|t, _, w, cx| {
                            let now = t.settings.default_note_name.clone();
                            t.ask_text("Name of new notes", &now, "Untitled", "Save", w, cx, |t, name, w, cx| t.change(w, cx, |s| s.default_note_name = name));
                        })),
                        cx,
                    ))
                    .child(self.line(
                        "Show folders",
                        "When off, all notes stand in one list, newest first.",
                        Switch::new("folders").checked(s.folders_enabled).on_change(cx.listener(|t, on: &bool, w, cx| t.change(w, cx, |s| s.folders_enabled = *on))),
                        cx,
                    ))
                    .child(self.line(
                        "Folders to leave out",
                        &s.ignored_patterns.join(", "),
                        Button::new("ignored").small().outline().label("Change…").on_click(cx.listener(|t, _, w, cx| {
                            let now = t.settings.ignored_patterns.join(", ");
                            t.ask_text("Folders to leave out", &now, "Names, with commas between", "Save", w, cx, |t, names, w, cx| {
                                t.change(w, cx, |s| s.ignored_patterns = names.split(',').map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect());
                                t.refresh(w, cx);
                            });
                        })),
                        cx,
                    ))
            }
            Page::Editor => body
                .child(self.line(
                    "Copy without Markdown symbols",
                    "Copied text leaves out #, ** and the like. Apps that take formatted text, such as Word or Gmail, still get the headings, bold and lists.",
                    Switch::new("plain").checked(s.copy_as_plain_text).on_change(cx.listener(|t, on: &bool, w, cx| t.change(w, cx, |s| s.copy_as_plain_text = *on))),
                    cx,
                ))
                .child(self.line("Mode", "", self.choice("theme", &[("system", "System"), ("light", "Light"), ("dark", "Dark")], &s.theme.mode, cx, |s, v| s.theme.mode = v.into()), cx))
                .child(self.themes("Light colors", false, cx))
                .child(self.themes("Dark colors", true, cx))
                .child(self.line("Text font", "", self.font(false, cx), cx))
                .child(self.line("Code font", "", self.font(true, cx), cx))
                .child(self.line("Text size", "", self.stepper("size", format!("{}", s.editor_font.base_font_size), cx, |s, d| {
                    s.editor_font.base_font_size = (s.editor_font.base_font_size + d).clamp(10., 32.)
                }), cx))
                .child(self.line("Line height", "", self.stepper("line", format!("{:.1}", s.editor_font.line_height), cx, |s, d| {
                    s.editor_font.line_height = ((s.editor_font.line_height * 10.).round() + d).clamp(10., 25.) / 10.
                }), cx))
                .child(self.line(
                    "Text width",
                    "",
                    self.choice("width", &[("narrow", "Narrow"), ("normal", "Normal"), ("wide", "Wide"), ("full", "Full")], &s.editor_width, cx, |s, v| s.editor_width = v.into()),
                    cx,
                ))
                .child(self.line("Zoom", "Ctrl+plus and Ctrl+minus do the same.", self.stepper("zoom", format!("{:.0}%", s.interface_zoom * 100.), cx, |s, d| {
                    s.interface_zoom = ((s.interface_zoom * 10.).round() + d).clamp(7., 20.) / 10.
                }), cx)),
            Page::Git => {
                let on = s.git_enabled != Some(false);
                let state = if !self.git.repository { "The notes folder is not a git repository." } else { "The notes folder is a git repository." };
                let body = body.child(self.line(
                    "Show git status",
                    "Changes, commit and sync stand under the notes list.",
                    Switch::new("git").checked(on).on_change(cx.listener(|t, on: &bool, w, cx| {
                        t.change(w, cx, |s| s.git_enabled = Some(*on));
                        t.refresh(w, cx);
                    })),
                    cx,
                ));
                if self.git.repository {
                    let remote = self.git.remote.clone().unwrap_or("None".into());
                    body.child(self.line("Remote", &remote, Button::new("remote").small().outline().label("Change…").on_click(cx.listener(|t, _, w, cx| {
                        let now = t.git.remote.clone().unwrap_or_default();
                        t.ask_text("Remote address", &now, "https://… or git@…", "Save", w, cx, move |t, url, w, cx| {
                            let Some(root) = t.store.as_ref().map(|s| s.root.clone()) else { return };
                            let had = t.git.remote.is_some();
                            t.work("Remote", w, cx, move || {
                                run::git(&root, &["remote", if had { "set-url" } else { "add" }, "--", "origin", &url]).map(|_| "Remote saved.".into())
                            }, |t, s, w, cx| t.say(s, w, cx));
                        });
                    })), cx))
                } else {
                    body.child(self.line("Keep a history", state, Button::new("init").small().outline().label("Start git here").on_click(cx.listener(|t, _, w, cx| {
                        let Some(root) = t.store.as_ref().map(|s| s.root.clone()) else { return };
                        t.work("Git", w, cx, move || run::git(&root, &["init"]).map(|_| "Git now tracks this folder.".into()), |t, s, w, cx| t.say(s, w, cx));
                    })), cx))
                }
            }
            Page::Ai => self.ai_page(body, cx),
            Page::Shortcuts => body.children(KEYS.iter().map(|(keys, what)| {
                h_flex()
                    .py_1p5()
                    .justify_between()
                    .text_sm()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(*what)
                    .child(div().text_color(muted).child(*keys))
            })),
            Page::About => body
                .gap_2()
                .text_sm()
                .child(img("icon.svg").size(px(72.)))
                .child(div().text_lg().font_weight(FontWeight::BOLD).child(concat!("Mrkdwn ", env!("CARGO_PKG_VERSION"))))
                .child("Markdown notes in plain files, in a window written in Rust.")
                .child(div().text_color(muted).child("Made after Scratch by Eric Li, which has the MIT license. Mrkdwn does not update itself."))
                .child(h_flex().gap_2().pt_2().child(Button::new("code").small().outline().label("Source code").on_click(|_, _, cx| cx.open_url("https://github.com/jamez243/mrkdwn"))).child(
                    Button::new("scratch").small().outline().label("Scratch").on_click(|_, _, cx| cx.open_url("https://github.com/erictli/scratch")),
                )),
        };
        div()
            .id("settings")
            .track_focus(&self.page_focus)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .max_w(rems(44.))
                    .mx_auto()
                    .p_6()
                    .child(
                        h_flex()
                            .justify_between()
                            .pb_3()
                            .child(div().text_xl().font_weight(FontWeight::BOLD).child("Settings"))
                            .child(Button::new("done").ghost().small().icon(IconName::X).tooltip("Close").on_click(cx.listener(|t, _, w, cx| t.toggle_settings(w, cx)))),
                    )
                    .child(tabs)
                    .child(body),
            )
            .into_any_element()
    }
}
