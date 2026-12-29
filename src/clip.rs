//! Clipboard with plain text and formatted text side by side.
use std::sync::Mutex;

/// The last text this app copied, and the Markdown behind it. A paste back
/// into a note then keeps its formatting.
static LAST: Mutex<Option<(String, String)>> = Mutex::new(None);

pub fn put(text: &str, html: Option<&str>, markdown: &str) -> Result<(), arboard::Error> {
    // Some Windows programs show one long line without the full line end.
    let text = &if cfg!(windows) { text.replace('\n', "\r\n") } else { text.to_string() };
    let mut board = arboard::Clipboard::new()?;
    match html {
        Some(html) => board.set_html(html, Some(text))?,
        None => board.set_text(text)?,
    }
    #[cfg(target_os = "linux")]
    keep(board);
    *LAST.lock().unwrap() = Some((text.to_string(), markdown.to_string()));
    Ok(())
}

/// On Linux the clipboard is empty once its owner is gone.
#[cfg(target_os = "linux")]
fn keep(board: arboard::Clipboard) {
    static BOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);
    *BOARD.lock().unwrap() = Some(board);
}

/// Clipboard text as Markdown, or as it is when `plain`.
pub fn get(plain: bool) -> Option<String> {
    let mut board = arboard::Clipboard::new().ok()?;
    let text = board.get_text().ok().filter(|t| !t.is_empty());
    if plain {
        return text;
    }
    let same = |a: &str, b: &str| a.replace("\r\n", "\n") == b.replace("\r\n", "\n");
    if let (Some(text), Some((copied, markdown))) = (&text, &*LAST.lock().unwrap())
        && same(text, copied)
    {
        return Some(markdown.clone());
    }
    if let Ok(html) = board.get().html()
        && let Some(markdown) = from_html(&html)
    {
        return Some(markdown);
    }
    text
}

/// Markdown for copied web or Word text, if it holds any formatting.
pub fn from_html(html: &str) -> Option<String> {
    let low = html.to_lowercase();
    let tags = ["<h1", "<h2", "<h3", "<h4", "<ul", "<ol", "<table", "<strong", "<b>", "<b ", "<em", "<i>", "<a ", "<pre", "<blockquote"];
    if low.contains("vscode") || low.contains("monospace") && !low.contains("<pre") || !tags.iter().any(|t| low.contains(t)) {
        return None;
    }
    let options = htmd::options::Options {
        bullet_list_marker: htmd::options::BulletListMarker::Dash,
        ul_bullet_spacing: 1,
        ol_number_spacing: 1,
        ..Default::default()
    };
    let converter = htmd::HtmlToMarkdown::builder().options(options).skip_tags(vec!["script", "style", "head", "title"]).build();
    let text = converter.convert(html).ok()?.trim().to_string();
    (!text.is_empty()).then_some(text)
}
