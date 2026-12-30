//! Find bar, command palette and the small dialogs.
use crate::{
    app::{self, App},
    settings_page::FONTS,
};
use gpui_kit_assets::IconName;
use gpui::{prelude::*, *};
use gpui_component::{
    button::{Button, ButtonVariants},
    dialog::{DialogAction, DialogClose, DialogFooter},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex, ActiveTheme, Sizable, WindowExt,
};
use std::cell::Cell;

pub struct Find {
    pub query: Entity<InputState>,
    pub with: Entity<InputState>,
    pub replace: bool,
    _subs: Vec<Subscription>,
}

pub struct Palette {
    query: Entity<InputState>,
    at: usize,
    scroll: ScrollHandle,
    /// Set when the list shows something else than notes and commands.
    choices: Option<Vec<Choice>>,
    /// Set for a list of models: whose. Then a typed name is a choice too.
    models: Option<String>,
    _sub: Subscription,
}

/// Name, a word at the right side, and what it does.
type Choice = (SharedString, SharedString, Pick);

/// A question that needs a dialog.
pub enum Ask {
    NewFolder(String),
    RenameFolder(String),
    DeleteNote(String),
    DeleteFolder(String),
    Ai,
}

#[derive(Clone)]
pub enum Pick {
    Note(String),
    Do(Box<dyn FnCommand>),
    Theme(&'static str),
    Model { id: String, name: String },
    Font { code: bool, name: String },
}

/// An action that can be copied.
pub trait FnCommand {
    fn action(&self) -> Box<dyn Action>;
    fn copy(&self) -> Box<dyn FnCommand>;
}

impl<A: Action + Clone> FnCommand for A {
    fn action(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }
    fn copy(&self) -> Box<dyn FnCommand> {
        Box::new(self.clone())
    }
}

impl Clone for Box<dyn FnCommand> {
    fn clone(&self) -> Self {
        (**self).copy()
    }
}

fn commands() -> Vec<(&'static str, &'static str, Box<dyn FnCommand>)> {
    vec![
        ("New note", "Ctrl+N", Box::new(app::NewNote)),
        ("New folder", "Ctrl+Shift+N", Box::new(app::NewFolder)),
        ("Search notes", "Ctrl+Shift+F", Box::new(app::SearchNotes)),
        ("Find in note", "Ctrl+F", Box::new(app::FindInNote)),
        ("Replace in note", "Ctrl+H", Box::new(app::ReplaceInNote)),
        ("Copy note without symbols", "", Box::new(app::CopyNotePlain)),
        ("Copy note with formatting", "", Box::new(app::CopyNoteFormatted)),
        ("Copy note as Markdown", "", Box::new(app::CopyNoteMarkdown)),
        ("Switch copying without Markdown symbols on or off", "", Box::new(app::TogglePlainCopy)),
        ("Pin or unpin note", "", Box::new(app::PinNote)),
        ("Duplicate note", "", Box::new(app::DuplicateNote)),
        ("Delete note", "", Box::new(app::DeleteNote)),
        ("Edit note with AI", "Ctrl+J", Box::new(app::AskAi)),
        ("Show Markdown source", "Ctrl+Shift+M", Box::new(app::ToggleSource)),
        ("Focus mode", "Ctrl+Shift+Enter", Box::new(app::FocusMode)),
        ("Show or hide notes list", "Ctrl+\\", Box::new(app::ToggleSidebar)),
        ("Open file", "Ctrl+O", Box::new(app::OpenFile)),
        ("Change notes folder", "", Box::new(app::OpenFolder)),
        ("Print or save as PDF", "", Box::new(app::Print)),
        ("Export web page", "", Box::new(app::ExportHtml)),
        ("Export Markdown", "", Box::new(app::ExportMarkdown)),
        ("Commit notes to git", "", Box::new(app::GitCommit)),
        ("Sync notes with git", "", Box::new(app::GitSync)),
        ("Settings", "Ctrl+,", Box::new(app::ShowSettings)),
        ("Keyboard shortcuts", "Ctrl+/", Box::new(app::ShowShortcuts)),
    ]
}

impl App {
    // ---- find in note

    pub fn show_find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.is_none() || self.page.is_some() {
            return;
        }
        let chosen = {
            let b = &self.editor.read(cx).buffer;
            Some(b.text()[b.selection()].to_string()).filter(|t| !t.is_empty() && !t.contains('\n'))
        };
        if self.find.is_none() {
            let query = cx.new(|cx| InputState::new(window, cx).placeholder("Find"));
            let with = cx.new(|cx| InputState::new(window, cx).placeholder("Replace with"));
            let subs = vec![
                cx.subscribe_in(&query, window, |t, _, e: &InputEvent, w, cx| match e {
                    InputEvent::Change => {
                        t.refind(cx);
                        t.find_step(None, w, cx);
                    }
                    InputEvent::PressEnter { shift, .. } => t.find_step(Some(!shift), w, cx),
                    _ => {}
                }),
                cx.subscribe_in(&with, window, |t, _, e: &InputEvent, w, cx| {
                    if let InputEvent::PressEnter { .. } = e {
                        t.replace(false, w, cx);
                    }
                }),
            ];
            self.find = Some(Find { query, with, replace, _subs: subs });
        }
        let find = self.find.as_mut().unwrap();
        find.replace = replace;
        let query = find.query.clone();
        query.update(cx, |q, cx| {
            if let Some(text) = chosen {
                q.set_value(text, window, cx);
            }
            q.focus(window, cx);
        });
        self.refind(cx);
        cx.notify();
    }

    /// Goes to the next or previous hit, or shows the current one.
    fn find_step(&mut self, forward: Option<bool>, _: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |e, cx| {
            let n = e.matches.len();
            if n == 0 {
                return;
            }
            e.current_match = match forward {
                Some(true) => (e.current_match + 1) % n,
                Some(false) => (e.current_match + n - 1) % n,
                None => e.current_match.min(n - 1),
            };
            let hit = e.matches[e.current_match].clone();
            e.show(hit, cx);
        });
        cx.notify();
    }

    fn replace(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = &self.find else { return };
        let new = find.with.read(cx).value().to_string();
        self.editor.update(cx, |e, cx| {
            let hits = if all { e.matches.clone() } else { e.matches.get(e.current_match).cloned().into_iter().collect() };
            if !hits.is_empty() {
                e.act(cx, |b| b.splice_all(&hits, &new));
            }
        });
        self.refind(cx);
        self.find_step(None, window, cx);
    }

    pub fn find_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let find = self.find.as_ref()?;
        let e = self.editor.read(cx);
        let count = match e.matches.len() {
            0 => "0 of 0".to_string(),
            n => format!("{} of {n}", e.current_match + 1),
        };
        let theme = cx.theme();
        let button = |id: &'static str, icon: IconName, tip: &'static str| Button::new(id).ghost().xsmall().icon(icon).tooltip(tip);
        Some(
            v_flex()
                .occlude()
                .absolute()
                .top(rems(2.9))
                .right_4()
                .w(rems(23.))
                .p_2()
                .gap_1p5()
                .bg(theme.popover)
                .border_1()
                .border_color(theme.border)
                .rounded(theme.radius)
                .shadow_md()
                .capture_key_down(cx.listener(|t, e: &KeyDownEvent, w, cx| {
                    if e.keystroke.key == "escape" {
                        cx.stop_propagation();
                        t.close_find(w, cx);
                    }
                }))
                .child(
                    h_flex()
                        .gap_1()
                        .child(Input::new(&find.query).small())
                        .child(div().flex_none().w(rems(4.)).text_xs().text_color(theme.muted_foreground).child(count))
                        .child(button("prev", IconName::ChevronUp, "Previous (Shift+Enter)").on_click(cx.listener(|t, _, w, cx| t.find_step(Some(false), w, cx))))
                        .child(button("next", IconName::ChevronDown, "Next (Enter)").on_click(cx.listener(|t, _, w, cx| t.find_step(Some(true), w, cx))))
                        .child(button("shut", IconName::X, "Close (Esc)").on_click(cx.listener(|t, _, w, cx| t.close_find(w, cx)))),
                )
                .when(find.replace, |d| {
                    d.child(
                        h_flex()
                            .gap_1()
                            .child(Input::new(&find.with).small())
                            .child(Button::new("one").small().label("Replace").on_click(cx.listener(|t, _, w, cx| t.replace(false, w, cx))))
                            .child(Button::new("all").small().label("All").on_click(cx.listener(|t, _, w, cx| t.replace(true, w, cx)))),
                    )
                }),
        )
    }

    // ---- command palette

    pub fn show_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            return self.close_palette(window, cx);
        }
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Open a note or run a command"));
        let sub = cx.subscribe(&query, |t, _, e: &InputEvent, cx| {
            if let (InputEvent::Change, Some(p)) = (e, &mut t.palette) {
                p.at = 0;
                p.scroll.set_offset(Point::default());
                cx.notify();
            }
        });
        query.update(cx, |q, cx| q.focus(window, cx));
        self.palette = Some(Palette { query, at: 0, scroll: ScrollHandle::new(), choices: None, models: None, _sub: sub });
        cx.notify();
    }

    pub fn open_fonts(&mut self, code: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut names = cx.text_system().all_font_names();
        // Names with a dot or an @ are not meant to be picked.
        names.retain(|n| !n.starts_with(['.', '@']));
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup();
        let usual = FONTS.iter().filter(|f| f.2 == code).map(|f| (f.1.into(), "Usual".into(), Pick::Font { code, name: f.0.into() }));
        let rest = names.into_iter().map(|name| (name.clone().into(), "".into(), Pick::Font { code, name }));
        self.open_choices("Find a font", usual.chain(rest).collect(), None, window, cx);
    }

    pub fn open_choices(&mut self, hint: &'static str, choices: Vec<Choice>, models: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        self.show_palette(window, cx);
        if let Some(p) = &mut self.palette {
            p.query.update(cx, |q, cx| q.set_placeholder(hint, window, cx));
            (p.choices, p.models) = (Some(choices), models);
        }
    }

    /// The models of a service came in. Its list may be closed by now.
    pub fn fill_models(&mut self, id: &str, choices: Vec<Choice>, cx: &mut Context<Self>) {
        if let Some(p) = self.palette.as_mut().filter(|p| p.models.as_deref() == Some(id)) {
            p.choices = Some(choices);
            cx.notify();
        }
    }

    fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        self.focus_editor(window, cx);
        cx.notify();
    }

    fn picks(&self, cx: &gpui::App) -> Vec<Choice> {
        let Some(p) = &self.palette else { return vec![] };
        let query = p.query.read(cx).value().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let fits = |s: &str| {
            let s = s.to_lowercase();
            words.iter().all(|w| s.contains(w))
        };
        if let Some(choices) = &p.choices {
            let mut found: Vec<Choice> = choices.iter().filter(|c| fits(&c.0)).cloned().collect();
            let typed = p.query.read(cx).value().trim().to_string();
            if let Some(id) = p.models.clone().filter(|_| !typed.is_empty() && !choices.iter().any(|c| c.0 == typed)) {
                found.push((format!("Use “{typed}”").into(), "As typed".into(), Pick::Model { id, name: typed }));
            }
            return found;
        }
        let notes = self.notes.iter().filter(|n| fits(&n.title) || !words.is_empty() && fits(&n.id));
        let notes = notes.take(if words.is_empty() { 5 } else { 30 }).map(|n| (n.title.clone().into(), n.folder().to_string().into(), Pick::Note(n.id.clone())));
        let commands = commands().into_iter().filter(|c| fits(c.0)).map(|(name, keys, a)| (name.into(), keys.into(), Pick::Do(a)));
        let themes = crate::themes::THEMES.iter().filter(|_| !words.is_empty());
        let themes = themes.map(|t| (format!("Theme: {}", t.name), t)).filter(|(name, _)| fits(name));
        let themes = themes.map(|(name, t)| (name.into(), if t.dark { "Dark" } else { "Light" }.into(), Pick::Theme(t.name)));
        notes.chain(commands).chain(themes).collect()
    }

    fn pick_at(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, _, pick)) = self.picks(cx).into_iter().nth(n) else { return };
        self.close_palette(window, cx);
        match pick {
            Pick::Note(id) => self.open_note(&id, window, cx),
            Pick::Font { code, name } => self.change(window, cx, |s| {
                *(if code { &mut s.editor_font.code_font_family } else { &mut s.editor_font.base_font_family }) = name;
            }),
            Pick::Model { id, name } => self.set_model(id, name, window, cx),
            Pick::Theme(name) => self.pick_theme(name, window, cx),
            Pick::Do(command) => {
                let action = command.action();
                window.defer(cx, move |window, cx| window.dispatch_action(action, cx));
            }
        }
    }

    fn palette_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.picks(cx).len().max(1);
        let Some(p) = &mut self.palette else { return };
        match e.keystroke.key.as_str() {
            "down" => p.at = (p.at + 1) % n,
            "up" => p.at = (p.at + n - 1) % n,
            "enter" => {
                let at = p.at;
                self.pick_at(at, window, cx)
            }
            "escape" => self.close_palette(window, cx),
            _ => return,
        }
        if let Some(p) = &self.palette {
            p.scroll.scroll_to_item(p.at);
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub fn palette_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let p = self.palette.as_ref()?;
        let picks = self.picks(cx);
        let theme = cx.theme();
        let list = v_flex().id("picks").max_h(rems(22.)).overflow_y_scroll().track_scroll(&p.scroll).p_1().children(
            picks.into_iter().enumerate().map(|(n, (name, side, pick))| {
                let icon = if matches!(pick, Pick::Note(_)) { IconName::FileText } else { IconName::ChevronRight };
                h_flex()
                    .id(n)
                    .flex_none()
                    .px_2()
                    .py_1p5()
                    .gap_2()
                    .rounded(theme.radius)
                    .text_sm()
                    .when(n == p.at, |d| d.bg(theme.accent))
                    .hover(|d| d.bg(theme.accent))
                    .child(gpui_component::Icon::new(icon).small().text_color(theme.muted_foreground))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(div().flex_none().text_xs().text_color(theme.muted_foreground).child(side))
                    .on_click(cx.listener(move |t, _, w, cx| t.pick_at(n, w, cx)))
            }),
        );
        let waiting = p.models.is_some() && p.choices.as_ref().is_some_and(Vec::is_empty) && self.busy.is_some();
        let wait = div().px_4().pb_3().text_sm().text_color(theme.muted_foreground).child("Asking the server for its models…");
        let shade = theme.overlay;
        Some(
            div()
                .id("shade")
                .occlude()
                .absolute()
                .inset_0()
                .bg(shade)
                .flex()
                .justify_center()
                .on_mouse_down(MouseButton::Left, cx.listener(|t, _, w, cx| t.close_palette(w, cx)))
                .child(
                    v_flex()
                        .occlude()
                        .mt(rems(6.))
                        .w(rems(34.))
                        .h_auto()
                        .self_start()
                        .bg(theme.popover)
                        .border_1()
                        .border_color(theme.border)
                        .rounded(theme.radius)
                        .shadow_lg()
                        .capture_key_down(cx.listener(Self::palette_key))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(div().p_2().border_b_1().border_color(theme.border).child(Input::new(&p.query).appearance(false)))
                        .child(list)
                        .when(waiting, |d| d.child(wait)),
                ),
        )
    }

    // ---- dialogs

    /// Asks for a key, which stays hidden while it is typed.
    pub fn ask_secret(
        &mut self,
        title: &str,
        hint: &str,
        ok: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl Fn(&mut Self, String, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let hint = hint.to_string();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint).masked(true));
        self.ask_input(title, input, ok, window, cx, then);
    }

    /// Asks for one line of text.
    pub fn ask_text(
        &mut self,
        title: &str,
        start: &str,
        hint: &str,
        ok: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl Fn(&mut Self, String, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let (hint, start) = (hint.to_string(), start.to_string());
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(start));
        self.ask_input(title, input, ok, window, cx, then);
    }

    fn ask_input(
        &mut self,
        title: &str,
        input: Entity<InputState>,
        ok: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl Fn(&mut Self, String, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let (title, app) = (SharedString::from(title.to_string()), cx.entity());
        let then = std::rc::Rc::new(then);
        let first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                input.focus_handle(cx).focus(window, cx);
            }
            let (app, input, then) = (app.clone(), input.clone(), then.clone());
            dialog.w(px(440.)).title(title.clone()).child(Input::new(&input)).footer(buttons(ok, false)).on_ok(move |_, window, cx| {
                let text = input.read(cx).value().trim().to_string();
                if text.is_empty() {
                    return false;
                }
                app.update(cx, |t, cx| then(t, text, window, cx));
                true
            })
        });
    }

    fn confirm(&mut self, title: String, about: &'static str, window: &mut Window, cx: &mut Context<Self>, then: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) {
        let app = cx.entity();
        let then = std::rc::Rc::new(then);
        window.open_dialog(cx, move |dialog, _, _| {
            let (app, then) = (app.clone(), then.clone());
            dialog.w(px(420.)).title(title.clone()).child(about).footer(buttons("Delete", true)).on_ok(move |_, window, cx| {
                app.update(cx, |t, cx| then(t, window, cx));
                true
            })
        });
    }

    pub fn ask(&mut self, what: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.store.as_ref().map(|s| s.root.clone()) else { return };
        match what {
            Ask::NewFolder(parent) => self.ask_text("New folder", "", "Name", "Create", window, cx, move |t, name, w, cx| {
                let Some(store) = &t.store else { return };
                match store.create_folder(&parent, &name) {
                    Ok(path) => {
                        t.open_folders.insert(parent.clone());
                        t.selected_folder = path;
                        t.refresh(w, cx);
                    }
                    Err(e) => t.complain("Could not make the folder", e, w, cx),
                }
            }),
            Ask::RenameFolder(path) => {
                let (parent, name) = path.rsplit_once('/').map_or((String::new(), path.clone()), |(p, n)| (format!("{p}/"), n.to_string()));
                self.ask_text("Rename folder", &name, "Name", "Rename", window, cx, move |t, name, w, cx| {
                    let to = format!("{parent}{}", mrkdwn_core::store::clean_name(&name));
                    if to != path {
                        t.move_folder(&path, &to, w, cx);
                    }
                });
            }
            Ask::DeleteNote(id) => {
                let name = self.notes.iter().find(|n| n.id == id).map_or(id.clone(), |n| n.title.clone());
                self.confirm(format!("Delete “{name}”?"), "The note goes to the recycle bin.", window, cx, move |t, w, cx| {
                    // The file may have a new name by now.
                    let id = t.save_now(cx).filter(|(old, _)| *old == id).map_or(id.clone(), |(_, new)| new);
                    t.delete(root.join(format!("{id}.md")), w, cx)
                });
            }
            Ask::DeleteFolder(path) => {
                let title = format!("Delete the folder “{path}”?");
                self.confirm(title, "The folder and all notes in it go to the recycle bin.", window, cx, move |t, w, cx| t.delete(root.join(&path), w, cx));
            }
            Ask::Ai => self.ask_ai_dialog(window, cx),
        }
    }

    pub fn ask_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (range, text, url) = {
            let b = &self.editor.read(cx).buffer;
            b.link().unwrap_or_else(|| {
                let r = b.selection();
                (r.clone(), b.text()[r].to_string(), String::new())
            })
        };
        if text.contains('\n') {
            return self.say("Select text within one line to link it.", window, cx);
        }
        let had = !url.is_empty();
        let label = cx.new(|cx| InputState::new(window, cx).placeholder("Text").default_value(text.clone()));
        let address = cx.new(|cx| InputState::new(window, cx).placeholder("https://").default_value(url));
        let editor = self.editor.clone();
        let first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                let start = if text.is_empty() { &label } else { &address };
                start.focus_handle(cx).focus(window, cx);
            }
            let (editor, label, address, range) = (editor.clone(), label.clone(), address.clone(), range.clone());
            let fields = v_flex().gap_2().child(Input::new(&label)).child(Input::new(&address));
            let hint = div().text_xs().text_color(cx.theme().muted_foreground).child("Clear the address to remove the link.");
            dialog.w(px(460.)).title("Link").child(fields.when(had, |d| d.child(hint))).footer(buttons("Save", false)).on_ok(move |_, window, cx| {
                let (mut text, url) = (label.read(cx).value().trim().to_string(), address.read(cx).value().trim().to_string());
                if text.is_empty() {
                    text = url.clone();
                }
                if text.is_empty() {
                    return false;
                }
                editor.update(cx, |e, cx| {
                    let range = range.clone();
                    e.act(cx, |b| if url.is_empty() { b.splice(range, &text) } else { b.set_link(range, &text, &url) });
                    window.focus(&e.focus.clone(), cx);
                });
                true
            })
        });
    }
}

pub fn buttons(ok: &'static str, danger: bool) -> DialogFooter {
    let button = Button::new("ok").label(ok);
    DialogFooter::new()
        .child(div().child(DialogClose::new().trigger(|b| b.label("Cancel"))))
        .child(div().child(DialogAction::new().child(if danger { button.danger() } else { button.primary() })))
}
