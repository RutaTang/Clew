<div align="center">

<img src="assets/logo.png" width="96" alt="Clew" />

# Clew

**Read any codebase like the person who wrote it.**

[![Release](https://img.shields.io/github/v/release/RutaTang/Clew?style=flat-square&color=4078f2)](https://github.com/RutaTang/Clew/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/RutaTang/Clew/total?style=flat-square&color=50a14f)](https://github.com/RutaTang/Clew/releases)
![macOS · Linux](https://img.shields.io/badge/macOS%20·%20Linux-000?style=flat-square)

**English** · [简体中文](README.zh-CN.md)

<img src="assets/readme/hero.png" width="900" alt="Clew showing a function's code, with its explanation in the margin beside it" />

Your IDE is where you write code.<br>
Clew is an **IUE**, an *Integrated Understanding Environment*, where you understand it.

</div>

## Highlights

- **Essential Features Given by IDEs**

  All essential features provided by IDEs are also given by Clew, such as language servers, tree-sitter, debug, and more.

  ![Essential Features Given by IDEs](assets/readme/ide.gif)

- **Understand Code Comprehensively**

  Clew provides features, such as *a project overview with guided walkthroughs, codebase statistics,* *call graph, type graph, project graph, glossary, and more, to help you* *comprehensively understand any codebase.*

  ![Understand Code Comprehensively](assets/readme/comprehensive.gif)

- **Understand Code in Detail**

  Clew provides features, such as *walkthrough,* *call hierarchy, semantic search,* *debug, run, fake debug, fake run, code explanation, time travel, and more, to* *help you comprehensively understand any codebase.*

  ![Understand Code in Detail](assets/readme/detail.gif)

- **AI Onside**

  Clew has a built-in AI agent with MCP and ACP supported.

  ![AI Onside](assets/readme/ai.gif)

- **Voice Mode**

  With voice mode, you can use Clew without using mouse or keyboard, in which you speak to Clew and the AI agent inside will operate Clew for you and also answer you in voice.

  ![Voice Mode](assets/readme/voice.gif)

- **Jump Mode**

  With jump mode, you can goes anywhere and use any features with only keyboard.

  ![Jump Mode](assets/readme/jump-mode.gif)

## Get started

1. **Download** the [latest release](https://github.com/RutaTang/Clew/releases/latest): the `.dmg` for macOS (Apple silicon) or the `.tar.gz` for Linux (x86-64).
2. **Open a folder** with the code you want to read, and add your model's key in **Settings → Language model**.
3. **Take the tour**: **⌘⇧U** (Ctrl+Shift+U on Linux) walks you through Clew on a small sample project.

<sub>On Linux, Clew needs ALSA (`libasound2`) and an X11 or Wayland desktop. Unpack the archive anywhere and run `clew`, keeping `clew-server` and `clew-speak` beside it.</sub>

## Learn more

[Keyboard](docs/keyboard.md) · [Voice](docs/voice.md) · [MCP and ACP](docs/mcp-acp.md) · [Language support](docs/languages.md) · [Project graphs](docs/project-graphs.md) · [Formal verification](docs/verification.md)

## Contributing

Clew is young, and every issue, idea and pull request helps: [open one](https://github.com/RutaTang/Clew/issues).
