<div align="center">

<img src="assets/logo.png" alt="Clew logo" width="120">

# Clew: Integrated Understanding Environment

**Read any codebase, easy and smooth.**

Your IDE is where you write code. Clew is where you understand it.<br />
Open a folder and read it from the whole project down to one line, with the explanation beside the code.

[![Latest release](https://img.shields.io/github/v/release/RutaTang/Clew?style=flat-square&color=4078f2)](https://github.com/RutaTang/Clew/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/RutaTang/Clew/total?style=flat-square&color=50a14f)](https://github.com/RutaTang/Clew/releases)
![macOS and Linux](https://img.shields.io/badge/macOS%20%7C%20Linux-000?style=flat-square)

<sub>**English** · [简体中文](README.zh-CN.md)</sub>

<a href="https://github.com/RutaTang/Clew/releases/latest"><img alt="Download for macOS" src="https://img.shields.io/badge/Download%20for%20macOS-4078F2?style=for-the-badge&logo=apple&logoColor=white" height="40"></a> <a href="https://github.com/RutaTang/Clew/releases/latest"><img alt="Download for Linux" src="https://img.shields.io/badge/Download%20for%20Linux-57606A?style=for-the-badge&logo=linux&logoColor=white" height="40"></a>

<br />

<img src="assets/readme/hero.png" alt="Clew with a Python file open. The caret is on the function total, and an explanation beside the code says what the function does and why it exists." width="1000" />

<sub>A function in Clew, with what it does and why written beside it.</sub>

</div>

## What Clew does

You read code far more than you write it, yet editors are built for writing. Clew is built for reading. It is an **IUE**, an *Integrated Understanding Environment*.

Open any folder. Clew shows how the project fits together, explains each file and function next to its code, and lets you follow a call, a value or a change as far as you want. What an IDE gives a reader is here too: language servers, search, run, debug and git history.

## Get started

1. **Download** the [latest release](https://github.com/RutaTang/Clew/releases/latest): the `.dmg` for macOS (Apple silicon) or the `.tar.gz` for Linux (x86-64).
2. **Open a folder** with the code you want to read, and add your model's key in **Settings → Language Model**.
3. **Take the tour**: **⌘⇧U** (Ctrl+Shift+U on Linux) walks you through Clew on a small sample project.

Clew uses your own key: Anthropic, OpenAI, DeepSeek, or any OpenAI-compatible endpoint. The graphs, search, run and debug work without one.

<sub>On Linux, Clew needs ALSA (`libasound2`) and an X11 or Wayland desktop. Unpack the archive anywhere and run `clew`, keeping `clew-server` and `clew-speak` beside it.</sub>

## What reading looks like

A read goes from the top down. Each step below is one press away from the last.

### The whole project first

<img src="assets/readme/overview.gif" alt="Clew's pages for a whole project, one after another: Overview, Architecture, Call Graph and Code Statistics." width="1000" />

See what the project does and how its parts fit before you open a file: Overview, Architecture, Call Graph, Import Graph, Type Graph, Code Statistics and a Glossary.

### One thread at a time

<img src="assets/readme/follow.gif" alt="One function followed three ways: who calls it, where one of its values goes, and how its code changed in the project's history." width="1000" />

Pick a function and follow it: who calls it, where a value comes from and where it goes, and how the code got this way, commit by commit, with Time Travel.

### Run it, or fake the run

<img src="assets/readme/run.gif" alt="A program's output under its code, then the debugger stopped at a breakpoint with the call stack and the variables." width="1000" />

Run and debug with breakpoints, as in an IDE. For code you cannot start, **Fake Run** walks it step by step without running anything.

### Ask where you are

<img src="assets/readme/ask.gif" alt="The Ask card: a question about the open file, and an answer that points at the files and lines it came from." width="1000" />

Ask about the line under the caret or the whole project. Answers point at the files and lines they came from. Ask can use your MCP servers, and agents such as Claude Agent, Codex and Gemini CLI can sit in the same panel.

### Say it

<img src="assets/readme/voice.gif" alt="Clew listening, opening a file it was asked for by voice, and reading an answer aloud." width="1000" />

Say "Hey, Clew, open receipts" and the file opens. Ask a question aloud and hear the answer. Speech is heard and spoken on your computer.

### Keys only

<img src="assets/readme/jump.gif" alt="Jump Mode: a short code of letters on every button and row, and one of them pressed by typing its code." width="1000" />

**⌘J** puts a short code on everything you can press. Type the code and it is pressed.

## How Clew works

1. **You open a folder**, on this computer or on another over SSH.
2. **Clew reads it.** tree-sitter and language servers find the files, symbols, calls and imports.
3. **Your model explains it.** One pass writes an explanation for each folder, file and function. They are kept, and written again when the code changes.
4. **You read**, from the whole project down to one line, with the explanation beside the code.

Indexing, the graphs and voice run on your computer. Your code goes only to the models you chose, for explanations, answers and semantic search.

## What you can read

Rust, Python, TypeScript and JavaScript, Go, Dart, Java, Kotlin, Scala, C, C++, C#, PHP, Ruby, Erlang, Elixir, Haskell and Zig are fully supported. Lean 4 and SQL get most features, and other languages get syntax highlighting. See [language support](docs/languages.md).

Clew's window comes in English, 简体中文, Français, 한국어 and 日本語.

## Also in the box

- **Plugins.** Ask your agent for a command, a graph or a check Clew does not have. It writes the plugin, and Clew runs it in a sandbox. See [Plugins](docs/plugins.md).
- **Clew for other agents.** `clew-server mcp` gives an agent such as Claude Code the project's search, outline, history and explanations. See [MCP and ACP](docs/mcp-acp.md).
- **Project graphs.** Database schemas, routes, component trees and more, read from the code. See [Project graphs](docs/project-graphs.md).
- **Proved rules.** The rules Clew's safety rests on are proved in Lean 4, not only tested. See [Formal verification](docs/verification.md).

## Documentation

- [Keyboard](docs/keyboard.md): the palette, shortcuts and Jump Mode.
- [Voice](docs/voice.md): what you can say, and the models that hear and speak.
- [MCP and ACP](docs/mcp-acp.md): MCP servers in Ask, ACP agents, and Clew as an MCP server.
- [Language support](docs/languages.md): what each language gets, and how to set it up.
- [Project graphs](docs/project-graphs.md): the graphs Clew reads from a project's files.
- [Plugins](docs/plugins.md): asking for one, and what a plugin can do.
- [Formal verification](docs/verification.md): what is proved, and how the proofs are tied to the code.

## Contributing

Clew is young, and every issue, idea and pull request helps. [Open an issue](https://github.com/RutaTang/Clew/issues) to report a bug or ask for a feature, or [send a pull request](https://github.com/RutaTang/Clew/pulls).
