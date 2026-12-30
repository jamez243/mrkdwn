//! AI edits: which service, its settings, and the question.
use crate::{
    app::App,
    panels::{buttons, Pick},
    run::{self, service_name, TOOLS},
};
use ai_providers::{check_address, on_home_network, on_this_computer, Server, PROVIDERS};
use gpui::{prelude::*, *};
use gpui_component::{
    button::Button,
    h_flex,
    input::{Input, InputState},
    menu::{DropdownMenu, PopupMenuItem},
    v_flex, ActiveTheme, Sizable, WindowExt,
};
use gpui_kit_assets::IconName;
use std::{cell::Cell, time::Duration};

impl App {
    fn service(&self) -> String {
        let id = &self.config.ai.service;
        if id.is_empty() { TOOLS[0].0.into() } else { id.clone() }
    }

    /// Changes the AI settings and writes them down.
    fn change_ai(&mut self, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut ai_providers::Setup)) {
        f(&mut self.config.ai);
        if let Err(e) = self.config.save(&self.data) {
            self.complain("Could not save the settings", e, window, cx);
        }
        cx.notify();
    }

    pub fn set_model(&mut self, id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.change_ai(window, cx, |ai| ai.servers.entry(id).or_default().model = name);
    }

    fn set_address(&mut self, id: &str, address: String, window: &mut Window, cx: &mut Context<Self>) {
        self.change_ai(window, cx, |ai| ai.servers.entry(id.into()).or_default().address = address);
    }

    fn set_key(&mut self, id: &str, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.keys.set(id, key) {
            self.complain("Could not keep the key", e, window, cx);
        }
        cx.notify();
    }

    /// A button with the name of the service, which opens the list of them.
    fn service_button(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (now, app) = (self.service(), cx.entity());
        Button::new("service").small().outline().label(service_name(&now)).icon(IconName::ChevronsUpDown).dropdown_menu(move |menu, _, _| {
            let item = |id: &'static str| {
                let app = app.clone();
                PopupMenuItem::new(service_name(id)).checked(id == now).on_click(move |_, w, cx| app.update(cx, |t, cx| t.change_ai(w, cx, |ai| ai.service = id.into())))
            };
            let menu = TOOLS.iter().fold(menu.label("Tools on this computer"), |m, t| m.item(item(t.0)));
            PROVIDERS.iter().fold(menu.separator().label("Services and servers"), |m, p| m.item(item(p.id)))
        })
    }

    /// Where the note goes when this service is asked.
    fn whereto(&self, id: &str) -> String {
        if ai_providers::find(id).is_none() {
            return "The whole note is sent to this service through its own command line tool.".into();
        }
        let address = self.config.ai.server(id).address;
        let host = address.split("://").nth(1).and_then(|a| a.split('/').next()).unwrap_or("").to_string();
        match () {
            _ if host.is_empty() => "Set the address of the server first, in Settings, AI.".into(),
            _ if on_this_computer(&address) => format!("The note goes to {host}, a server on this computer."),
            _ if on_home_network(&address) => format!("The whole note is sent to {host}, on your network."),
            _ => format!("The whole note is sent to {host}."),
        }
    }

    /// The list of models: the server's own names, or one typed by hand.
    fn open_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.service();
        self.open_choices("Find a model, or type its full name", vec![], Some(id.clone()), window, cx);
        let (server, key) = (self.config.ai.server(&id), self.keys.get(&id));
        let ask = id.clone();
        self.work("Listing the models", window, cx, move || ai_providers::models(&ask, &server, &key).map(|m| m.join("\n")), move |t, list, _, cx| {
            let names = list.lines().map(|n| (n.to_string().into(), "".into(), Pick::Model { id: id.clone(), name: n.into() })).collect();
            t.fill_models(&id, names, cx);
        });
    }

    fn test_ai(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.service();
        let (server, key) = (self.config.ai.server(&id), self.keys.get(&id));
        let start = std::time::Instant::now();
        let job = move || ai_providers::ask(&id, &server, &key, "You are a connection test.", "Reply with the word OK.", Duration::from_secs(120));
        self.work("The AI test", window, cx, job, move |t, answer, w, cx| {
            let answer: String = answer.chars().take(60).collect();
            t.say(format!("It works. The model said “{answer}” after {:.1} seconds.", start.elapsed().as_secs_f32()), w, cx)
        });
    }

    pub fn ai_page(&self, body: Div, cx: &mut Context<Self>) -> Div {
        let id = self.service();
        let body = body.child(self.line("Service for AI edits", &self.whereto(&id), self.service_button(cx), cx));
        let Some(provider) = ai_providers::find(&id) else {
            let state = if run::installed(&id) { "Found on this computer. It uses its own sign-in." } else { "Not found on this computer. Install it, then sign in to it once." };
            return body.child(self.line("Command line tool", state, div(), cx));
        };
        let Server { address, model } = self.config.ai.server(&id);
        let moved = !provider.address.is_empty() && address != provider.address;
        let button = |name: &'static str, label: &str| Button::new(name).small().outline().label(label.to_string());
        let change_address = {
            let (id, address) = (id.clone(), address.clone());
            cx.listener(move |t, _, w, cx| {
                let id = id.clone();
                t.ask_text("Server address", &address, provider.hint, "Save", w, cx, move |t, typed, w, cx| match check_address(&typed) {
                    Ok(address) => t.set_address(&id, address, w, cx),
                    Err(e) => t.complain("Address not saved", e, w, cx),
                })
            })
        };
        let usual = { let id = id.clone(); cx.listener(move |t, _, w, cx| t.set_address(&id, String::new(), w, cx)) };
        let change_key = {
            let id = id.clone();
            cx.listener(move |t, _, w, cx| {
                let id = id.clone();
                t.ask_secret("API key", "Paste the key here", "Save", w, cx, move |t, key, w, cx| t.set_key(&id, &key, w, cx))
            })
        };
        let drop_key = { let id = id.clone(); cx.listener(move |t, _, w, cx| t.set_key(&id, "", w, cx)) };
        let has = self.keys.has(&id);
        let about_key = match (has, provider.needs_key) {
            _ if !cfg!(windows) => "Kept only until the app closes.",
            (true, _) => "Kept on this computer, encrypted for your Windows account. Not in the notes folder.",
            (false, true) => "This service needs one.",
            (false, false) => "Only if your server asks for one.",
        };
        body.child(self.line(
            "Server address",
            if address.is_empty() { provider.hint } else { &address },
            h_flex().gap_1().when(moved, |d| d.child(button("usual", "Usual one").on_click(usual))).child(button("address", "Change…").on_click(change_address)),
            cx,
        ))
        .child(self.line(
            "API key",
            about_key,
            h_flex().gap_1().when(has, |d| d.child(button("drop key", "Remove").on_click(drop_key))).child(button("key", if has { "Change…" } else { "Set…" }).on_click(change_key)),
            cx,
        ))
        .child(self.line(
            "Model",
            "",
            button("model", if model.is_empty() { "Choose…" } else { &model }).icon(IconName::ChevronsUpDown).on_click(cx.listener(|t, _, w, cx| t.open_models(w, cx))),
            cx,
        ))
        .child(self.line("Try it", "Sends one short line, not a note.", button("test", "Test").on_click(cx.listener(|t, _, w, cx| t.test_ai(w, cx))), cx))
    }

    pub fn ask_ai_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.is_none() {
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("What should change in this note?"));
        let app = cx.entity();
        let first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                input.focus_handle(cx).focus(window, cx);
            }
            let (button, about, model) = app.update(cx, |t, cx| {
                let id = t.service();
                (t.service_button(cx), t.whereto(&id), t.config.ai.server(&id).model)
            });
            let muted = cx.theme().muted_foreground;
            let service = h_flex().gap_2().child(button).child(div().text_sm().text_color(muted).child(model));
            let (app, input) = (app.clone(), input.clone());
            dialog
                .w(px(520.))
                .title("Edit note with AI")
                .child(v_flex().gap_3().child(Input::new(&input)).child(service).child(div().text_xs().text_color(muted).child(about)))
                .footer(buttons("Change note", false))
                .on_ok(move |_, window, cx| {
                    let text = input.read(cx).value().trim().to_string();
                    if text.is_empty() {
                        return false;
                    }
                    app.update(cx, |t, cx| t.ask_ai(text, window, cx));
                    true
                })
        });
    }

    fn ask_ai(&mut self, request: String, window: &mut Window, cx: &mut Context<Self>) {
        let (id, note) = (self.service(), self.text(cx));
        let (server, key) = (self.config.ai.server(&id), self.keys.get(&id));
        let place = self.open.as_ref().map(|o| o.place.clone());
        let before = note.clone();
        self.work(
            &format!("{} edit", service_name(&id)),
            window,
            cx,
            move || run::edit(&id, &server, &key, &note, &request),
            move |this, new, window, cx| {
                if this.open.as_ref().map(|o| &o.place) != place.as_ref() || this.text(cx) != before {
                    crate::clip::put(&new, None, &new).ok();
                    return this.say("The note changed meanwhile, so I left it alone. The answer is on the clipboard.", window, cx);
                }
                this.editor.update(cx, |e, cx| e.act(cx, |b| b.reload(&new)));
                this.say("Note changed. Ctrl+Z brings the old text back.", window, cx);
            },
        );
    }
}
