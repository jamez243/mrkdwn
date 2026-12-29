//! The list of notes and folders.
use crate::{app::App, panels::Ask, run::Git};
use chrono::{DateTime, Local};
use gpui_kit_assets::IconName;
use gpui::{prelude::*, *};
use gpui_component::{
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    menu::{ContextMenuExt, PopupMenuItem},
    scroll::Scrollbar,
    v_flex, v_virtual_list, ActiveTheme, Icon, Sizable,
};
use mrkdwn_core::store::Note;
use std::rc::Rc;

pub enum Row {
    Label(&'static str),
    Folder { path: String, depth: usize, open: bool, count: usize },
    Note { note: Note, depth: usize, pinned: bool },
}

impl Row {
    pub fn note_id(&self) -> Option<String> {
        match self {
            Row::Note { note, .. } => Some(note.id.clone()),
            _ => None,
        }
    }

    fn height(&self) -> f32 {
        match self {
            Row::Label(_) => 26.,
            Row::Folder { .. } => 30.,
            Row::Note { .. } => 54.,
        }
    }
}

pub fn rows(app: &App) -> Vec<Row> {
    let mut rows = vec![];
    if let Some(found) = &app.found {
        if found.is_empty() {
            rows.push(Row::Label("Nothing found"));
        }
        rows.extend(found.iter().map(|n| Row::Note { note: n.clone(), depth: 0, pinned: app.is_pinned(&n.id) }));
        return rows;
    }
    let pinned: Vec<_> = app.settings.pinned_note_ids.iter().filter_map(|p| app.notes.iter().find(|n| n.id == *p)).collect();
    if !pinned.is_empty() {
        rows.push(Row::Label("Pinned"));
        rows.extend(pinned.iter().map(|n| Row::Note { note: (*n).clone(), depth: 0, pinned: true }));
        rows.push(Row::Label("Notes"));
    }
    if app.settings.folders_enabled {
        branch(app, "", 0, &mut rows);
    } else {
        rows.extend(app.notes.iter().filter(|n| !app.is_pinned(&n.id)).map(|n| Row::Note { note: n.clone(), depth: 0, pinned: false }));
    }
    rows
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(p, _)| p)
}

fn branch(app: &App, folder: &str, depth: usize, rows: &mut Vec<Row>) {
    for path in app.folders.iter().filter(|f| parent(f) == folder) {
        let inside = format!("{path}/");
        let open = app.open_folders.contains(path);
        let count = app.notes.iter().filter(|n| n.id.starts_with(&inside)).count();
        rows.push(Row::Folder { path: path.clone(), depth, open, count });
        if open {
            branch(app, path, depth + 1, rows);
        }
    }
    let notes = app.notes.iter().filter(|n| n.folder() == folder && !app.is_pinned(&n.id));
    rows.extend(notes.map(|n| Row::Note { note: n.clone(), depth, pinned: false }));
}

fn when(seconds: i64) -> String {
    let Some(t) = DateTime::from_timestamp(seconds, 0) else { return "now".into() };
    let (t, now) = (t.with_timezone(&Local), Local::now());
    let days = (now.date_naive() - t.date_naive()).num_days();
    match days {
        i64::MIN..=0 => t.format("%-I:%M %p").to_string(),
        1 => "Yesterday".into(),
        2..=6 => t.format("%A").to_string(),
        _ if t.format("%Y").to_string() == now.format("%Y").to_string() => t.format("%b %-d").to_string(),
        _ => t.format("%b %-d, %Y").to_string(),
    }
}

/// What moves while a note or folder is dragged.
#[derive(Clone)]
struct Dragged {
    path: String,
    folder: bool,
    name: SharedString,
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().px_2().py_1().rounded(cx.theme().radius).bg(cx.theme().popover).border_1().border_color(cx.theme().border).text_sm().child(self.name.clone())
    }
}

impl App {
    fn drop_on(&mut self, item: &Dragged, folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !item.folder {
            return self.move_note(&item.path, folder, window, cx);
        }
        let name = item.path.rsplit('/').next().unwrap_or(&item.path);
        let to = if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") };
        if to != item.path && folder != item.path && !folder.starts_with(&format!("{}/", item.path)) {
            self.move_folder(&item.path, &to, window, cx);
        }
    }

    pub fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let zoom = self.settings.interface_zoom;
        let theme = cx.theme();
        let (muted, border, back) = (theme.muted_foreground, theme.sidebar_border, theme.sidebar);
        let sizes: Rc<Vec<_>> = Rc::new(self.rows.iter().map(|r| size(px(0.), px(r.height() * zoom))).collect());
        let empty = self.notes.is_empty();
        let width = self.resizing.unwrap_or(px(self.settings.sidebar_width_px * zoom));
        let list = v_virtual_list(cx.entity(), "notes", sizes, |this, range, _, cx| {
            range.map(|n| div().w_full().px_1().child(this.row(n, cx))).collect::<Vec<_>>()
        })
        .track_scroll(&self.list_scroll);
        v_flex()
            .relative()
            .flex_none()
            .w(width)
            .h_full()
            .bg(back)
            .border_r_1()
            .border_color(border)
            .child(
                h_flex()
                    .p_2()
                    .gap_1()
                    .child(Input::new(&self.search).small().cleanable(true).prefix(Icon::new(IconName::Search).small().text_color(muted)))
                    .child(
                        Button::new("folder")
                            .ghost()
                            .small()
                            .icon(IconName::FolderPlus)
                            .tooltip("New folder (Ctrl+Shift+N)")
                            .on_click(cx.listener(|t, _, w, cx| t.ask(Ask::NewFolder(String::new()), w, cx))),
                    ),
            )
            .child(
                div()
                    .id("list")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .on_drop(cx.listener(|t, item: &Dragged, w, cx| t.drop_on(item, "", w, cx)))
                    .when(empty, |d| d.child(div().p_3().text_sm().text_color(muted).child("No notes yet. Press Ctrl+N to start one.")))
                    .child(list)
                    .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.list_scroll))),
            )
            .children(self.git_line(cx))
            .child(
                div()
                    .id("edge")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(px(-3.))
                    .w(px(6.))
                    .cursor_col_resize()
                    .on_mouse_down(MouseButton::Left, cx.listener(|t, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        t.resizing = Some(e.position.x);
                    }))
                    .child(self.resize_watch(cx)),
            )
    }

    /// Follows the mouse while the edge of the list is dragged.
    fn resize_watch(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (app, active) = (cx.entity(), self.resizing.is_some());
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                if !active {
                    return;
                }
                let moving = app.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, _, _, cx| {
                    moving.update(cx, |t, cx| {
                        t.resizing = Some(e.position.x.clamp(px(170.), px(520.)));
                        cx.notify();
                    });
                });
                let app = app.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, _, window, cx| {
                    app.update(cx, |t, cx| {
                        if let Some(w) = t.resizing.take() {
                            let width = f32::from(w) / t.settings.interface_zoom;
                            t.change(window, cx, |s| s.sidebar_width_px = width);
                        }
                    });
                });
            },
        )
    }

    fn git_line(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let Git { repository: true, changed, ahead, behind, branch, remote, .. } = &self.git else { return None };
        let mut text = branch.clone();
        if *changed > 0 {
            text += &format!(" · {changed} changed");
        }
        if *ahead + *behind > 0 {
            text += &format!(" · ↑{ahead} ↓{behind}");
        }
        let theme = cx.theme();
        Some(
            h_flex()
                .px_2()
                .py_1()
                .gap_1()
                .border_t_1()
                .border_color(theme.sidebar_border)
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(Icon::new(IconName::GitBranch).xsmall())
                .child(div().flex_1().min_w_0().truncate().child(text))
                .when(*changed > 0, |d| {
                    d.child(Button::new("commit").ghost().xsmall().icon(IconName::Check).tooltip("Commit all changes").on_click(cx.listener(|t, _, w, cx| t.commit(w, cx))))
                })
                .when(remote.is_some(), |d| {
                    d.child(Button::new("sync").ghost().xsmall().icon(IconName::RefreshCw).tooltip("Pull and push").on_click(cx.listener(|t, _, w, cx| t.sync(w, cx))))
                }),
        )
    }

    fn row(&mut self, n: usize, cx: &mut Context<Self>) -> AnyElement {
        let zoom = self.settings.interface_zoom;
        let theme = cx.theme();
        let (muted, hover, chosen, radius) = (theme.muted_foreground, theme.list_hover, theme.border, theme.radius);
        let app = cx.entity();
        let Some(row) = self.rows.get(n) else { return div().into_any_element() };
        let height = px(row.height() * zoom);
        match row {
            Row::Label(text) => h_flex().h(height).px_3().text_xs().text_color(muted).child(*text).into_any_element(),
            Row::Folder { path, depth, open, count } => {
                let name: SharedString = path.rsplit('/').next().unwrap_or(path).to_string().into();
                let item = Dragged { path: path.clone(), folder: true, name: name.clone() };
                let (at, on, to) = (path.clone(), path.clone(), path.clone());
                let selected = self.selected_folder == *path;
                h_flex()
                    .id(SharedString::from(format!("folder {path}")))
                    .h(height)
                    .pl(px((6. + 14. * *depth as f32) * zoom))
                    .pr_2()
                    .gap_1p5()
                    .rounded(radius)
                    .text_sm()
                    .hover(|d| d.bg(hover))
                    .drag_over::<Dragged>(move |d, _, _, _| d.bg(chosen))
                    .child(Icon::new(if *open { IconName::ChevronDown } else { IconName::ChevronRight }).xsmall().text_color(muted))
                    .child(Icon::new(if *open { IconName::FolderOpen } else { IconName::Folder }).small().text_color(muted))
                    .child(div().flex_1().min_w_0().truncate().when(selected, |d| d.font_weight(FontWeight::SEMIBOLD)).child(name))
                    .child(div().text_xs().text_color(muted).child(count.to_string()))
                    .on_click(cx.listener(move |t, _, _, cx| {
                        t.selected_folder = at.clone();
                        if !t.open_folders.remove(&at) {
                            t.open_folders.insert(at.clone());
                        }
                        t.arrange(cx);
                    }))
                    .on_drag(item, |item, _, _, cx| cx.new(|_| item.clone()))
                    .on_drop(cx.listener(move |t, item: &Dragged, w, cx| {
                        cx.stop_propagation();
                        t.drop_on(item, &on, w, cx)
                    }))
                    .context_menu(move |menu, _, _| {
                        let item = |label: &'static str, f: fn(&mut App, String, &mut Window, &mut Context<App>)| {
                            let (app, path) = (app.clone(), to.clone());
                            PopupMenuItem::new(label).on_click(move |_, w, cx| {
                                let path = path.clone();
                                app.update(cx, |t, cx| f(t, path, w, cx))
                            })
                        };
                        menu.item(item("New note here", |t, p, w, cx| t.new_note_in(&p, w, cx)))
                            .item(item("New folder here…", |t, p, w, cx| t.ask(Ask::NewFolder(p), w, cx)))
                            .item(item("Rename…", |t, p, w, cx| t.ask(Ask::RenameFolder(p), w, cx)))
                            .item(item("Show in Explorer", |t, p, _, cx| {
                                if let Some(s) = &t.store {
                                    cx.reveal_path(&s.root.join(p));
                                }
                            }))
                            .separator()
                            .item(item("Delete…", |t, p, w, cx| t.ask(Ask::DeleteFolder(p), w, cx)))
                    })
                    .into_any_element()
            }
            Row::Note { note, depth, pinned } => {
                let open = self.note_id() == Some(&note.id);
                let title: SharedString = if open { self.title(cx).into() } else { note.title.clone().into() };
                let item = Dragged { path: note.id.clone(), folder: false, name: title.clone() };
                let (id, to, pinned) = (note.id.clone(), note.id.clone(), *pinned);
                let folders: Rc<Vec<String>> = Rc::new(self.folders.clone());
                let place = pinned as usize;
                v_flex()
                    .id(SharedString::from(format!("note {place} {}", note.id)))
                    .h(height)
                    .pl(px((8. + 14. * *depth as f32) * zoom))
                    .pr_2()
                    .justify_center()
                    .rounded(radius)
                    .map(|d| if open { d.bg(chosen) } else { d.hover(|d| d.bg(hover)) })
                    .child(
                        h_flex()
                            .gap_1()
                            .child(div().flex_1().min_w_0().truncate().text_sm().font_weight(FontWeight::MEDIUM).child(title))
                            .when(pinned, |d| d.child(Icon::new(IconName::Pin).xsmall().text_color(muted))),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .text_xs()
                            .text_color(muted)
                            .child(div().flex_none().child(when(note.modified)))
                            .child(div().flex_1().min_w_0().truncate().child(note.preview.clone())),
                    )
                    .on_click(cx.listener(move |t, _, w, cx| {
                        t.open_note(&id, w, cx);
                        t.focus_editor(w, cx);
                    }))
                    .on_drag(item, |item, _, _, cx| cx.new(|_| item.clone()))
                    .context_menu(move |menu, window, cx| {
                        let item = |label: &'static str, f: fn(&mut App, String, &mut Window, &mut Context<App>)| {
                            let (app, id) = (app.clone(), to.clone());
                            PopupMenuItem::new(label).on_click(move |_, w, cx| {
                                let id = id.clone();
                                app.update(cx, |t, cx| f(t, id, w, cx))
                            })
                        };
                        let menu = menu
                            .item(item(if pinned { "Unpin" } else { "Pin" }, |t, id, w, cx| t.pin(&id, w, cx)))
                            .item(item("Duplicate", |t, id, w, cx| t.duplicate(&id, w, cx)));
                        let menu = if folders.is_empty() {
                            menu
                        } else {
                            let (app, id, folders) = (app.clone(), to.clone(), folders.clone());
                            menu.submenu("Move to", window, cx, move |mut menu, _, _| {
                                for folder in std::iter::once("").chain(folders.iter().map(String::as_str)) {
                                    let (app, id, folder) = (app.clone(), id.clone(), folder.to_string());
                                    let label = if folder.is_empty() { "Top level".to_string() } else { folder.clone() };
                                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, w, cx| {
                                        app.update(cx, |t, cx| t.move_note(&id, &folder, w, cx))
                                    }));
                                }
                                menu.scrollable(true)
                            })
                        };
                        menu.item(item("Copy file path", |t, id, _, _| {
                            if let Some(s) = &t.store {
                                let path = s.path(&id).to_string_lossy().into_owned();
                                crate::clip::put(&path, None, &path).ok();
                            }
                        }))
                        .item(item("Show in Explorer", |t, id, _, cx| {
                            if let Some(s) = &t.store {
                                cx.reveal_path(&s.path(&id));
                            }
                        }))
                        .separator()
                        .item(item("Delete…", |t, id, w, cx| t.ask(Ask::DeleteNote(id), w, cx)))
                    })
                    .into_any_element()
            }
        }
    }
}
