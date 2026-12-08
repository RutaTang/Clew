<div align="center">

<img src="assets/logo.png" alt="Clew 标志" width="120">

# Clew：集成理解环境

**任何代码库，都能轻松、流畅地读懂。**

IDE 是你写代码的地方，Clew 是你读懂代码的地方。<br />
打开一个文件夹，从整个项目一路读到某一行，解释就在代码旁边。

[![最新版本](https://img.shields.io/github/v/release/RutaTang/Clew?style=flat-square&color=4078f2)](https://github.com/RutaTang/Clew/releases/latest)
[![下载量](https://img.shields.io/github/downloads/RutaTang/Clew/total?style=flat-square&color=50a14f)](https://github.com/RutaTang/Clew/releases)
![macOS 和 Linux](https://img.shields.io/badge/macOS%20%7C%20Linux-000?style=flat-square)

<sub>[English](README.md) · **简体中文**</sub>

<a href="https://github.com/RutaTang/Clew/releases/latest"><img alt="下载 macOS 版" src="https://img.shields.io/badge/Download%20for%20macOS-4078F2?style=for-the-badge&logo=apple&logoColor=white" height="40"></a> <a href="https://github.com/RutaTang/Clew/releases/latest"><img alt="下载 Linux 版" src="https://img.shields.io/badge/Download%20for%20Linux-57606A?style=for-the-badge&logo=linux&logoColor=white" height="40"></a>

<br />

<img src="assets/readme/hero.png" alt="Clew 打开了一个 Python 文件，光标在函数 total 上，代码旁边的解释说明了这个函数做什么、为什么存在。" width="1000" />

<sub>Clew 里的一个函数：它做什么、为什么这样写，就写在代码旁边。</sub>

</div>

## Clew 做什么

读代码的时间远多于写代码，可编辑器是为写而造的。Clew 为读而造：它是一个 **IUE**，即*集成理解环境*（Integrated Understanding Environment）。

打开任意文件夹，Clew 会告诉你项目是怎么组成的，在代码旁边解释每个文件和函数，并让你顺着一次调用、一个值或一次改动一直读下去。IDE 给读者的东西这里也都有：语言服务器、搜索、运行、调试和 git 历史。

## 开始使用

1. **下载** [最新版本](https://github.com/RutaTang/Clew/releases/latest)：macOS（Apple 芯片）下载 `.dmg`，Linux（x86-64）下载 `.tar.gz`。
2. **打开一个文件夹**，里面是你想读的代码；再在 **设置 → 语言模型** 中填入你的模型密钥。
3. **跟着教程走一遍**：按 **⌘⇧U**（Linux 上是 Ctrl+Shift+U），Clew 会在一个小示例项目上带你熟悉它。

Clew 用你自己的密钥：Anthropic、OpenAI、DeepSeek，或任何兼容 OpenAI 的接口。各种图、搜索、运行和调试不需要密钥。

<sub>在 Linux 上，Clew 需要 ALSA（`libasound2`）以及 X11 或 Wayland 桌面。把压缩包解压到任意位置后运行 `clew`，`clew-server` 和 `clew-speak` 要和它放在一起。</sub>

## 读代码是什么样子

读代码是自上而下的。下面每一步，离上一步都只有一次按键。

### 先看整个项目

<img src="assets/readme/overview.gif" alt="Clew 里关于整个项目的几个页面，依次是概览、架构、调用图和代码统计。" width="1000" />

打开文件之前，先看项目做什么、各部分如何配合：概览、架构、调用图、导入图、类型图、代码统计和术语表。

### 一次只跟一条线

<img src="assets/readme/follow.gif" alt="用三种方式跟着一个函数读：谁调用它，它的一个值流向哪里，以及它的代码在项目历史中怎样改变。" width="1000" />

选一个函数，顺着它读：谁调用它，一个值从哪里来、到哪里去，以及代码是怎样一次次提交变成现在这样的（时间旅行）。

### 运行它，或者模拟运行

<img src="assets/readme/run.gif" alt="代码下方是程序的输出，接着是停在断点上的调试器，带着调用栈和变量。" width="1000" />

像在 IDE 里一样运行、打断点调试。对于没法启动的代码，**模拟运行**会一步步走过它，而不真的运行任何东西。

### 就地提问

<img src="assets/readme/ask.gif" alt="提问卡片：一个关于当前文件的问题，以及一个指向所依据的文件和行的回答。" width="1000" />

可以问光标所在的那一行，也可以问整个项目。回答会指向它依据的文件和行。提问可以使用你的 MCP 服务器，Claude Agent、Codex、Gemini CLI 这样的智能体也可以在同一个面板里工作。

### 说出来

<img src="assets/readme/voice.gif" alt="Clew 正在听，按语音打开了一个文件，并把回答读出来。" width="1000" />

说“Hey, Clew，打开 receipts”，文件就打开。开口提问，听它回答。语音的识别和朗读都在你的电脑上完成。

### 只用键盘

<img src="assets/readme/jump.gif" alt="跳转模式：每个按钮和每一行上都有一个由字母组成的短代码，输入其中一个代码就按下了它。" width="1000" />

**⌘J** 会给屏幕上每个能按的东西标上一个短代码。输入代码，就等于按下它。

## Clew 如何工作

1. **你打开一个文件夹**，在本机，或通过 SSH 在另一台机器上。
2. **Clew 读它。** tree-sitter 和语言服务器找出文件、符号、调用和导入。
3. **你的模型解释它。** 一遍下来，每个文件夹、文件和函数都有一段解释。解释会保存下来，代码变了就重新写。
4. **你来读**，从整个项目到某一行，解释就在代码旁边。

索引、各种图和语音都在你的电脑上运行。你的代码只会发给你选定的模型，用于解释、回答和语义搜索。

## 能读哪些语言

完整支持 Rust、Python、TypeScript 和 JavaScript、Go、Dart、Java、Kotlin、Scala、C、C++、C#、PHP、Ruby、Erlang、Elixir、Haskell 和 Zig；Lean 4 和 SQL 支持大部分功能；其他语言有语法高亮。详见[语言支持](docs/languages.zh-CN.md)。

Clew 的界面有 English、简体中文、Français、한국어 和 日本語。

## 还有这些

- **插件。** 向你的智能体要一个 Clew 没有的命令、图或检查。它来写插件，Clew 在沙箱里运行它。见[插件](docs/plugins.zh-CN.md)。
- **给其他智能体用的 Clew。** `clew-server mcp` 把项目的搜索、大纲、历史和解释交给 Claude Code 这样的智能体。见 [MCP 与 ACP](docs/mcp-acp.zh-CN.md)。
- **项目图。** 数据库结构、路由、组件树等等，都从代码里读出来。见[项目图](docs/project-graphs.zh-CN.md)。
- **经过证明的规则。** Clew 的安全所依赖的规则用 Lean 4 证明过，而不只是测试过。见[形式化验证](docs/verification.zh-CN.md)。

## 文档

- [键盘操作](docs/keyboard.zh-CN.md)：命令面板、快捷键和跳转模式。
- [语音](docs/voice.zh-CN.md)：可以说什么，以及负责听和说的模型。
- [MCP 与 ACP](docs/mcp-acp.zh-CN.md)：提问里的 MCP 服务器、ACP 智能体，以及把 Clew 用作 MCP 服务器。
- [语言支持](docs/languages.zh-CN.md)：每种语言支持什么，以及如何设置。
- [项目图](docs/project-graphs.zh-CN.md)：Clew 从项目文件里读出的图。
- [插件](docs/plugins.zh-CN.md)：怎样要一个插件，以及插件能做什么。
- [形式化验证](docs/verification.zh-CN.md)：证明了什么，以及证明如何与代码对应。

## 参与贡献

Clew 还很年轻，每一个 issue、想法和 pull request 都有帮助。[提一个 issue](https://github.com/RutaTang/Clew/issues) 来报告问题或提出需求，或者[发一个 pull request](https://github.com/RutaTang/Clew/pulls)。
