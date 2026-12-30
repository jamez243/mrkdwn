//! The window: which note is open, saving, and what each command does.
use crate::{
    clip,
    editor::{self, Editor},
    look::{color, Look},
    themes,
    panels::{Ask, Find, Palette},
    run::{self, Git, Helper},
    settings_page::Page,
    sidebar::Row,
};
use gpui_kit_assets::IconName;
use gpui::{prelude::*, *};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{InputEvent, InputState},
    menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem},
    notification::Notification,
    h_flex, v_flex, scroll::Scrollbar, ActiveTheme, Disableable, Selectable, Sizable, Theme, ThemeMode, TitleBar, WindowExt,
};
use mrkdwn_core::{
    buffer::Block,
    copy,
    rows::Kind,
    store::{self, Config, Note, Settings, Store},
};
use notify::Watcher;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};

actions!(
    app,
    [
        NewNote, NewFolder, OpenFile, OpenFolder, Save, FindInNote, ReplaceInNote, SearchNotes, ShowPalette, ToggleSidebar,
        ToggleSource, FocusMode, ShowSettings, ZoomIn, ZoomOut, ZoomReset, Reload, ShowShortcuts, AskAi, NextNote, PreviousNote,
        CopyNotePlain, CopyNoteMarkdown, CopyNoteFormatted, ExportHtml, ExportMarkdown, Print, Close, FocusEditor, DeleteNote,
        TogglePlainCopy, GitCommit, GitSync, DuplicateNote, PinNote
    ]
);

pub fn keys() -> Vec<KeyBinding> {
    macro_rules! keys {
        ($($key:literal $action:expr),* $(,)?) => { vec![$(KeyBinding::new($key, $action, None)),*] };
    }
    keys![
        "ctrl-n" NewNote, "ctrl-shift-n" NewFolder, "ctrl-o" OpenFile, "ctrl-s" Save,
        "ctrl-f" FindInNote, "ctrl-h" ReplaceInNote, "ctrl-shift-f" SearchNotes,
        "ctrl-p" ShowPalette, "ctrl-\\" ToggleSidebar, "ctrl-shift-m" ToggleSource, "ctrl-shift-enter" FocusMode,
        "ctrl-," ShowSettings, "ctrl-=" ZoomIn, "ctrl-+" ZoomIn, "ctrl--" ZoomOut, "ctrl-0" ZoomReset,
        "ctrl-r" Reload, "ctrl-/" ShowShortcuts, "ctrl-j" AskAi, "alt-down" NextNote, "alt-up" PreviousNote,
        "ctrl-w" Close,
    ]
}

/// The text on screen, and what is on disk.
pub struct Open {
    /// A note in the folder, or a file from elsewhere.
    pub place: Place,
    /// Text as last read or written.
    pub saved: String,
    pub crlf: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    Note(String),
    File(PathBuf),
}

pub struct App {
    pub data: PathBuf,
    pub config: Config,
    pub settings: Settings,
    pub store: Option<Store>,
    pub notes: Vec<Note>,
    pub folders: Vec<String>,
    pub open: Option<Open>,
    /// The newest note opens by itself, but only when a folder is first shown.
    greet: bool,
    /// The file of the open note is gone; it may only have a new name.
    lost: bool,
    pub editor: Entity<Editor>,

    pub rows: Vec<Row>,
    pub open_folders: HashSet<String>,
    pub search: Entity<InputState>,
    pub found: Option<Vec<Note>>,
    pub list_scroll: gpui_component::VirtualListScrollHandle,
    pub selected_folder: String,

    pub page: Option<Page>,
    pub find: Option<Find>,
    pub palette: Option<Palette>,
    pub git: Git,
    pub busy: Option<SharedString>,
    pub focus_mode: bool,
    pub source: bool,
    pub helper: Helper,
    pub resizing: Option<Pixels>,

    /// A failure to report once a window is at hand.
    trouble: Option<SharedString>,
    saving: Option<Task<()>>,
    searching: Option<Task<()>>,
    watcher: Option<notify::RecommendedWatcher>,
    _watching: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl App {
    pub fn new(data: PathBuf, file: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = Config::load(&data);
        let store = config.notes_folder.clone().filter(|f| f.is_dir()).map(|root| Store { root });
        let settings = store.as_ref().map(Store::settings).unwrap_or_default();
        let look = look(&settings, dark(&settings, window));
        let editor = cx.new(|cx| Editor::new(look, window, cx));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search notes"));
        let subs = vec![
            cx.subscribe_in(&editor, window, Self::on_editor),
            cx.subscribe_in(&search, window, |this, _, e: &InputEvent, window, cx| match e {
                InputEvent::Change => this.run_search(cx),
                InputEvent::PressEnter { .. } => {
                    if let Some(id) = this.rows.iter().find_map(|r| r.note_id()) {
                        this.open_note(&id, window, cx);
                        this.focus_editor(window, cx);
                    }
                }
                _ => {}
            }),
            cx.observe_window_appearance(window, |this, window, cx| this.apply_settings(window, cx)),
            cx.on_app_quit(|this, cx| {
                this.save_now(cx);
                async {}
            }),
        ];
        let entity = cx.entity();
        window.on_window_should_close(cx, move |window, cx| {
            entity.update(cx, |this, cx| this.closing(window, cx));
            true
        });
        let mut app = App {
            data,
            config,
            settings,
            store,
            greet: true,
            lost: false,
            notes: vec![],
            folders: vec![],
            open: None,
            editor,
            rows: vec![],
            open_folders: HashSet::new(),
            search,
            found: None,
            list_scroll: gpui_component::VirtualListScrollHandle::new(),
            selected_folder: String::new(),
            page: None,
            find: None,
            palette: None,
            git: Git::default(),
            busy: None,
            focus_mode: false,
            source: false,
            helper: Helper::Claude,
            resizing: None,
            trouble: None,
            saving: None,
            searching: None,
            watcher: None,
            _watching: None,
            _subs: subs,
        };
        app.apply_settings(window, cx);
        app.watch(window, cx);
        if let Some(file) = file {
            app.open_path(&file, window, cx);
        }
        app.refresh(window, cx);
        app.focus_editor(window, cx);
        app
    }

    fn closing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_now(cx);
        let b = window.window_bounds();
        self.config.maximized = matches!(b, WindowBounds::Maximized(_));
        let b = b.get_bounds();
        self.config.window = Some([b.origin.x, b.origin.y, b.size.width, b.size.height].map(f32::from));
        self.config.save(&self.data).ok();
    }

    // ---- small helpers

    pub fn say(&self, text: impl Into<SharedString>, window: &mut Window, cx: &mut gpui::App) {
        window.push_notification(Notification::info(text), cx);
    }

    pub fn complain(&self, what: &str, e: impl std::fmt::Display, window: &mut Window, cx: &mut gpui::App) {
        window.push_notification(Notification::error(format!("{what}: {e}")), cx);
    }

    pub fn focus_editor(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.editor.read(cx).focus.clone(), cx);
    }

    pub fn text(&self, cx: &gpui::App) -> String {
        self.editor.read(cx).buffer.text().to_string()
    }

    pub fn note_id(&self) -> Option<&str> {
        match &self.open.as_ref()?.place {
            Place::Note(id) => Some(id),
            Place::File(_) => None,
        }
    }

    fn open_file_path(&self) -> Option<PathBuf> {
        Some(match &self.open.as_ref()?.place {
            Place::Note(id) => self.store.as_ref()?.path(id),
            Place::File(p) => p.clone(),
        })
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.settings.pinned_note_ids.iter().any(|p| p == id)
    }

    // ---- settings

    pub fn change(&mut self, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut Settings)) {
        f(&mut self.settings);
        if let Some(store) = &self.store
            && let Err(e) = store.save_settings(&self.settings)
        {
            self.complain("Could not save the settings", e, window, cx);
        }
        self.apply_settings(window, cx);
        self.arrange(cx);
    }

    pub fn apply_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dark = dark(&self.settings, window);
        let look = look(&self.settings, dark);
        paint_theme(&look, cx);
        window.set_rem_size(px(16. * self.settings.interface_zoom));
        let plain = self.settings.copy_as_plain_text;
        self.editor.update(cx, |e, cx| {
            e.plain_copy = plain;
            e.set_look(look, cx);
        });
        cx.notify();
    }

    fn zoom(&mut self, by: f32, window: &mut Window, cx: &mut Context<Self>) {
        let now = if by == 0. { 1. } else { ((self.settings.interface_zoom + by) * 10.).round() / 10. };
        self.change(window, cx, |s| s.interface_zoom = now.clamp(0.7, 2.));
    }

    /// Width of the text column.
    fn column(&self) -> Option<Pixels> {
        let width = match self.settings.editor_width.as_str() {
            "narrow" => 576.,
            "wide" => 1024.,
            "full" => return None,
            "custom" => self.settings.custom_editor_width_px.unwrap_or(768.),
            _ => 768.,
        };
        Some(px(width * self.settings.interface_zoom))
    }

    // ---- notes folder

    pub fn set_folder(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.save_now(cx);
        self.config.notes_folder = Some(root.clone());
        if let Err(e) = self.config.save(&self.data) {
            self.complain("Could not remember the folder", e, window, cx);
        }
        let store = Store { root };
        self.settings = store.settings();
        self.store = Some(store);
        self.greet = true;
        self.notes.clear();
        self.folders.clear();
        self.found = None;
        if self.note_id().is_some() {
            self.show_nothing(cx);
        }
        self.apply_settings(window, cx);
        self.watch(window, cx);
        self.refresh(window, cx);
    }

    fn watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.watcher = None;
        let (send, receive) = std::sync::mpsc::channel::<()>();
        let watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            let Ok(e) = e else { return };
            let ours = |p: &PathBuf| p.components().any(|c| c.as_os_str() == ".git") || p.extension().is_some_and(|x| x == "saving");
            if !matches!(e.kind, notify::EventKind::Access(_)) && !e.paths.iter().all(ours) {
                send.send(()).ok();
            }
        });
        let Ok(mut watcher) = watcher else { return };
        if let Some(store) = &self.store {
            watcher.watch(&store.root, notify::RecursiveMode::Recursive).ok();
        }
        // A second start of the app leaves the file it was asked to open here.
        let inbox = self.data.join("com.jamez243.mrkdwn").join("inbox");
        std::fs::create_dir_all(&inbox).ok();
        watcher.watch(&inbox, notify::RecursiveMode::NonRecursive).ok();
        self.watcher = Some(watcher);
        self._watching = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(400)).await;
                let mut any = false;
                loop {
                    match receive.try_recv() {
                        Ok(()) => any = true,
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        Err(_) => return,
                    }
                }
                if any
                    && this
                        .update_in(cx, |this, window, cx| {
                            this.read_inbox(&inbox, window, cx);
                            this.check_disk(cx);
                            this.refresh(window, cx);
                        })
                        .is_err()
                {
                    return;
                }
            }
        }));
    }

    fn read_inbox(&mut self, inbox: &Path, window: &mut Window, cx: &mut Context<Self>) {
        for entry in std::fs::read_dir(inbox).into_iter().flatten().flatten() {
            let asked = std::fs::read_to_string(entry.path()).unwrap_or_default();
            std::fs::remove_file(entry.path()).ok();
            window.activate_window();
            if !asked.trim().is_empty() {
                window.close_all_dialogs(cx);
                self.open_path(Path::new(asked.trim()), window, cx);
            }
        }
    }

    /// Lists the notes again, off the main thread.
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else { return };
        let (known, ignored) = (self.notes.clone(), self.settings.ignored_patterns.clone());
        let use_git = self.settings.git_enabled != Some(false);
        cx.spawn_in(window, async move |this, cx| {
            let root = store.root.clone();
            let work = cx.background_executor().spawn(async move {
                let listed = store.list(&ignored, &known);
                (listed, if use_git { run::status(&store.root) } else { Git::default() })
            });
            let ((notes, folders), git) = work.await;
            this.update_in(cx, |this, window, cx| {
                if this.store.as_ref().is_none_or(|s| s.root != root) {
                    return;
                }
                this.notes = notes;
                this.folders = folders;
                this.git = git;
                let titles = this.notes.iter().map(|n| n.title.clone().into()).collect();
                this.editor.update(cx, |e, _| e.titles = titles);
                if std::mem::take(&mut this.lost) {
                    this.find_lost(window, cx);
                }
                if std::mem::take(&mut this.greet)
                    && this.open.is_none()
                    && let Some(first) = this.notes.first().map(|n| n.id.clone())
                {
                    this.open_note(&first, window, cx);
                }
                if this.found.is_some() {
                    this.run_search(cx);
                }
                this.arrange(cx);
            })
            .ok();
        })
        .detach();
    }

    fn run_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().trim().to_string();
        let Some(store) = self.store.clone().filter(|_| !query.is_empty()) else {
            self.found = None;
            self.searching = None;
            return self.arrange(cx);
        };
        let notes = self.notes.clone();
        self.searching = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(120)).await;
            let found = cx.background_executor().spawn(async move { store.search(&notes, &query) }).await;
            this.update(cx, |this, cx| {
                this.found = Some(found);
                this.arrange(cx);
            })
            .ok();
        }));
    }

    /// Builds the rows of the notes list.
    pub fn arrange(&mut self, cx: &mut Context<Self>) {
        self.rows = crate::sidebar::rows(self);
        cx.notify();
    }

    // ---- open and save

    fn show(&mut self, place: Place, text: store::Text, window: &mut Window, cx: &mut Context<Self>) {
        let base = match (&place, &self.store) {
            (Place::File(p), _) => p.parent().map(Path::to_path_buf).unwrap_or_default(),
            (_, Some(store)) => store.root.clone(),
            _ => PathBuf::new(),
        };
        let raw = self.source;
        self.editor.update(cx, |e, cx| e.open(&text.text, base, raw, cx));
        self.open = Some(Open { place, saved: text.text, crlf: text.crlf });
        self.page = None;
        self.find = None;
        window.set_window_title(&format!("{} - Mrkdwn", self.title(cx)));
        self.arrange(cx);
    }

    fn show_nothing(&mut self, cx: &mut Context<Self>) {
        self.saving = None;
        self.open = None;
        self.find = None;
        self.editor.update(cx, |e, cx| e.open("", PathBuf::new(), false, cx));
        self.arrange(cx);
    }

    pub fn title(&self, cx: &gpui::App) -> String {
        match &self.open {
            None => "Mrkdwn".into(),
            Some(Open { place: Place::File(p), .. }) => p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            Some(_) => store::title(self.editor.read(cx).buffer.text()),
        }
    }

    pub fn open_note(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.note_id() == Some(id) {
            self.page = None;
            return cx.notify();
        }
        let id = &self.save_now(cx).filter(|(old, _)| old == id).map_or(id.to_string(), |(_, new)| new);
        let Some(store) = self.store.clone() else { return };
        match store::read(&store.path(id)) {
            Ok(text) => {
                self.selected_folder = id.rsplit_once('/').map_or(String::new(), |(f, _)| f.to_string());
                self.show(Place::Note(id.to_string()), text, window, cx);
            }
            Err(e) => self.complain("Could not open the note", e, window, cx),
        }
    }

    pub fn open_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let path = std::path::absolute(path).unwrap_or(path.to_path_buf());
        if path.is_dir() {
            return self.set_folder(path, window, cx);
        }
        if let Some(id) = self.store.as_ref().and_then(|s| s.id(&path)) {
            return self.open_note(&id, window, cx);
        }
        self.save_now(cx);
        match store::read(&path) {
            Ok(text) => self.show(Place::File(path), text, window, cx),
            Err(e) => self.complain("Could not open the file", e, window, cx),
        }
    }

    fn save_soon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.saving = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            this.update_in(cx, |this, window, cx| {
                this.save_now(cx);
                window.set_window_title(&format!("{} - Mrkdwn", this.title(cx)));
            })
            .ok();
        }));
    }

    /// Writes the open text if it changed. Returns the old and new id when the
    /// note's file got a new name.
    pub fn save_now(&mut self, cx: &mut Context<Self>) -> Option<(String, String)> {
        self.saving = None;
        let text = self.text(cx);
        let open = self.open.as_mut()?;
        if text == open.saved {
            return None;
        }
        let path = match &open.place {
            Place::Note(id) => self.store.as_ref()?.path(id),
            Place::File(p) => p.clone(),
        };
        // Another program changed the file since: keep its version too.
        if let Ok(disk) = store::read(&path)
            && disk.text != open.saved
            && disk.text != text
        {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let stamp = store::expand("{date} {time}");
            store::write(&path.with_file_name(format!("{stem} (other version {stamp}).md")), &disk.text, disk.crlf).ok();
        }
        let saved = match &open.place {
            Place::Note(id) => self.store.as_ref()?.save(id, &open.saved, &text, open.crlf).map(Some),
            Place::File(p) => store::write(p, &text, open.crlf).map(|_| None),
        };
        match saved {
            Ok(new) => {
                open.saved = text.clone();
                let old = match &open.place {
                    Place::Note(id) => id.clone(),
                    _ => return None,
                };
                let new = new?;
                self.renamed(&old, &new, &text, cx);
                (old != new).then_some((old, new))
            }
            Err(e) => {
                self.trouble = Some(format!("Could not save: {e}").into());
                cx.notify();
                None
            }
        }
    }

    /// Brings the list up to date after a save, without reading the disk.
    fn renamed(&mut self, old: &str, new: &str, text: &str, cx: &mut Context<Self>) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        self.notes.retain(|n| n.id != old);
        self.notes.insert(0, store::note(new.to_string(), text, now));
        if old != new {
            if let Some(open) = &mut self.open {
                open.place = Place::Note(new.to_string());
            }
            self.repin(|p| if p == old { new.to_string() } else { p });
        }
        self.arrange(cx);
    }

    fn repin(&mut self, f: impl Fn(String) -> String) {
        let pins: Vec<String> = self.settings.pinned_note_ids.iter().cloned().map(f).collect();
        if pins != self.settings.pinned_note_ids {
            self.settings.pinned_note_ids = pins;
            if let Some(store) = &self.store {
                store.save_settings(&self.settings).ok();
            }
        }
    }

    /// Loads the open text again if another program changed its file.
    fn check_disk(&mut self, cx: &mut Context<Self>) {
        let (Some(path), text) = (self.open_file_path(), self.text(cx)) else { return };
        let Some(open) = &mut self.open else { return };
        match store::read(&path) {
            Ok(disk) if disk.text != open.saved && text == open.saved => {
                open.saved = disk.text.clone();
                open.crlf = disk.crlf;
                self.editor.update(cx, |e, cx| {
                    e.buffer.reload(&disk.text);
                    cx.notify();
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && text == open.saved => {
                self.lost = true;
            }
            _ => {}
        }
    }

    /// Follows the open note to its new name, or closes it if it was deleted.
    fn find_lost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(open), Some(store)) = (&mut self.open, &self.store) else { return };
        let Place::Note(old) = &open.place else {
            self.show_nothing(cx);
            return self.say("The open file is no longer there.", window, cx);
        };
        if store.path(old).exists() {
            return;
        }
        let title = store::title(&open.saved);
        let same = |id: &str| store::read(&store.path(id)).is_ok_and(|t| t.text == open.saved);
        match self.notes.iter().find(|n| n.title == title && same(&n.id)).map(|n| n.id.clone()) {
            Some(new) => {
                let old = old.clone();
                open.place = Place::Note(new.clone());
                self.repin(|p| if p == old { new.clone() } else { p });
            }
            None => {
                self.show_nothing(cx);
                self.say("The open note is no longer there.", window, cx);
            }
        }
    }

    // ---- editor events

    fn on_editor(&mut self, _: &Entity<Editor>, event: &editor::Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            editor::Event::Changed => {
                if self.open.is_none() && self.store.is_some() && !self.editor.read(cx).buffer.text().is_empty() {
                    // Typing with no note open starts one.
                    let text = self.text(cx);
                    self.new_note(window, cx);
                    self.editor.update(cx, |e, cx| e.act(cx, |b| b.insert(&text)));
                }
                self.refind(cx);
                self.save_soon(window, cx);
            }
            editor::Event::Open(url) => self.open_link(url, window, cx),
            editor::Event::OpenNote(title) => self.open_title(title, window, cx),
            editor::Event::EditLink => self.ask_link(window, cx),
            editor::Event::PickImage => self.pick_image(window, cx),
            editor::Event::PasteImage(image) => {
                let ext = match image.format {
                    ImageFormat::Jpeg => "jpg",
                    ImageFormat::Webp => "webp",
                    ImageFormat::Gif => "gif",
                    ImageFormat::Svg => "svg",
                    ImageFormat::Bmp => "bmp",
                    ImageFormat::Tiff => "tiff",
                    _ => "png",
                };
                let name = store::expand(&format!("image-{{date}}-{{time}}.{ext}"));
                self.add_image(&name, &image.bytes, window, cx);
            }
            editor::Event::Say(text) => self.say(text.clone(), window, cx),
        }
    }

    pub fn open_link(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        if ["http://", "https://", "mailto:"].iter().any(|p| url.starts_with(p)) {
            return cx.open_url(url);
        }
        let Some(path) = self.editor.read(cx).image_path(url.split('#').next().unwrap_or(url)) else { return };
        let is_note = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"));
        if is_note && path.is_file() {
            self.open_path(&path, window, cx);
        } else if path.exists() {
            // Show it in its folder: a note must not be able to start a program.
            cx.reveal_path(&path);
        } else {
            self.say(format!("Nothing found at {url}"), window, cx);
        }
    }

    fn open_title(&mut self, title: &str, window: &mut Window, cx: &mut Context<Self>) {
        let title = title.split(['|', '#']).next().unwrap_or(title).trim().to_lowercase();
        let hit = self.notes.iter().find(|n| n.title.to_lowercase() == title || n.id.to_lowercase() == title);
        let hit = hit.or_else(|| self.notes.iter().find(|n| n.id.to_lowercase().ends_with(&format!("/{title}"))));
        match hit.map(|n| n.id.clone()) {
            Some(id) => self.open_note(&id, window, cx),
            None => self.say(format!("No note is called “{title}”."), window, cx),
        }
    }

    pub fn add_image(&mut self, name: &str, bytes: &[u8], window: &mut Window, cx: &mut Context<Self>) {
        // A file outside the folder keeps its pictures beside itself.
        let store = match &self.open {
            Some(Open { place: Place::File(p), .. }) => p.parent().map(|root| Store { root: root.to_path_buf() }),
            _ => self.store.clone(),
        };
        let Some(store) = store else { return };
        match store.add_asset(name, bytes) {
            Ok(path) => {
                let raw = self.source;
                self.editor.update(cx, |e, cx| {
                    e.act(cx, |b| {
                        let link = format!("![]({path})");
                        if raw { b.insert(&link) } else { b.insert_block(&format!("{link}\n\n"), link.len() + 2) }
                    })
                });
            }
            Err(e) => self.complain("Could not add the picture", e, window, cx),
        }
    }

    pub fn drop_files(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        for path in paths.paths() {
            let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            if ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"].contains(&ext.as_str()) && self.open.is_some() {
                match std::fs::read(path) {
                    Ok(bytes) => self.add_image(&path.file_name().unwrap_or_default().to_string_lossy(), &bytes, window, cx),
                    Err(e) => self.complain("Could not read the picture", e, window, cx),
                }
            } else {
                self.open_path(path, window, cx);
            }
        }
    }

    pub fn pick_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(false, "Add picture", window, cx, |this, path, window, cx| {
            this.drop_files(&ExternalPaths([path].into_iter().collect()), window, cx);
        });
    }

    pub fn pick(
        &mut self,
        folder: bool,
        prompt: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, PathBuf, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let options = PathPromptOptions { files: !folder, directories: folder, multiple: false, prompt: Some(prompt.to_string().into()) };
        let answer = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = answer.await
                && let Some(path) = paths.into_iter().next()
            {
                this.update_in(cx, |this, window, cx| then(this, path, window, cx)).ok();
            }
        })
        .detach();
    }

    // ---- notes

    pub fn new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = self.selected_folder.clone();
        self.new_note_in(&folder, window, cx);
    }

    pub fn new_note_in(&mut self, folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.save_now(cx);
        let Some(store) = self.store.clone() else {
            return self.choose_folder(window, cx);
        };
        match store.create(folder, &self.settings.default_note_name) {
            Ok(id) => {
                self.search.update(cx, |s, cx| s.set_value("", window, cx));
                self.found = None;
                if !folder.is_empty() {
                    self.open_folders.insert(folder.to_string());
                }
                let text = store::read(&store.path(&id)).map(|t| t.text).unwrap_or_default();
                self.notes.insert(0, store::note(id.clone(), &text, i64::MAX / 2));
                self.open_note(&id, window, cx);
                // The title is ready to be typed over.
                self.editor.update(cx, |e, cx| {
                    let row = e.buffer.doc().rows[0].content.clone();
                    e.show(row, cx);
                });
                self.focus_editor(window, cx);
            }
            Err(e) => self.complain("Could not make a note", e, window, cx),
        }
    }

    pub fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(true, "Use this folder", window, cx, |this, path, window, cx| this.set_folder(path, window, cx));
    }

    pub fn pin(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = id.to_string();
        self.change(window, cx, |s| {
            if s.pinned_note_ids.contains(&id) {
                s.pinned_note_ids.retain(|p| *p != id);
            } else {
                s.pinned_note_ids.push(id);
            }
        });
    }

    pub fn duplicate(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.save_now(cx);
        let Some(store) = &self.store else { return };
        match store.duplicate(id) {
            Ok(new) => self.open_note(&new, window, cx),
            Err(e) => self.complain("Could not copy the note", e, window, cx),
        }
        self.refresh(window, cx);
    }

    /// Moves notes and folders to the recycle bin.
    pub fn delete(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.save_now(cx);
        match trash::delete(&path) {
            Ok(()) => {
                if self.open_file_path().is_some_and(|p| p.starts_with(&path)) {
                    self.show_nothing(cx);
                }
                self.say("Moved to the recycle bin.", window, cx);
            }
            Err(e) => self.complain("Could not delete", e, window, cx),
        }
        self.refresh(window, cx);
    }

    pub fn move_note(&mut self, id: &str, folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = &self.save_now(cx).filter(|(old, _)| old == id).map_or(id.to_string(), |(_, new)| new);
        let Some(store) = &self.store else { return };
        match store.move_note(id, folder) {
            Ok(new) => {
                if self.note_id() == Some(id)
                    && let Some(open) = &mut self.open
                {
                    open.place = Place::Note(new.clone());
                }
                if let Some(n) = self.notes.iter_mut().find(|n| n.id == *id) {
                    n.id = new.clone();
                }
                self.repin(|p| if p == *id { new.clone() } else { p });
                self.open_folders.insert(folder.to_string());
                self.arrange(cx);
            }
            Err(e) => self.complain("Could not move the note", e, window, cx),
        }
    }

    pub fn move_folder(&mut self, from: &str, to: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.save_now(cx);
        let Some(store) = &self.store else { return };
        if let Err(e) = store.move_folder(from, to) {
            return self.complain("Could not change the folder", e, window, cx);
        }
        let inside = format!("{from}/");
        let fix = |p: String| p.strip_prefix(&inside).map(|rest| format!("{to}/{rest}")).unwrap_or(p);
        if let Some(Open { place: Place::Note(id), .. }) = &mut self.open {
            *id = fix(id.clone());
        }
        self.repin(fix);
        if self.open_folders.remove(from) {
            self.open_folders.insert(to.to_string());
        }
        self.selected_folder = String::new();
        self.refresh(window, cx);
    }

    fn step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.rows.iter().filter_map(Row::note_id).collect();
        let Some(now) = self.note_id() else { return };
        let Some(at) = ids.iter().position(|i| i == now) else { return };
        let next = if forward { ids.get(at + 1) } else { at.checked_sub(1).and_then(|n| ids.get(n)) };
        if let Some(id) = next.cloned() {
            self.open_note(&id, window, cx);
        }
    }

    // ---- copy and export

    fn copy_note(&mut self, how: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let buffer = mrkdwn_core::Buffer::new(&text);
        let all = 0..text.len();
        let done = match how {
            "plain" => clip::put(&copy::plain(&buffer, all), None, &text),
            "formatted" => clip::put(&copy::plain(&buffer, all.clone()), Some(&copy::html(&buffer, all)), &text),
            _ => clip::put(&text, None, &text),
        };
        match done {
            Ok(()) => self.say("Note copied.", window, cx),
            Err(e) => self.complain("Could not copy", e, window, cx),
        }
    }

    fn web_page(&self, print: bool, cx: &gpui::App) -> String {
        let title = self.title(cx).replace('&', "&amp;").replace('<', "&lt;");
        let base = self.store.as_ref().map(|s| s.root.to_string_lossy().replace('\\', "/")).unwrap_or_default();
        let body = copy::to_html(&self.text(cx)).replace("src=\"assets/", &format!("src=\"file:///{}/assets/", base.trim_start_matches('/')));
        let script = if print { "<script>addEventListener('load', () => print())</script>" } else { "" };
        format!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title><style>\
             body{{font:16px/1.6 system-ui,sans-serif;max-width:46rem;margin:2rem auto;padding:0 1rem;color:#1c1917}}\
             pre{{background:#f5f5f4;padding:1rem;border-radius:6px;white-space:pre-wrap}}code{{font-family:Consolas,monospace;font-size:.9em}}\
             blockquote{{border-left:3px solid #d6d3d1;margin-left:0;padding-left:1rem;color:#57534e}}\
             table{{border-collapse:collapse}}td,th{{border:1px solid #d6d3d1;padding:.35rem .6rem}}img{{max-width:100%}}\
             @media print{{body{{margin:0;max-width:none}}}}</style>{script}</head><body>{body}</body></html>"
        )
    }

    fn export(&mut self, html: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (ext, text) = if html { ("html", self.web_page(false, cx)) } else { ("md", self.text(cx)) };
        let name = format!("{}.{ext}", store::clean_name(&self.title(cx)));
        let folder = dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default();
        let answer = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = answer.await else { return };
            let done = std::fs::write(&path, text);
            this.update_in(cx, |this, window, cx| match done {
                Ok(()) => this.say(format!("Saved {}", path.display()), window, cx),
                Err(e) => this.complain("Could not save the file", e, window, cx),
            })
            .ok();
        })
        .detach();
    }

    /// Printing goes through the browser, which can also save a PDF.
    fn print(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = std::env::temp_dir().join("mrkdwn-print.html");
        match std::fs::write(&path, self.web_page(true, cx)) {
            Ok(()) => cx.open_with_system(&path),
            Err(e) => self.complain("Could not print", e, window, cx),
        }
    }

    // ---- git and AI

    /// Runs slow work off the main thread and reports how it went.
    pub fn work(
        &mut self,
        label: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
        job: impl FnOnce() -> Result<String, String> + Send + 'static,
        then: impl FnOnce(&mut Self, String, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.busy.is_some() {
            return self.say("Something else is still running.", window, cx);
        }
        self.busy = Some(label.to_string().into());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            // A thread of its own, so a slow tool can't hold up the app's workers.
            let (send, receive) = futures::channel::oneshot::channel();
            std::thread::spawn(move || send.send(job()).ok());
            let result = receive.await.unwrap_or(Err("it stopped without an answer".into()));
            this.update_in(cx, |this, window, cx| {
                let label = this.busy.take().unwrap_or_default();
                match result {
                    Ok(text) => then(this, text, window, cx),
                    Err(e) => this.complain(&format!("{label} failed"), e, window, cx),
                }
                this.refresh(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_now(cx);
        let Some(root) = self.store.as_ref().map(|s| s.root.clone()) else { return };
        if !self.git.repository || self.git.changed == 0 {
            return self.say("There is nothing to commit.", window, cx);
        }
        let message = format!("Update notes {}", store::expand("{date}"));
        self.work("Commit", window, cx, move || run::commit(&root, &message), |t, s, w, cx| t.say(s, w, cx));
    }

    pub fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_now(cx);
        let (Some(root), git) = (self.store.as_ref().map(|s| s.root.clone()), self.git.clone()) else { return };
        if git.remote.is_none() {
            return self.say("This folder has no git remote yet. Add one in Settings.", window, cx);
        }
        self.work("Sync", window, cx, move || run::sync(&root, &git), |t, s, w, cx| t.say(s, w, cx));
    }

    pub fn ask_ai(&mut self, request: String, window: &mut Window, cx: &mut Context<Self>) {
        let (helper, model, note) = (self.helper, self.settings.ollama_model.clone(), self.text(cx));
        let place = self.open.as_ref().map(|o| o.place.clone());
        let before = note.clone();
        self.work(
            &format!("{} edit", helper.name()),
            window,
            cx,
            move || run::edit(helper, &model, &note, &request),
            move |this, new, window, cx| {
                if this.open.as_ref().map(|o| &o.place) != place.as_ref() || this.text(cx) != before {
                    clip::put(&new, None, &new).ok();
                    return this.say("The note changed meanwhile, so I left it alone. The answer is on the clipboard.", window, cx);
                }
                this.editor.update(cx, |e, cx| e.act(cx, |b| b.reload(&new)));
                this.say("Note changed. Ctrl+Z brings the old text back.", window, cx);
            },
        );
    }

    // ---- find in note

    pub fn refind(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &self.find else { return };
        let query = find.query.read(cx).value().to_string();
        self.editor.update(cx, |e, cx| {
            e.matches = if query.is_empty() { vec![] } else { e.buffer.find(&query) };
            e.current_match = e.current_match.min(e.matches.len().saturating_sub(1));
            cx.notify();
        });
        cx.notify();
    }

    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find = None;
        self.editor.update(cx, |e, cx| {
            e.matches.clear();
            cx.notify();
        });
        self.focus_editor(window, cx);
        cx.notify();
    }

    fn on_close(&mut self, _: &Close, window: &mut Window, cx: &mut Context<Self>) {
        if self.page.take().is_some() {
            return cx.notify();
        }
        if matches!(self.open, Some(Open { place: Place::File(_), .. })) {
            self.save_now(cx);
            self.show_nothing(cx);
            return self.refresh(window, cx);
        }
        self.closing(window, cx);
        window.remove_window();
    }

    // ---- view

    fn top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let icon = |id: &'static str, icon: IconName, tip: &'static str| Button::new(id).ghost().small().icon(icon).tooltip(tip);
        // Windows treats the bar as a handle to move the window. This keeps the
        // place under a button out of it, or the button never gets the click.
        let solid = |button: AnyElement| div().flex_none().occlude().child(button);
        let has_note = self.open.is_some();
        TitleBar::new().child(
            h_flex()
                .w_full()
                .gap_1()
                .pr_2()
                .child(solid(icon("side", IconName::PanelLeft, "Notes list (Ctrl+\\)").on_click(cx.listener(|t, _, w, cx| t.toggle_sidebar(w, cx))).into_any_element()))
                .child(solid(icon("new", IconName::SquarePen, "New note (Ctrl+N)").on_click(cx.listener(|t, _, w, cx| t.new_note(w, cx))).into_any_element()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_center()
                        .text_sm()
                        .text_color(muted)
                        .child(self.busy.as_ref().map_or_else(|| self.title(cx), |b| format!("{b} is running…"))),
                )
                .child(solid(
                    icon("source", IconName::CodeXml, "Markdown source (Ctrl+Shift+M)")
                        .selected(self.source)
                        .disabled(!has_note)
                        .on_click(cx.listener(|t, _, _, cx| t.toggle_source(cx)))
                        .into_any_element(),
                ))
                .child(solid(icon("share", IconName::Copy, "Copy or export").disabled(!has_note).dropdown_menu(|menu, _, _| {
                    menu.menu("Copy without symbols", Box::new(CopyNotePlain))
                        .menu("Copy with formatting", Box::new(CopyNoteFormatted))
                        .menu("Copy as Markdown", Box::new(CopyNoteMarkdown))
                        .separator()
                        .menu("Print or save as PDF…", Box::new(Print))
                        .menu("Export web page…", Box::new(ExportHtml))
                        .menu("Export Markdown…", Box::new(ExportMarkdown))
                }).into_any_element()))
                .child(solid(icon("settings", IconName::Settings, "Settings (Ctrl+,)").on_click(cx.listener(|t, _, _, cx| t.toggle_settings(cx))).into_any_element())),
        )
    }

    fn format_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let buffer = &self.editor.read(cx).buffer;
        let (style, block) = (buffer.style(), buffer.block());
        let focus = self.editor.read(cx).focus.clone();
        let mark = |id: &'static str, icon: IconName, tip: &'static str, on: bool, action: Box<dyn Action>| {
            let focus = focus.clone();
            Button::new(id).ghost().small().icon(icon).tooltip(tip).selected(on).on_click(move |_, window, cx| {
                window.focus(&focus, cx);
                window.dispatch_action(action.boxed_clone(), cx);
            })
        };
        let heading = match block {
            Block::Heading(n) => format!("Heading {n}"),
            _ => "Text".into(),
        };
        let line = || div().w(px(1.)).h_4().mx_1().bg(cx.theme().border);
        h_flex()
            .justify_center()
            .py_1()
            .gap_0p5()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(Button::new("heading").ghost().small().label(heading).dropdown_caret(true).dropdown_menu({
                let focus = focus.clone();
                move |menu, _, _| {
                    menu.action_context(focus.clone())
                        .menu("Text", Box::new(editor::Paragraph))
                        .menu("Heading 1", Box::new(editor::Heading1))
                        .menu("Heading 2", Box::new(editor::Heading2))
                        .menu("Heading 3", Box::new(editor::Heading3))
                        .menu("Heading 4", Box::new(editor::Heading4))
                }
            }))
            .child(line())
            .child(mark("b", IconName::Bold, "Bold (Ctrl+B)", style.bold, Box::new(editor::Bold)))
            .child(mark("i", IconName::Italic, "Italic (Ctrl+I)", style.italic, Box::new(editor::Italic)))
            .child(mark("s", IconName::Strikethrough, "Strikethrough (Ctrl+Shift+X)", style.strike, Box::new(editor::Strike)))
            .child(mark("c", IconName::Code, "Code (Ctrl+E)", style.code, Box::new(editor::Code)))
            .child(mark("l", IconName::Link, "Link (Ctrl+K)", style.link, Box::new(editor::EditLink)))
            .child(line())
            .child(mark("ul", IconName::List, "Bulleted list", block == Block::Bullet, Box::new(editor::Bullets)))
            .child(mark("ol", IconName::ListOrdered, "Numbered list", block == Block::Number, Box::new(editor::Numbers)))
            .child(mark("tl", IconName::ListTodo, "Task list", block == Block::Task, Box::new(editor::Tasks)))
            .child(mark("q", IconName::Quote, "Quote", block == Block::Quote, Box::new(editor::Quote)))
            .child(mark("cb", IconName::SquareCode, "Code block", false, Box::new(editor::CodeBlock)))
    }

    pub fn toggle_sidebar(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.config.sidebar_hidden = !self.config.sidebar_hidden;
        self.focus_mode = false;
        self.config.save(&self.data).ok();
        cx.notify();
    }

    pub fn toggle_source(&mut self, cx: &mut Context<Self>) {
        self.source = !self.source;
        let raw = self.source;
        self.editor.update(cx, |e, cx| e.set_raw(raw, cx));
        cx.notify();
    }

    pub fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        self.page = if self.page.is_some() { None } else { Some(Page::General) };
        cx.notify();
    }

    fn note_view(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.store.is_none() && self.open.is_none() {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .child(div().text_xl().font_weight(FontWeight::BOLD).child("Welcome to Mrkdwn"))
                .child(div().text_color(cx.theme().muted_foreground).child("Pick the folder that holds your notes, or an empty one."))
                .child(Button::new("pick").primary().label("Choose folder").on_click(cx.listener(|t, _, w, cx| t.choose_folder(w, cx))))
                .into_any_element();
        }
        if self.open.is_none() {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .text_color(cx.theme().muted_foreground)
                .child("No note is open.")
                .child(Button::new("first").label("New note").on_click(cx.listener(|t, _, w, cx| t.new_note(w, cx))))
                .into_any_element();
        }
        let scroll = self.editor.read(cx).scroll.clone();
        let editor = self.editor.clone();
        let width = self.column();
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("note")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .child(
                        // Padding lies inside the editor, so clicks beside the text reach it.
                        div().min_h_full().px(px(32.)).pt(px(28.)).pb(px(200.)).child(
                            div().mx_auto().when_some(width, |d, w| d.max_w(w)).child(self.editor.clone()),
                        ),
                    )
                    .on_mouse_down(MouseButton::Left, {
                        let editor = editor.clone();
                        move |event, window, cx| editor.update(cx, |e, cx| e.press_outside(event, window, cx))
                    })
                    .context_menu(move |menu, window, cx| editor_menu(menu, &editor, window, cx)),
            )
            .child(div().absolute().inset_0().child(Scrollbar::vertical(&scroll)))
            .into_any_element()
    }
}

fn editor_menu(menu: PopupMenu, editor: &Entity<Editor>, _: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
    let e = editor.read(cx);
    let selected = !e.buffer.selection().is_empty();
    let table = matches!(e.buffer.row().kind, Kind::Table { .. });
    let link = e.buffer.link();
    let menu = menu
        .action_context(e.focus.clone())
        .menu_with_enable("Cut", Box::new(editor::Cut), selected)
        .menu_with_enable("Copy", Box::new(editor::Copy), selected)
        .menu_with_enable("Copy without symbols", Box::new(editor::CopyPlain), selected)
        .menu_with_enable("Copy as Markdown", Box::new(editor::CopyMarkdown), selected)
        .menu("Paste", Box::new(editor::Paste))
        .menu("Paste as plain text", Box::new(editor::PastePlain))
        .separator();
    let menu = match link {
        Some((_, _, url)) => {
            let editor = editor.clone();
            menu.item(PopupMenuItem::new("Open link").on_click(move |_, _, cx| {
                let url = url.clone();
                editor.update(cx, |_, cx| cx.emit(editor::Event::Open(url)))
            }))
        }
        None => menu,
    };
    let menu = menu.menu("Link…", Box::new(editor::EditLink)).menu("Select all", Box::new(editor::SelectAll));
    if !table {
        return menu;
    }
    menu.separator()
        .menu("Add row below", Box::new(editor::AddRow))
        .menu("Add column after", Box::new(editor::AddColumn))
        .menu("Align left", Box::new(editor::AlignLeft))
        .menu("Align centre", Box::new(editor::AlignCenter))
        .menu("Align right", Box::new(editor::AlignRight))
        .menu("Delete row", Box::new(editor::DeleteRow))
        .menu("Delete column", Box::new(editor::DeleteColumn))
        .menu("Delete table", Box::new(editor::DeleteTable))
}

impl Render for App {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        macro_rules! on {
            ($div:expr, $($action:ident => |$t:ident, $w:ident, $cx:ident| $body:expr),* $(,)?) => {
                $div$(.on_action(cx.listener(|$t, _: &$action, $w, $cx| { $body; })))*
            };
        }
        let sidebar = !self.config.sidebar_hidden && !self.focus_mode && self.store.is_some();
        let bar = self.open.is_some() && self.page.is_none() && !self.source && !self.focus_mode;
        let view = v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .on_action(cx.listener(Self::on_close))
            .on_drop(cx.listener(|t, paths: &ExternalPaths, w, cx| t.drop_files(paths, w, cx)));
        let view = on!(view,
            NewNote => |t, w, cx| t.new_note(w, cx),
            NewFolder => |t, w, cx| { let parent = t.selected_folder.clone(); t.ask(Ask::NewFolder(parent), w, cx) },
            OpenFile => |t, w, cx| t.pick(false, "Open", w, cx, |t, p, w, cx| t.open_path(&p, w, cx)),
            OpenFolder => |t, w, cx| t.choose_folder(w, cx),
            Save => |t, _w, cx| t.save_now(cx),
            FindInNote => |t, w, cx| t.show_find(false, w, cx),
            ReplaceInNote => |t, w, cx| t.show_find(true, w, cx),
            SearchNotes => |t, w, cx| {
                t.config.sidebar_hidden = false;
                t.focus_mode = false;
                t.search.update(cx, |s, cx| s.focus(w, cx));
                cx.notify()
            },
            ShowPalette => |t, w, cx| t.show_palette(w, cx),
            ToggleSidebar => |t, w, cx| t.toggle_sidebar(w, cx),
            ToggleSource => |t, _w, cx| t.toggle_source(cx),
            FocusMode => |t, _w, cx| { t.focus_mode = !t.focus_mode; cx.notify() },
            ShowSettings => |t, _w, cx| t.toggle_settings(cx),
            ShowShortcuts => |t, _w, cx| { t.page = Some(Page::Shortcuts); cx.notify() },
            ZoomIn => |t, w, cx| t.zoom(0.1, w, cx),
            ZoomOut => |t, w, cx| t.zoom(-0.1, w, cx),
            ZoomReset => |t, w, cx| t.zoom(0., w, cx),
            Reload => |t, w, cx| { t.check_disk(cx); t.refresh(w, cx) },
            AskAi => |t, w, cx| t.ask(Ask::Ai, w, cx),
            NextNote => |t, w, cx| t.step(true, w, cx),
            PreviousNote => |t, w, cx| t.step(false, w, cx),
        );
        let view = on!(view,
            CopyNotePlain => |t, w, cx| t.copy_note("plain", w, cx),
            CopyNoteFormatted => |t, w, cx| t.copy_note("formatted", w, cx),
            CopyNoteMarkdown => |t, w, cx| t.copy_note("markdown", w, cx),
            ExportHtml => |t, w, cx| t.export(true, w, cx),
            ExportMarkdown => |t, w, cx| t.export(false, w, cx),
            Print => |t, w, cx| t.print(w, cx),
            FocusEditor => |t, w, cx| t.focus_editor(w, cx),
            GitCommit => |t, w, cx| t.commit(w, cx),
            GitSync => |t, w, cx| t.sync(w, cx),
            TogglePlainCopy => |t, w, cx| {
                t.change(w, cx, |s| s.copy_as_plain_text = !s.copy_as_plain_text);
                let on = t.settings.copy_as_plain_text;
                t.say(if on { "Copy now leaves out Markdown symbols." } else { "Copy now keeps Markdown symbols." }, w, cx)
            },
            DeleteNote => |t, w, cx| if let Some(id) = t.note_id().map(str::to_string) { t.ask(Ask::DeleteNote(id), w, cx) },
            DuplicateNote => |t, w, cx| if let Some(id) = t.note_id().map(str::to_string) { t.duplicate(&id, w, cx) },
            PinNote => |t, w, cx| if let Some(id) = t.note_id().map(str::to_string) { t.pin(&id, w, cx) },
        );
        if let Some(trouble) = self.trouble.take() {
            window.defer(cx, |window, cx| window.push_notification(Notification::error(trouble), cx));
        }
        view.child(self.top_bar(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .when(sidebar, |d| d.child(self.sidebar(cx)))
                    .child(
                        v_flex()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .when(bar, |d| d.child(self.format_bar(cx)))
                            .child(if self.page.is_some() { self.settings_view(cx) } else { self.note_view(cx) })
                            .children(self.find_view(cx)),
                    ),
            )
            .children(self.palette_view(cx))
    }
}

// ---- looks

pub fn dark(settings: &Settings, window: &Window) -> bool {
    match settings.theme.mode.as_str() {
        "dark" => true,
        "light" => false,
        _ => matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark),
    }
}

fn look(settings: &Settings, dark: bool) -> Look {
    let theme = themes::find(if dark { &settings.theme.dark } else { &settings.theme.light }, dark);
    let mono = if cfg!(windows) { "Consolas" } else { "DejaVu Sans Mono" };
    let font = match settings.editor_font.base_font_family.as_str() {
        "serif" if cfg!(windows) => "Georgia",
        "serif" => "DejaVu Serif",
        "monospace" => mono,
        _ if cfg!(windows) => "Segoe UI",
        _ => "Inter",
    };
    Look {
        font: font.into(),
        mono: mono.into(),
        size: settings.editor_font.base_font_size * settings.interface_zoom,
        line_height: settings.editor_font.line_height,
        theme,
        text: color(theme.text),
        muted: color(theme.muted),
        border: color(theme.border),
        panel: color(theme.panel),
        accent: color(theme.accent),
        selection: color(theme.select),
        found: color(theme.found).opacity(0.75),
    }
}

/// Gives the buttons, menus and boxes the same colours as the note.
fn paint_theme(look: &Look, cx: &mut gpui::App) {
    let theme = look.theme;
    Theme::change(if theme.dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    let look = look.clone();
    Theme::update(cx, |t| {
        t.background = color(theme.back);
        t.foreground = look.text;
        t.popover = color(if theme.dark { theme.panel } else { theme.back });
        t.popover_foreground = look.text;
        t.muted = look.panel;
        t.muted_foreground = look.muted;
        t.border = look.border;
        t.input = look.border;
        t.accent = color(theme.hover);
        t.accent_foreground = look.text;
        t.primary = look.accent;
        t.primary_foreground = color(theme.back);
        t.primary_hover = look.accent.opacity(0.85);
        t.primary_active = look.accent.opacity(0.75);
        t.secondary = look.panel;
        t.secondary_foreground = look.text;
        t.secondary_hover = color(theme.hover);
        t.secondary_active = look.border;
        t.sidebar = color(theme.side);
        t.sidebar_foreground = look.text;
        t.sidebar_border = look.border;
        t.title_bar = color(theme.side);
        t.title_bar_border = look.border;
        t.selection = look.selection;
        t.ring = look.muted;
        t.caret = look.text;
        t.list_hover = color(theme.hover);
        t.link = look.accent;
        t.radius = px(6.);
    });
}
