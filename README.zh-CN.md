<div align="center">

<img src="assets/logo.png" alt="Clew 标志" width="120">

# Clew：集成理解环境

**任何代码库，都能轻松、流畅地读懂。**

IDE 是你写代码的地方，<br />
而 Clew 是你读懂代码的集成理解环境（Integrated Understanding Environment，IUE）。

[![版本](https://img.shields.io/github/v/release/RutaTang/Clew?style=flat-square&label=version&color=4078f2)](https://github.com/RutaTang/Clew/releases/latest)
[![下载量](https://img.shields.io/github/downloads/RutaTang/Clew/total?style=flat-square&color=50a14f)](https://github.com/RutaTang/Clew/releases)
[![许可证](https://img.shields.io/badge/license-MIT-yellow?style=flat-square)](LICENSE)

[English](README.md) · **简体中文** · [繁體中文](README.zh-Hant.md) · [Français](README.fr.md) · [한국어](README.ko.md) · [日本語](README.ja.md)

<a href="https://github.com/RutaTang/Clew/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-macos.zh-CN.dark.svg"><img alt="下载 macOS 版" src="assets/readme/download-macos.zh-CN.svg" height="48"></picture></a>
&nbsp;<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-windows.zh-CN.dark.svg"><img alt="Windows: 即将推出" src="assets/readme/download-windows.zh-CN.svg" height="48"></picture>
&nbsp;<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-linux.zh-CN.dark.svg"><img alt="Linux: 即将推出" src="assets/readme/download-linux.zh-CN.svg" height="48"></picture>

<br />

<img src="assets/readme/hero.png" alt="Clew 打开了一个 Python 文件，光标在函数 total 上，代码旁边的解释说明了这个函数做什么、为什么存在。" width="1000" />

</div>

## Clew 做什么

AI 生成的代码越来越多，要跟上它写出的东西也越来越难。Clew 就是为弥合这道差距而设计的。

架构可视化、薄弱点检测、导入图、调用图和项目图、模拟运行、调试、导览，还有更多功能：无论自上而下、自下而上，还是直接从你关心的功能入手，Clew 都能帮你读懂任何代码库。

<picture><source media="(max-width: 560px)" srcset="assets/readme/note.zh-CN.small.svg"><source media="(prefers-color-scheme: dark)" srcset="assets/readme/note.zh-CN.dark.svg"><img alt="Clew 并非设计为另一个编辑器或 IDE，因此我们有意禁用了在 Clew 中直接编辑的功能。工作流程如下： 1. 用你的编程智能体编写代码。 2. Clew 自动检测所有更改。 3. 用 Clew 理解代码库。" src="assets/readme/note.zh-CN.svg"></picture>

## 功能展示

### 概览

概览帮你了解一个项目做什么、为何存在，以及如何工作。

<img src="assets/readme/overview.gif" alt="一个用 Python 写的小茶店在 Clew 里的概览页：它做什么、它为何存在、它如何工作，以及从 main 到 send 的主流程。点击主流程里的 checkout，就会打开它的代码，旁边是它的解释。" width="1000" />

### 架构

架构帮你看清一个项目由什么组成、各部分如何相连，以及每个部分里面有什么。

<img src="assets/readme/architecture.gif" alt="同一个小茶店在 Clew 里的架构页：虚线框里是它的各个部分，重点的带着标签，上方是使用它们的一方，旁边说明它如何工作。点击 teashop 包，它和它的连接会亮起来；再点一次进入其中，看到它自己的文件，以及一笔订单经过它们的路径。" width="1000" />

### 路线图

路线图帮你沿着 AI 为项目规划的路线来读它：先读什么、哪些站点是重点以及为什么、你读到了哪里，以及接下来该读什么。

<img src="assets/readme/roadmap.gif" alt="同一个小茶店在 Clew 里的路线图页：它的文件沿着一条分成三个命名阶段的规划路线排成站点，已读的几个打了勾，重点的带着标签，接下来要读的那个带着图钉。点击 inventory.py，会说明它为何重要，它和进出它的道路会亮起来；再点一次进入其中，看到它自己的类和方法沿着各自的路线各成一站。" width="1000" />

### 薄弱点

薄弱点帮你找到最需要先关注的代码，以及原因。

<img src="assets/readme/weak-spots.gif" alt="一个代码写得有些粗心的小茶店在 Clew 里的薄弱点页：六个函数和数据表，最薄弱的排在最前，每一个都列出原因，例如嵌套五层、捕获所有异常、没有主键。点击第一个 import_prices，就会打开它的代码，旁边是它的解释。" width="1000" />

### 调用图

调用图帮你看清哪些函数调用了哪些函数，以及为什么。

<img src="assets/readme/call-graph.gif" alt="小茶店在 Clew 里的调用图：29 个函数画成圆点，箭头从每个函数指向它调用的函数。点击 checkout，地图旁会打开一个面板：它做什么、哪两个函数调用它、它又调用哪五个函数，每次调用都写明原因。" width="1000" />

### 导入图

导入图帮你看清哪些文件依赖哪些文件，以及为什么。

<img src="assets/readme/import-graph.gif" alt="小茶店在 Clew 里的导入图：11 个文件画成圆点，箭头从每个文件指向它导入的文件。点击 pricing.py，地图旁会打开一个面板：它做什么、哪三个文件导入它、它又导入哪两个文件，每次导入都写明原因。" width="1000" />

### 模拟运行

模拟运行帮你看清一个函数拿到你给的输入会做什么，而无需真正运行它。

<img src="assets/readme/fake-run.gif" alt="对小茶店的 discounts 做模拟运行：在表单里用普通的话写下 Ada 订了什么，点击“运行”，代码下方给出结果：她享有的两项折扣及金额、结束时的变量，以及所作的假设。" width="1000" />

### 导览

导览帮你沿着代码理解一项功能之类的东西是如何工作的。

<img src="assets/readme/walkthrough.gif" alt="小茶店里一笔订单的导览：左侧列出六个步骤，中间是每一步的代码，下方说明它做了什么。点击两次“下一步”，从 API 走到结账，再到预留茶罐的地方。" width="1000" />

### 向 Clew 提问

向 Clew 提问，帮你又快又顺畅地解开困惑，得到关于代码的答案。

<img src="assets/readme/ask.gif" alt="在小茶店的结账代码旁向 Clew 提问：点击一个建议的问题，刷卡被拒时茶罐会怎样。Clew 搜索代码、读取两个文件，回答说它们会放回货架；点击它引用的一行，就会打开那一行。" width="1000" />

### 跳转模式

跳转模式帮你用键盘到达 Clew 里的任何地方，使用它的任何功能。

<img src="assets/readme/jump.gif" alt="在小茶店的 pricing.py 上使用跳转模式：按下 ⌘J，每个按钮和每一行上都出现一个短代码。输入 A，只留下以它开头的代码；再输入 O，就打开了标着 AO 的那一行，checkout.py。" width="1000" />

### 语音模式

语音模式帮你用语音到达 Clew 里的任何地方，使用它的任何功能。

<img src="assets/readme/speak.gif" alt="在小茶店的 pricing.py 上使用语音模式：按下 ⇧⌘S，Clew 开始聆听。说“open receipts”，就打开了 receipts.py；问收据上的总额从哪里来，Clew 把答案念出来，点击“提问”就能看到写下来的答案和它引用的代码行。" width="1000" />

## 支持的语言

<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/languages.dark.svg"><img alt="Rust、Python、Lean 4、Blood、Rattle、TypeScript、JavaScript、Dart、Java、Kotlin、Swift、C、C++、C#、Scala、Ruby、Erlang、Elixir、Haskell、Zig、Go、SQL、Dafny、Solidity、Lua、PHP、LaTeX、Typst" src="assets/readme/languages.svg" width="1000"></picture>

## 参与贡献

Clew 还很年轻，我们非常期待你的帮助。[提一个 issue](https://github.com/RutaTang/Clew/issues) 来报告问题或提出需求，或者[发一个 pull request](https://github.com/RutaTang/Clew/pulls)。

<a href="https://github.com/RutaTang/Clew/graphs/contributors"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/contributors.svg" alt="Clew 的贡献者"></a>

<a href="https://github.com/RutaTang/Clew/stargazers"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/star-history.dark.svg"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/star-history.svg" alt="Clew 的 GitHub 星标历史" width="410"></picture></a>
<a href="https://github.com/RutaTang/Clew/releases"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/download-history.dark.svg"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/download-history.svg" alt="Clew 的下载历史" width="410"></picture></a>

## 许可证

Clew 以 [MIT 许可证](LICENSE) 发布。
