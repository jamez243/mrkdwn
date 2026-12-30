//! Notes on disk, and the settings kept beside them.
use crate::inline;
use chrono::{Datelike, Local};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

/// Folders that never hold notes.
const HIDDEN: &[&str] = &[".git", ".scratch", ".mrkdwn", ".obsidian", ".trash", "assets"];
pub const IGNORED: &[&str] = &[
    "node_modules", ".next", ".nuxt", "dist", "build", "out", "target", "vendor", "__pycache__", ".venv", "venv", ".cache",
];
const DEPTH: usize = 10;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    /// Path inside the notes folder, with `/`, without `.md`.
    pub id: String,
    pub title: String,
    pub preview: String,
    /// Seconds since 1970.
    pub modified: i64,
}

impl Note {
    pub fn folder(&self) -> &str {
        self.id.rsplit_once('/').map_or("", |(f, _)| f)
    }
}

/// A text and the line ends its file uses.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    pub text: String,
    pub crlf: bool,
}

pub fn read(path: &Path) -> io::Result<Text> {
    let bytes = fs::read(path)?;
    let text = String::from_utf8(bytes).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "the file is not UTF-8 text"))?;
    let crlf = text.contains("\r\n");
    Ok(Text { text: text.replace("\r\n", "\n"), crlf })
}

/// Writes beside the file first, so a crash can't leave half a note.
pub fn write(path: &Path, text: &str, crlf: bool) -> io::Result<()> {
    let text = if crlf { text.replace('\n', "\r\n") } else { text.to_string() };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temporary = path.with_file_name(format!(".{name}.saving"));
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path).inspect_err(|_| {
        fs::remove_file(&temporary).ok();
    })
}

#[derive(Clone, Debug)]
pub struct Store {
    pub root: PathBuf,
}

impl Store {
    pub fn path(&self, id: &str) -> PathBuf {
        self.root.join(format!("{id}.md"))
    }

    pub fn id(&self, path: &Path) -> Option<String> {
        let inside = path.strip_prefix(&self.root).ok()?;
        let ext = inside.extension()?.to_str()?;
        if !ext.eq_ignore_ascii_case("md") {
            return None;
        }
        let id = inside.with_extension("").to_string_lossy().replace('\\', "/");
        (!id.split('/').any(|p| HIDDEN.contains(&p) || p.starts_with('.'))).then_some(id)
    }

    fn walk(&self, ignored: &[String]) -> impl Iterator<Item = walkdir::DirEntry> {
        let ignored = ignored.to_vec();
        walkdir::WalkDir::new(&self.root)
            .max_depth(DEPTH)
            .into_iter()
            .filter_entry(move |e| {
                let name = e.file_name().to_string_lossy();
                e.depth() == 0
                    || !e.file_type().is_dir()
                    || !(name.starts_with('.') || HIDDEN.contains(&name.as_ref()) || ignored.iter().any(|i| *i == name))
            })
            .filter_map(Result::ok)
    }

    /// Notes, newest first, and folders in order of name.
    pub fn list(&self, ignored: &[String], known: &[Note]) -> (Vec<Note>, Vec<String>) {
        let known: HashMap<&str, &Note> = known.iter().map(|n| (n.id.as_str(), n)).collect();
        let (mut notes, mut folders) = (vec![], vec![]);
        for entry in self.walk(ignored) {
            if entry.file_type().is_dir() {
                if let Ok(inside) = entry.path().strip_prefix(&self.root)
                    && entry.depth() > 0
                {
                    folders.push(inside.to_string_lossy().replace('\\', "/"));
                }
                continue;
            }
            let Some(id) = self.id(entry.path()) else { continue };
            let modified = entry.metadata().ok().and_then(|m| m.modified().ok()).map_or(0, |t| {
                t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
            });
            if let Some(same) = known.get(id.as_str()).filter(|n| n.modified == modified) {
                notes.push((*same).clone());
                continue;
            }
            if let Ok(text) = read(entry.path()) {
                notes.push(note(id, &text.text, modified));
            }
        }
        notes.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.id.cmp(&b.id)));
        folders.sort_by_key(|f| f.to_lowercase());
        (notes, folders)
    }

    /// A path that is free, with `-1`, `-2` and so on when needed.
    fn free(&self, folder: &str, name: &str) -> String {
        let base = if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") };
        if !self.path(&base).exists() {
            return base;
        }
        (1..).map(|n| format!("{base}-{n}")).find(|id| !self.path(id).exists()).unwrap()
    }

    pub fn create(&self, folder: &str, template: &str) -> io::Result<String> {
        let mut name = clean_name(&expand(template));
        if name.contains("{counter}") {
            let pattern = name.clone();
            let folder = if folder.is_empty() { String::new() } else { format!("{folder}/") };
            name = (1..).map(|n| pattern.replace("{counter}", &n.to_string())).find(|n| !self.path(&format!("{folder}{n}")).exists()).unwrap();
        }
        let id = self.free(folder, &name);
        let path = self.path(&id);
        fs::create_dir_all(path.parent().unwrap_or(&self.root))?;
        let title = id.rsplit('/').next().unwrap_or(&id);
        write(&path, &format!("# {title}\n\n"), false)?;
        Ok(id)
    }

    /// Saves a note. The file name follows the title when it did so before.
    pub fn save(&self, id: &str, before: &str, text: &str, crlf: bool) -> io::Result<String> {
        let path = self.path(id);
        write(&path, text, crlf)?;
        let (old, new) = (clean_name(&title(before)), clean_name(&title(text)));
        let (folder, name) = id.rsplit_once('/').unwrap_or(("", id));
        let follows = name == old || name.strip_prefix(&old).is_some_and(|r| r.strip_prefix('-').is_some_and(|n| n.parse::<u32>().is_ok()));
        if old == new || !follows {
            return Ok(id.to_string());
        }
        // Windows sees names that differ only in case as the same file.
        let wanted = if folder.is_empty() { new.clone() } else { format!("{folder}/{new}") };
        let target = if wanted.to_lowercase() == id.to_lowercase() { wanted } else { self.free(folder, &new) };
        fs::rename(&path, self.path(&target))?;
        Ok(target)
    }

    pub fn duplicate(&self, id: &str) -> io::Result<String> {
        let (folder, _) = id.rsplit_once('/').unwrap_or(("", id));
        let source = read(&self.path(id))?;
        let name = format!("{} (Copy)", title(&source.text));
        let new = self.free(folder, &clean_name(&name));
        let text = match source.text.strip_prefix("# ").and_then(|r| r.split_once('\n')) {
            Some((_, rest)) => format!("# {name}\n{rest}"),
            None => source.text.clone(),
        };
        write(&self.path(&new), &text, source.crlf)?;
        Ok(new)
    }

    pub fn move_note(&self, id: &str, folder: &str) -> io::Result<String> {
        let (old, name) = id.rsplit_once('/').unwrap_or(("", id));
        if old == folder {
            return Ok(id.to_string());
        }
        let new = self.free(folder, name);
        fs::create_dir_all(self.root.join(folder))?;
        fs::rename(self.path(id), self.path(&new))?;
        Ok(new)
    }

    pub fn create_folder(&self, parent: &str, name: &str) -> io::Result<String> {
        let name = clean_name(name);
        let path = if parent.is_empty() { name } else { format!("{parent}/{name}") };
        fs::create_dir(self.root.join(&path))?;
        Ok(path)
    }

    /// Renames or moves a folder.
    pub fn move_folder(&self, from: &str, to: &str) -> io::Result<()> {
        let target = self.root.join(to);
        if target.exists() && from.to_lowercase() != to.to_lowercase() {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "a folder with that name is already there"));
        }
        fs::rename(self.root.join(from), target)
    }

    /// Notes that hold every word, best match first.
    pub fn search(&self, notes: &[Note], query: &str) -> Vec<Note> {
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
        if words.is_empty() {
            return notes.to_vec();
        }
        let whole = words.join(" ");
        let mut found: Vec<(i32, Note)> = notes
            .iter()
            .filter_map(|n| {
                let title = n.title.to_lowercase();
                let text = read(&self.path(&n.id)).map(|t| t.text).unwrap_or_default();
                let low = text.to_lowercase();
                if !words.iter().all(|w| title.contains(w) || low.contains(w)) {
                    return None;
                }
                let mut score = words.iter().filter(|w| title.contains(*w)).count() as i32 * 10;
                score += if title.starts_with(&whole) { 20 } else { 0 } + if low.contains(&whole) { 5 } else { 0 };
                let mut note = n.clone();
                if let Some(line) = text.lines().skip(1).find(|l| words.iter().any(|w| l.to_lowercase().contains(w))) {
                    note.preview = snippet(&strip(line), &words);
                }
                Some((score, note))
            })
            .collect();
        found.sort_by_key(|(score, _)| -score);
        found.into_iter().map(|(_, n)| n).collect()
    }

    /// Puts a picture in `assets` and returns its path for a link.
    pub fn add_asset(&self, name: &str, bytes: &[u8]) -> io::Result<String> {
        let folder = self.root.join("assets");
        fs::create_dir_all(&folder)?;
        let (stem, ext) = name.rsplit_once('.').unwrap_or((name, "png"));
        let stem = clean_name(stem).replace(' ', "-");
        let file = std::iter::once(format!("{stem}.{ext}"))
            .chain((1..).map(|n| format!("{stem}-{n}.{ext}")))
            .find(|f| !folder.join(f).exists() || fs::read(folder.join(f)).is_ok_and(|b| b == bytes))
            .unwrap();
        fs::write(folder.join(&file), bytes)?;
        Ok(format!("assets/{file}"))
    }

    pub fn settings_path(&self) -> PathBuf {
        self.root.join(".mrkdwn").join("settings.json")
    }

    /// Settings of this folder. The first time, they come from Scratch.
    pub fn settings(&self) -> Settings {
        let load = |p: PathBuf| {
            let mut value: serde_json::Value = serde_json::from_slice(&fs::read(p).ok()?).ok()?;
            drop_nulls(&mut value);
            serde_json::from_value(value).ok()
        };
        load(self.settings_path()).or_else(|| load(self.root.join(".scratch").join("settings.json"))).unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &Settings) -> io::Result<()> {
        let path = self.settings_path();
        fs::create_dir_all(path.parent().unwrap())?;
        write(&path, &serde_json::to_string_pretty(settings)?, false)
    }
}

pub fn note(id: String, text: &str, modified: i64) -> Note {
    Note { id, title: title(text), preview: preview(text), modified }
}

pub fn clean_name(title: &str) -> String {
    let name: String = title
        .chars()
        .filter(|c| !matches!(c, '\u{a0}' | '\u{feff}') && !c.is_control())
        .map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c })
        .collect();
    // Windows drops dots and spaces at the end of a name.
    let name = name.trim().trim_end_matches(['.', ' ']).trim_start_matches('.');
    let stem = name.split('.').next().unwrap_or("").to_lowercase();
    let device = ["con", "prn", "aux", "nul"].contains(&stem.as_str())
        || (stem.len() == 4 && (stem.starts_with("com") || stem.starts_with("lpt")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    match name {
        "" => "Untitled".into(),
        _ if device => format!("{name}-"),
        _ => name.chars().take(120).collect(),
    }
}

pub fn expand(template: &str) -> String {
    let now = Local::now();
    let day = now.day();
    let end = match (day % 100, day % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    let f = |s: &str| now.format(s).to_string();
    let mut out = template.to_string();
    for (tag, value) in [
        ("{timestamp}", now.timestamp().to_string()),
        ("{date}", f("%Y-%m-%d")),
        ("{year}", f("%Y")),
        ("{month}", f("%m")),
        ("{day}", f("%d")),
        ("{monthName}", f("%B")),
        ("{monthShort}", f("%b")),
        ("{weekday}", f("%A")),
        ("{weekdayShort}", f("%a")),
        ("{dayOrdinal}", format!("{day}{end}")),
        ("{time}", f("%H-%M-%S")),
    ] {
        out = out.replace(tag, &value);
    }
    out
}

fn without_front(text: &str) -> &str {
    text.strip_prefix("---\n").and_then(|r| r.split_once("\n---\n")).map_or(text, |(_, rest)| rest)
}

pub fn title(text: &str) -> String {
    let line = without_front(text).lines().map(str::trim).find(|l| !strip(l).is_empty()).unwrap_or("");
    let title: String = strip(line).chars().take(100).collect();
    if title.is_empty() { "Untitled".into() } else { title }
}

fn preview(text: &str) -> String {
    let lines = without_front(text).lines().map(str::trim).filter(|l| !l.is_empty());
    lines.skip(1).map(strip).find(|l| !l.is_empty()).unwrap_or_default().chars().take(100).collect()
}

/// One line without its Markdown symbols.
fn strip(line: &str) -> String {
    let doc = crate::rows::parse(line.trim());
    let Some(row) = doc.rows.first() else { return String::new() };
    let content = &line.trim()[row.content.clone()];
    inline::parse(content).plain(content, 0..content.len()).trim().to_string()
}

fn snippet(line: &str, words: &[String]) -> String {
    let low = line.to_lowercase();
    let at = words.iter().filter_map(|w| low.find(w.as_str())).min().unwrap_or(0);
    let skip = line.char_indices().filter(|(i, _)| *i < at).count().saturating_sub(20);
    let text: String = line.chars().skip(skip).take(100).collect();
    if skip > 0 { format!("…{text}") } else { text }
}

pub fn unescape_url(url: &str) -> String {
    let b = url.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let hex = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex.filter(|_| b[i] == b'%') {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---- settings. The names match Scratch, so its file can be read once.

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub theme: ThemeChoice,
    pub editor_font: FontChoice,
    pub git_enabled: Option<bool>,
    pub pinned_note_ids: Vec<String>,
    pub editor_width: String,
    pub custom_editor_width_px: Option<f32>,
    pub default_note_name: String,
    pub interface_zoom: f32,
    pub sidebar_width_px: f32,
    pub folders_enabled: bool,
    pub ignored_patterns: Vec<String>,
    /// Copied text leaves out Markdown symbols.
    pub copy_as_plain_text: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ThemeChoice {
    pub mode: String,
    /// Names of the themes for the light and the dark mode.
    pub light: String,
    pub dark: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct FontChoice {
    /// "system-sans", "serif", "monospace" or the name of an installed font.
    pub base_font_family: String,
    pub base_font_weight: f32,
    /// Empty for the usual one.
    pub code_font_family: String,
    pub code_font_weight: f32,
    pub base_font_size: f32,
    pub line_height: f32,
}

impl Default for ThemeChoice {
    fn default() -> Self {
        ThemeChoice { mode: "system".into(), light: "Paper".into(), dark: "Charcoal".into() }
    }
}

impl Default for FontChoice {
    fn default() -> Self {
        FontChoice { base_font_family: "system-sans".into(), base_font_weight: 400., code_font_family: String::new(), code_font_weight: 400., base_font_size: 15., line_height: 1.6 }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Default::default(),
            editor_font: Default::default(),
            git_enabled: None,
            pinned_note_ids: vec![],
            editor_width: "normal".into(),
            custom_editor_width_px: None,
            default_note_name: "Untitled".into(),
            interface_zoom: 1.,
            sidebar_width_px: 256.,
            folders_enabled: true,
            ignored_patterns: IGNORED.iter().map(|s| s.to_string()).collect(),
            copy_as_plain_text: false,
        }
    }
}

/// Scratch writes `null` for each setting nobody touched.
fn drop_nulls(value: &mut serde_json::Value) {
    if let Some(map) = value.as_object_mut() {
        map.retain(|_, v| !v.is_null());
        map.values_mut().for_each(drop_nulls);
    }
}

/// What the app remembers outside the notes folder.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub notes_folder: Option<PathBuf>,
    pub window: Option<[f32; 4]>,
    pub maximized: bool,
    pub sidebar_hidden: bool,
    /// The AI service. Not in the notes folder, which may be shared.
    pub ai: ai_providers::Setup,
}

/// Where the app keeps what is its own.
pub fn private_folder(data: &Path) -> PathBuf {
    data.join("com.jamez243.mrkdwn")
}

impl Config {
    /// Reads our file. On the first start, the notes folder comes from Scratch.
    pub fn load(data: &Path) -> Config {
        let load = |p: PathBuf| serde_json::from_slice::<Config>(&fs::read(p).ok()?).ok();
        load(private_folder(data).join("config.json"))
            .or_else(|| load(data.join("com.scratch.app").join("config.json")))
            .unwrap_or_default()
    }

    pub fn save(&self, data: &Path) -> io::Result<()> {
        let folder = private_folder(data);
        fs::create_dir_all(&folder)?;
        write(&folder.join("config.json"), &serde_json::to_string_pretty(self)?, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> Store {
        let root = std::env::temp_dir().join(format!("mrkdwn-test-{}-{name}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        fs::create_dir_all(&root).unwrap();
        Store { root }
    }

    #[test]
    fn names_follow_titles() {
        let s = store("names");
        let id = s.create("", "Untitled").unwrap();
        assert_eq!(id, "Untitled");
        assert_eq!(s.create("", "Untitled").unwrap(), "Untitled-1");
        let id = s.save(&id, "# Untitled\n\n", "# Milk: eggs?\n\nx", false).unwrap();
        assert_eq!(id, "Milk- eggs-");
        assert!(!s.path("Untitled").exists());
        let id = s.save(&id, "# Milk: eggs?\n\nx", "# milk: eggs?\n\nx", false).unwrap();
        assert_eq!(id, "milk- eggs-");
        // A name that never matched the title stays.
        fs::write(s.path("README"), "# Hello\n").unwrap();
        assert_eq!(s.save("README", "# Hello\n", "# Hi\n", false).unwrap(), "README");
        assert_eq!(s.save("Untitled-1", "# Untitled\n", "# milk: eggs?\n", false).unwrap(), "milk- eggs--1");
        fs::remove_dir_all(s.root).unwrap();
    }

    #[test]
    fn lists_and_searches() {
        let s = store("list");
        for (id, text) in [("a", "# Alpha\n\n**bold** text"), ("sub/b", "Plain title\n\n- item one"), ("node_modules/x", "no"), (".mrkdwn/y", "no")] {
            fs::create_dir_all(s.path(id).parent().unwrap()).unwrap();
            fs::write(s.path(id), text).unwrap();
        }
        let ignored = Settings::default().ignored_patterns;
        let (mut notes, folders) = s.list(&ignored, &[]);
        notes.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(folders, ["sub"]);
        let got: Vec<_> = notes.iter().map(|n| (n.id.as_str(), n.title.as_str(), n.preview.as_str())).collect();
        assert_eq!(got, [("a", "Alpha", "bold text"), ("sub/b", "Plain title", "item one")]);
        assert_eq!(s.search(&notes, "ITEM").iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["sub/b"]);
        assert_eq!(s.move_note("a", "sub").unwrap(), "sub/a");
        s.move_folder("sub", "other").unwrap();
        assert!(s.path("other/a").exists());
        assert_eq!(s.duplicate("other/a").unwrap(), "other/Alpha (Copy)");
        fs::remove_dir_all(s.root).unwrap();
    }

    #[test]
    fn keeps_line_ends() {
        let s = store("crlf");
        fs::write(s.path("a"), "# a\r\nb\r\n").unwrap();
        let t = read(&s.path("a")).unwrap();
        assert_eq!((t.text.as_str(), t.crlf), ("# a\nb\n", true));
        s.save("a", &t.text, "# a\nc\n", t.crlf).unwrap();
        assert_eq!(fs::read(s.path("a")).unwrap(), b"# a\r\nc\r\n");
        fs::remove_dir_all(s.root).unwrap();
    }

    #[test]
    fn reads_scratch_settings_once_and_leaves_them() {
        let s = store("import");
        let old = r#"{"theme":{"mode":"dark","customLightColors":null},"editorFont":{"baseFontFamily":"serif"},"gitEnabled":true,"editorWidth":null,"pinnedNoteIds":["a"],"interfaceZoom":1.2}"#;
        fs::create_dir_all(s.root.join(".scratch")).unwrap();
        let path = s.root.join(".scratch/settings.json");
        fs::write(&path, old).unwrap();
        let mut got = s.settings();
        assert_eq!((got.theme.mode.as_str(), got.git_enabled, got.interface_zoom), ("dark", Some(true), 1.2));
        assert_eq!((got.editor_font.base_font_family.as_str(), got.editor_font.base_font_size), ("serif", 15.));
        got.copy_as_plain_text = true;
        s.save_settings(&got).unwrap();
        assert_eq!(s.settings(), got);
        assert_eq!(fs::read_to_string(&path).unwrap(), old);
        fs::remove_dir_all(s.root).unwrap();
    }

    #[test]
    fn names_are_safe() {
        assert_eq!(clean_name("a/b: c."), "a-b- c");
        assert_eq!(clean_name("con"), "con-");
        assert_eq!(clean_name("  "), "Untitled");
        assert_eq!(unescape_url("assets/my%20pic.png"), "assets/my pic.png");
        assert!(!expand("{date} {dayOrdinal}").contains('{'));
    }
}
