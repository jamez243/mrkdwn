# Mrkdwn

<img src="assets/icon.png" alt="Mrkdwn icon" width="112">

A small notes app for plain Markdown files, written in Rust from the core to the window. It has no web view.

Mrkdwn is modelled on [Scratch](https://github.com/erictli/scratch) by Eric Li (MIT license). It shares no code with it: the editor, the window and the file handling are new.

## What it does

- Shows formatting as you type. The symbols appear only while the caret is on them.
- Keeps notes as `.md` files in a folder of your choice.
- **Copies without Markdown symbols** if you turn that on in Settings, Editor. Apps that take formatted text, such as Word, still get headings, bold and lists.
- Tables, task lists, coloured code, pictures, formulas (`$$`) and Mermaid diagrams.
- Links between notes with `[[`, blocks with `/`, commands with Ctrl+P.
- Folders, pins, search, find and replace, Markdown source, focus mode.
- 16 color themes, light and dark, in Settings, Editor. Ctrl+P and "theme" finds them too.
- Git: commit and sync the notes folder.
- AI edits through the command line tools of Claude, Codex, OpenCode or Ollama. The tool gets the text of the note and does not touch your files. Ctrl+Z undoes the change.

## Good to know

- On its first start it reads the notes folder and settings of Scratch. It never writes to them.
- A note's file name follows its title only if it did so before.
- If another program changes a note while you type in it, Mrkdwn saves your text and keeps the other version beside it.
- It does not update itself.
- It does not load pictures from the web.
- Printing and PDF go through your browser.
- Text runs from left to right only.

## Build

```
cargo test --workspace
cargo build --release
```

On Windows this needs Rust and the Visual Studio C++ build tools. `makensis installer.nsi` makes the installer. On Linux it needs a Vulkan driver and the X11 libraries; the app is meant for Windows and only tested lightly on Linux.
