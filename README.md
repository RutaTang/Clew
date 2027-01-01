<div align="center">

<img src="assets/logo.png" alt="Clew logo" width="120">

# Clew: Integrated Understanding Environment

**Read any codebase easily and smoothly.**

While an IDE is where you write code,<br />
Clew is an Integrated Understanding Environment (IUE) where you understand it.

[![Version](https://img.shields.io/github/v/release/RutaTang/Clew?style=flat-square&label=version&color=4078f2)](https://github.com/RutaTang/Clew/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/RutaTang/Clew/total?style=flat-square&color=50a14f)](https://github.com/RutaTang/Clew/releases)
[![License](https://img.shields.io/badge/license-MIT-yellow?style=flat-square)](LICENSE)

**English** · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-Hant.md) · [Français](README.fr.md) · [한국어](README.ko.md) · [日本語](README.ja.md)

<a href="https://github.com/RutaTang/Clew/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-macos.dark.svg"><img alt="Download for macOS" src="assets/readme/download-macos.svg" height="48"></picture></a>
&nbsp;<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-windows.dark.svg"><img alt="Windows: Coming Soon" src="assets/readme/download-windows.svg" height="48"></picture>
&nbsp;<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-linux.dark.svg"><img alt="Linux: Coming Soon" src="assets/readme/download-linux.svg" height="48"></picture>

<br />

<img src="assets/readme/hero.png" alt="Clew with a Python file open. The caret is on the function total, and an explanation beside the code says what the function does and why it exists." width="1000" />

</div>

## What Clew does

As AI generates more code, keeping up with what it builds becomes increasingly difficult. Clew is designed to bridge this gap.

With architecture visualization, weak spot detection, import, call and project graphs, Fake Run, debugging, walkthroughs and more, Clew helps you understand any codebase, top-down, bottom-up or directly from the feature you care about.

<picture><source media="(max-width: 560px)" srcset="assets/readme/note.small.svg"><source media="(prefers-color-scheme: dark)" srcset="assets/readme/note.dark.svg"><img alt="Clew is not designed to be another editor or IDE, so we intentionally disable direct editing in Clew. Instead, the workflow is as follows: 1. Use your coding agent to write code. 2. Clew automatically detects any changes. 3. Use Clew to understand the codebase." src="assets/readme/note.svg"></picture>

## Showcases

### Overview

Overview helps you to know what a project does, why it exists, and how it works.

<img src="assets/readme/overview.gif" alt="Clew's Overview page for a small tea shop written in Python: What It Does, Why It Exists, How It Works, and the main flow from main to send. A press on checkout in the main flow opens its code, with its explanation beside it." width="1000" />

### Architecture

Architecture helps you to see what a project is made of, how its parts connect, and what is inside each one.

<img src="assets/readme/architecture.gif" alt="Clew's Architecture page for the same tea shop: its parts inside a dashed boundary with the key ones labelled, who uses them above, and how it works beside. Pressed, the teashop package lights up with its connections; a second press goes inside it, to its own files and the path an order takes through them." width="1000" />

### Roadmap

Roadmap helps you to read a project along a route AI plans for it: what to read first, which stops are key and why, how far you have read, and what to read next.

<img src="assets/readme/roadmap.gif" alt="Clew's Roadmap page for the same tea shop: its files as stops along a planned route in three named stages, those already read ticked, the key ones labelled, and a pin on the one to read next. Pressed, inventory.py says why it matters and lights up with the roads into and out of it; a second press goes inside it, to its own class and methods as stops along a route of their own." width="1000" />

### Weak Spots

Weak Spots helps you to find the code that needs attention first and why.

<img src="assets/readme/weak-spots.gif" alt="Clew's Weak Spots page for a tea shop with some careless code: six functions and tables, the weakest first, each with its reasons, such as 5 levels of nesting, 1 catch-all or no primary key. A press on the first, import_prices, opens its code, with its explanation beside it." width="1000" />

### Call Graph

Call Graph helps you to see which functions call which and why.

<img src="assets/readme/call-graph.gif" alt="Clew's Call Graph of the tea shop: 29 functions as dots, an arrow from each to what it calls. A press on checkout opens a panel beside the map: what it does, the two functions that call it and the five it calls, each with the reason for the call." width="1000" />

### Import Graph

Import Graph helps you to see which files depend on which and why.

<img src="assets/readme/import-graph.gif" alt="Clew's Import Graph of the tea shop: 11 files as dots, an arrow from each to what it imports. A press on pricing.py opens a panel beside the map: what it does, the three files that import it and the two it imports, each with the reason for the import." width="1000" />

### Fake Run

Fake Run helps you to see what a function does with your inputs without running it.

<img src="assets/readme/fake-run.gif" alt="A Fake Run of discounts in the tea shop: the sheet says in plain words what Ada ordered, and a press on Run opens the result under the code: the two discounts she earns and their amounts, the variables at the end, and what was assumed." width="1000" />

### Walkthrough

Walkthrough helps you to understand how something like a feature works through the code.

<img src="assets/readme/walkthrough.gif" alt="A Walkthrough of an order in the tea shop: six steps down the left, the code of each in the middle, and what it does under it. Two presses on Next Step go from the API to checkout, and on to where the tins are set aside." width="1000" />

### Ask Clew

Ask Clew helps you to resolve confusion and get answers about the code quickly and smoothly.

<img src="assets/readme/ask.gif" alt="Ask Clew over the tea shop's checkout: a press on a suggested question, what happens to the tins when a card is declined. Clew searches the code, reads two files and answers that they go back on the shelf; a press on a line it cites opens it." width="1000" />

### Jump Mode

Jump Mode helps you to navigate anywhere and use any feature in Clew with your keyboard.

<img src="assets/readme/jump.gif" alt="Jump Mode over the tea shop's pricing.py: ⌘J puts a short code on every button and row. Typing A keeps the codes that begin with it, and O after it opens checkout.py, the row marked AO." width="1000" />

### Speak Mode

Speak Mode helps you to navigate anywhere and use any feature in Clew with your voice.

<img src="assets/readme/speak.gif" alt="Speak Mode over the tea shop's pricing.py: ⇧⌘S, and Clew listens. “Open receipts” opens receipts.py; asked where the receipt's total comes from, Clew reads its answer aloud, and a press on Ask shows it written out, with the lines it cites." width="1000" />

## Supported Languages

<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/languages.dark.svg"><img alt="Rust, Python, Lean 4, Blood, Rattle, TypeScript, JavaScript, Dart, Java, Kotlin, Swift, C, C++, C#, Scala, Ruby, Erlang, Elixir, Haskell, Zig, Go, SQL, Dafny, Solidity, Lua, PHP, LaTeX, Typst" src="assets/readme/languages.svg" width="1000"></picture>

## Contributing

Clew is young, and we'd love your help with Clew. [Open an issue](https://github.com/RutaTang/Clew/issues) to report a bug or ask for a feature, or [send a pull request](https://github.com/RutaTang/Clew/pulls).

<a href="https://github.com/RutaTang/Clew/graphs/contributors"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/contributors.svg" alt="Clew's contributors"></a>

<a href="https://github.com/RutaTang/Clew/stargazers"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/star-history.dark.svg"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/star-history.svg" alt="Clew's GitHub stars over time" width="410"></picture></a>
<a href="https://github.com/RutaTang/Clew/releases"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/download-history.dark.svg"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/download-history.svg" alt="Clew's downloads over time" width="410"></picture></a>

## License

Clew is released under the [MIT License](LICENSE).
