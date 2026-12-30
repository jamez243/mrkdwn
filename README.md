# Mrkdwn

[![Release](https://img.shields.io/github/v/release/jamez243/mrkdwn)](https://github.com/jamez243/mrkdwn/releases/latest)
[![License: MIT](https://img.shields.io/github/license/jamez243/mrkdwn)](LICENSE)

<img src="assets/icon.png" alt="Mrkdwn icon" width="112">

A small notes app for plain Markdown files, written in Rust from the core to the window. It has no web view.

Mrkdwn is modelled on [Scratch](https://github.com/erictli/scratch) by Eric Li (MIT license). It shares no code with it: the editor, the window and the file handling are new.

![A note with tasks and a table, in the Charcoal theme](docs/notes.png)

## Download

Get the Windows installer from the [latest release](https://github.com/jamez243/mrkdwn/releases/latest). It installs for your account only. It is not signed, so Windows may warn you: press **More info**, then **Run anyway**.

## What it does

- Shows formatting as you type. The symbols appear only while the caret is on them.
- Keeps notes as `.md` files in a folder of your choice.
- **Copies without Markdown symbols** if you turn that on in Settings, Editor. Apps that take formatted text, such as Word, still get headings, bold and lists.
- Tables, task lists, coloured code, pictures, formulas (`$$`) and Mermaid diagrams.
- Links between notes with `[[`, blocks with `/`, commands with Ctrl+P.
- Folders, pins, search, find and replace, Markdown source, focus mode.
- 16 color themes, light and dark, in Settings, Editor. Ctrl+P and "theme" finds them too.
- Git: commit and sync the notes folder.
- AI edits (Ctrl+J). Pick the service in Settings, AI: OpenAI, Claude, Gemini, OpenRouter, Groq, Together AI, Azure OpenAI, Unsloth Studio, Ollama, LM Studio, or any server with an OpenAI compatible address. Claude Code, Codex and OpenCode work through their own command line tools. The service gets the text of the note and your request, and does not touch your files. Ctrl+Z undoes the change.
- Any installed font for text and for code, in three weights.

| Formulas, diagrams and code | Themes |
| :---: | :---: |
| ![A formula, a diagram and code, in the Linen theme](docs/formulas.png) | ![The theme picker in Settings](docs/themes.png) |

## Good to know

- On its first start it reads the notes folder and settings of Scratch. It never writes to them.
- A note's file name follows its title only if it did so before.
- If another program changes a note while you type in it, Mrkdwn saves your text and keeps the other version beside it.
- API keys stay on your computer, encrypted for your Windows account, and never in the notes folder. The app tells you where a note goes before you send it. Plain `http://` works only for your own computer and home network.
- It does not update itself.
- It does not load pictures from the web.
- Printing and PDF go through your browser.
- Text runs from left to right only.

## The parts

- `core`: notes, files and the text model.
- `ai`: talks to the AI services. It has no window code, so other apps can use it.
- `src`: the window.

## Build

```
cargo test --workspace
cargo build --release
```

On Windows this needs Rust and the Visual Studio C++ build tools. `makensis installer.nsi` makes the installer. On Linux it needs a Vulkan driver and the X11 libraries; the app is meant for Windows and only tested lightly on Linux.
