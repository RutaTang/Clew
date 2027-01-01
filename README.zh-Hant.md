<div align="center">

<img src="assets/logo.png" alt="Clew 標誌" width="120">

# Clew：整合理解環境

**任何程式碼庫，都能輕鬆、流暢地讀懂。**

IDE 是你寫程式碼的地方，<br />
而 Clew 是你讀懂程式碼的整合理解環境（Integrated Understanding Environment，IUE）。

[![版本](https://img.shields.io/github/v/release/RutaTang/Clew?style=flat-square&label=version&color=4078f2)](https://github.com/RutaTang/Clew/releases/latest)
[![下載次數](https://img.shields.io/github/downloads/RutaTang/Clew/total?style=flat-square&color=50a14f)](https://github.com/RutaTang/Clew/releases)
[![授權條款](https://img.shields.io/badge/license-MIT-yellow?style=flat-square)](LICENSE)

[English](README.md) · [简体中文](README.zh-CN.md) · **繁體中文** · [Français](README.fr.md) · [한국어](README.ko.md) · [日本語](README.ja.md)

<a href="https://github.com/RutaTang/Clew/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-macos.zh-Hant.dark.svg"><img alt="下載 macOS 版" src="assets/readme/download-macos.zh-Hant.svg" height="48"></picture></a>
&nbsp;<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-windows.zh-Hant.dark.svg"><img alt="Windows: 即將推出" src="assets/readme/download-windows.zh-Hant.svg" height="48"></picture>
&nbsp;<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-linux.zh-Hant.dark.svg"><img alt="Linux: 即將推出" src="assets/readme/download-linux.zh-Hant.svg" height="48"></picture>

<br />

<img src="assets/readme/hero.png" alt="Clew 開啟了一個 Python 檔案，游標在函式 total 上，程式碼旁邊的解釋說明了這個函式做什麼、為什麼存在。" width="1000" />

</div>

## Clew 做什麼

AI 產生的程式碼越來越多，要跟上它寫出的東西也越來越難。Clew 就是為了縮短這段差距而設計的。

架構視覺化、薄弱點偵測、匯入圖、呼叫圖和專案圖、模擬執行、偵錯、導覽，還有更多功能：無論由上而下、由下而上，還是直接從你關心的功能著手，Clew 都能幫你讀懂任何程式碼庫。

<picture><source media="(max-width: 560px)" srcset="assets/readme/note.zh-Hant.small.svg"><source media="(prefers-color-scheme: dark)" srcset="assets/readme/note.zh-Hant.dark.svg"><img alt="Clew 並非設計為另一個編輯器或 IDE，因此我們刻意停用了在 Clew 中直接編輯的功能。工作流程如下： 1. 用你的 AI 代理程式撰寫程式碼。 2. Clew 自動偵測所有變更。 3. 用 Clew 理解程式碼庫。" src="assets/readme/note.zh-Hant.svg"></picture>

## 功能展示

### 概覽

概覽幫你了解一個專案做什麼、為何存在，以及如何運作。

<img src="assets/readme/overview.gif" alt="一間用 Python 寫的小茶店在 Clew 裡的概覽頁：它做什麼、它為何存在、它如何運作，以及從 main 到 send 的主流程。按一下主流程裡的 checkout，就會開啟它的程式碼，旁邊是它的解釋。" width="1000" />

### 架構

架構幫你看清一個專案由什麼組成、各部分如何相連，以及每個部分裡面有什麼。

<img src="assets/readme/architecture.gif" alt="同一間小茶店在 Clew 裡的架構頁：虛線框裡是它的各個部分，重點的帶著標籤，上方是使用它們的一方，旁邊說明它如何運作。按一下 teashop 套件，它和它的連線會亮起來；再按一次進入其中，看到它自己的檔案，以及一筆訂單經過它們的路徑。" width="1000" />

### 路線圖

路線圖幫你沿著 AI 為專案規劃的路線來讀它：先讀什麼、哪些站點是重點以及為什麼、你讀到了哪裡，以及接下來該讀什麼。

<img src="assets/readme/roadmap.gif" alt="同一間小茶店在 Clew 裡的路線圖頁：它的檔案沿著一條分成三個命名階段的規劃路線排成站點，已讀的幾個打了勾，重點的帶著標籤，接下來要讀的那個帶著圖釘。按一下 inventory.py，會說明它為何重要，它和進出它的道路會亮起來；再按一次進入其中，看到它自己的類別和方法沿著各自的路線各成一站。" width="1000" />

### 薄弱點

薄弱點幫你找到最需要先關注的程式碼，以及原因。

<img src="assets/readme/weak-spots.gif" alt="一間程式碼寫得有些粗心的小茶店在 Clew 裡的薄弱點頁：六個函式和資料表，最薄弱的排在最前面，每一個都列出原因，例如巢狀五層、攔截所有例外、沒有主鍵。按一下第一個 import_prices，就會開啟它的程式碼，旁邊是它的解釋。" width="1000" />

### 呼叫圖

呼叫圖幫你看清哪些函式呼叫了哪些函式，以及為什麼。

<img src="assets/readme/call-graph.gif" alt="小茶店在 Clew 裡的呼叫圖：29 個函式畫成圓點，箭頭從每個函式指向它呼叫的函式。按一下 checkout，地圖旁會開啟一個面板：它做什麼、哪兩個函式呼叫它、它又呼叫哪五個函式，每次呼叫都寫明原因。" width="1000" />

### 匯入圖

匯入圖幫你看清哪些檔案相依於哪些檔案，以及為什麼。

<img src="assets/readme/import-graph.gif" alt="小茶店在 Clew 裡的匯入圖：11 個檔案畫成圓點，箭頭從每個檔案指向它匯入的檔案。按一下 pricing.py，地圖旁會開啟一個面板：它做什麼、哪三個檔案匯入它、它又匯入哪兩個檔案，每次匯入都寫明原因。" width="1000" />

### 模擬執行

模擬執行幫你看清一個函式拿到你給的輸入會做什麼，而不必真的執行它。

<img src="assets/readme/fake-run.gif" alt="對小茶店的 discounts 做模擬執行：在表單裡用平常的話寫下 Ada 訂了什麼，按一下「執行」，程式碼下方給出結果：她享有的兩項折扣及金額、結束時的變數，以及所作的假設。" width="1000" />

### 導覽

導覽幫你沿著程式碼理解一項功能之類的東西是如何運作的。

<img src="assets/readme/walkthrough.gif" alt="小茶店裡一筆訂單的導覽：左側列出六個步驟，中間是每一步的程式碼，下方說明它做了什麼。按兩次「下一步」，從 API 走到結帳，再到預留茶罐的地方。" width="1000" />

### 向 Clew 提問

向 Clew 提問，幫你又快又順暢地解開困惑，得到關於程式碼的答案。

<img src="assets/readme/ask.gif" alt="在小茶店的結帳程式碼旁向 Clew 提問：按一下一個建議的問題，刷卡被拒時茶罐會怎樣。Clew 搜尋程式碼、讀取兩個檔案，回答說它們會放回貨架；按一下它引用的一行，就會開啟那一行。" width="1000" />

### 跳轉模式

跳轉模式幫你用鍵盤到達 Clew 裡的任何地方，使用它的任何功能。

<img src="assets/readme/jump.gif" alt="在小茶店的 pricing.py 上使用跳轉模式：按下 ⌘J，每個按鈕和每一列上都出現一個短代碼。輸入 A，只留下以它開頭的代碼；再輸入 O，就開啟了標著 AO 的那一列，checkout.py。" width="1000" />

### 語音模式

語音模式幫你用語音到達 Clew 裡的任何地方，使用它的任何功能。

<img src="assets/readme/speak.gif" alt="在小茶店的 pricing.py 上使用語音模式：按下 ⇧⌘S，Clew 開始聆聽。說「open receipts」，就開啟了 receipts.py；問收據上的總額從哪裡來，Clew 把答案唸出來，按一下「提問」就能看到寫下來的答案和它引用的程式碼行。" width="1000" />

## 支援的語言

<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/languages.dark.svg"><img alt="Rust、Python、Lean 4、Blood、Rattle、TypeScript、JavaScript、Dart、Java、Kotlin、Swift、C、C++、C#、Scala、Ruby、Erlang、Elixir、Haskell、Zig、Go、SQL、Dafny、Solidity、Lua、PHP、LaTeX、Typst" src="assets/readme/languages.svg" width="1000"></picture>

## 參與貢獻

Clew 還很年輕，我們非常期待你的幫助。[提一個 issue](https://github.com/RutaTang/Clew/issues) 來回報問題或提出需求，或者[發一個 pull request](https://github.com/RutaTang/Clew/pulls)。

<a href="https://github.com/RutaTang/Clew/graphs/contributors"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/contributors.svg" alt="Clew 的貢獻者"></a>

<a href="https://github.com/RutaTang/Clew/stargazers"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/star-history.dark.svg"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/star-history.svg" alt="Clew 的 GitHub 星標歷史" width="410"></picture></a>
<a href="https://github.com/RutaTang/Clew/releases"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/download-history.dark.svg"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/download-history.svg" alt="Clew 的下載歷史" width="410"></picture></a>

## 授權條款

Clew 以 [MIT 授權條款](LICENSE) 發布。
