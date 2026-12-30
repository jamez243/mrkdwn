#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Mrkdwn: a notes app for plain Markdown files.
mod ai;
mod app;
mod clip;
mod code;
mod editor;
mod keys;
mod layout;
mod look;
mod panels;
mod pictures;
mod run;
mod settings_page;
mod sidebar;
mod themes;

use gpui::*;
use mrkdwn_core::store::Config;
use std::{borrow::Cow, fs, path::PathBuf};

/// The app's own icon beside the icons of the toolkit.
struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match path {
            "icon.svg" => Ok(Some(Cow::Borrowed(include_bytes!("../assets/icon.svg")))),
            _ => gpui_kit_assets::AllAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit_assets::AllAssets.list(path)
    }
}

fn main() {
    // MRKDWN_DATA keeps tests away from the real settings.
    let data = std::env::var_os("MRKDWN_DATA").map(PathBuf::from).or_else(dirs::config_dir).unwrap_or_default();
    let own = data.join("com.jamez243.mrkdwn");
    fs::create_dir_all(&own).ok();
    let file = std::env::args_os().nth(1).map(PathBuf::from).map(|p| std::path::absolute(&p).unwrap_or(p));

    // One window only: a second start hands its file to the first and ends.
    let lock = fs::File::create(own.join("lock"));
    if lock.as_ref().is_ok_and(|l| matches!(l.try_lock(), Err(fs::TryLockError::WouldBlock))) {
        let inbox = own.join("inbox");
        fs::create_dir_all(&inbox).ok();
        let ask = file.map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        fs::write(inbox.join(std::process::id().to_string()), ask).ok();
        return;
    }

    gpui_platform::application().with_assets(Assets).run(move |cx| {
        gpui_component::init(cx);
        cx.bind_keys(app::keys());
        cx.bind_keys(editor::keys());
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let config = Config::load(&data);
        let bounds = match config.window {
            Some([x, y, w, h]) if w >= 400. && h >= 300. => Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
            _ => Bounds::centered(None, size(px(1080.), px(760.)), cx),
        };
        // A window saved on a screen that is gone would open out of sight.
        let seen = cx.displays().iter().any(|d| d.bounds().intersects(&bounds));
        let bounds = if seen { bounds } else { Bounds::centered(None, bounds.size, cx) };
        let options = WindowOptions {
            window_bounds: Some(if config.maximized { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }),
            window_min_size: Some(size(px(480.), px(320.))),
            app_id: Some("mrkdwn".into()),
            ..gpui_component::TitleBar::window_options()
        };
        let opened = cx.open_window(options, move |window, cx| {
            let app = cx.new(|cx| app::App::new(data, file, window, cx));
            cx.new(|cx| gpui_component::Root::new(app, window, cx))
        });
        cx.spawn(async move |cx| {
            if let Err(e) = opened.await {
                eprintln!("Could not open the window: {e:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
    drop(lock);
}
