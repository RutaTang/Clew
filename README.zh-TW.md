<div align="center">

<img src="assets/logo.png" alt="Clew 標誌" width="120">

# Clew：整合理解環境

**輕鬆、流暢地讀懂任何程式碼庫。**

IDE 是你寫程式碼的地方，<br />
Clew 則是讓你理解程式碼的整合理解環境（Integrated Understanding Environment，IUE）。

[![Version](https://img.shields.io/github/v/release/RutaTang/Clew?style=flat-square&label=version&color=4078f2)](https://github.com/RutaTang/Clew/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/RutaTang/Clew/total?style=flat-square&color=50a14f)](https://github.com/RutaTang/Clew/releases)
[![License](https://img.shields.io/badge/license-MIT-yellow?style=flat-square)](LICENSE)

[English](README.md) · [简体中文](README.zh-CN.md) · **繁體中文** · [Français](README.fr.md) · [한국어](README.ko.md) · [日本語](README.ja.md)

<a href="https://github.com/RutaTang/Clew/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-macos.dark.svg"><img alt="下載 macOS 版" src="assets/readme/download-macos.svg" height="48"></picture></a>

也有 [Windows（x86_64 與 ARM64）與 Linux 版](https://github.com/RutaTang/Clew/releases/latest)——在 Windows 上解壓縮後執行 `clew.exe`；此版本尚未簽章，首次執行時 SmartScreen 會提出警告。

<br />

<img src="assets/readme/hero.png" alt="Clew 開啟一個 Python 檔案。游標停在函式 total 上，程式碼旁的說明解釋了這個函式的作用與存在的理由。" width="1000" />

</div>

## Clew 能做什麼

隨著 AI 產生的程式碼越來越多，追上它的進度也越來越難。Clew 正是為了彌補這道落差而設計。

透過架構視覺化、弱點偵測、匯入／呼叫／專案圖、模擬執行（Fake Run）、偵錯、導覽等功能，Clew 幫助你由上而下、由下而上，或直接從你在意的功能出發，理解任何程式碼庫。

## 功能展示

### 概覽

概覽幫助你認識一個專案在做什麼、為何存在、如何運作。

<img src="assets/readme/overview.gif" alt="Clew 為一個用 Python 寫的小茶店專案顯示的概覽頁面：做什麼、為何存在、如何運作，以及從 main 到 send 的主要流程。按一下主要流程中的 checkout，就會開啟它的程式碼，旁邊附有說明。" width="1000" />

### 架構

架構幫助你看清一個專案由哪些部分組成、它們如何連結，以及每個部分裡面有什麼。

<img src="assets/readme/architecture.gif" alt="同一個茶店專案的架構頁面：各部分位於虛線邊界內並標示了關鍵部分，箭頭顯示誰使用它們，以及它們如何運作。按一下其中一部分，就會開啟它，顯示它與其他部分的連結；再按一下，就會進入它內部，看到它的檔案與一筆訂單經過它們的路徑。" width="1000" />

### 路線圖

路線圖幫助你沿著 AI 為專案規劃的路線閱讀：先讀什麼、哪些是關鍵停靠點、你讀到了哪裡，以及下一步該讀什麼。

<img src="assets/readme/roadmap.gif" alt="同一個茶店專案的路線圖頁面：它的檔案是三個有名稱的階段中的停靠點，已讀過的會打勾，關鍵的會標示出來，下一步要讀的會被釘選。" width="1000" />

### 弱點

弱點幫助你先找到最需要留意的程式碼，以及為什麼。

<img src="assets/readme/weak-spots.gif" alt="同一個茶店專案的弱點頁面，裡面有一些寫得粗糙的程式碼：六個函式與資料表，最弱的排在最前面，每個都附有理由，例如巢狀層級達 5 層、攔截所有例外的處理，或缺少主鍵。" width="1000" />

### 呼叫圖

呼叫圖幫助你看清哪些函式呼叫哪些函式，以及為什麼。

<img src="assets/readme/call-graph.gif" alt="茶店專案的呼叫圖：29 個函式是圓點，每個函式都有一支箭頭指向它所呼叫的函式。按一下 checkout，就會開啟一個面板，顯示它在圖中的位置：它做什麼、哪兩個函式呼叫它、它呼叫哪五個函式，每個都附有呼叫的理由。" width="1000" />

### 匯入圖

匯入圖幫助你看清哪些檔案相依於哪些檔案，以及為什麼。

<img src="assets/readme/import-graph.gif" alt="茶店專案的匯入圖：11 個檔案是圓點，每個檔案都有一支箭頭指向它所匯入的檔案。按一下 pricing.py，就會開啟一個面板，顯示它在圖中的位置：它做什麼、哪三個檔案匯入它、它匯入哪兩個檔案，每個都附有匯入的理由。" width="1000" />

### 模擬執行

模擬執行幫助你看清一個函式會拿你的輸入做什麼，而不必真的執行它。

<img src="assets/readme/fake-run.gif" alt="茶店專案中 discount 的模擬執行：工作表用白話說明 Ada 訂了什麼，按一下「執行」，結果就會顯示在程式碼下方：她得到的兩項折扣及其金額、最後的變數，以及所做的假設。" width="1000" />

### 導覽

導覽幫助你一步步理解某個功能如何貫穿程式碼運作。

<img src="assets/readme/walkthrough.gif" alt="茶店專案中一筆訂單的導覽：左側有六個步驟，中間是每個步驟的程式碼，說明位於其下方。按兩下「下一步」，就會從 API 前往 checkout，再前往杯子被留下的地方。" width="1000" />

### 詢問 Clew

詢問 Clew 幫助你迅速、流暢地解決對程式碼的疑惑並得到答案。

<img src="assets/readme/ask.gif" alt="在茶店專案的 checkout 上詢問 Clew：按一下一個建議問題，卡片被拒絕時杯子會怎麼樣。Clew 搜尋程式碼、讀取兩個檔案並回答杯子會被放回架上；按一下它所引用的某一行，就會開啟那一行。" width="1000" />

### 跳轉模式

跳轉模式幫助你只用鍵盤就能前往 Clew 的任何地方、使用任何功能。

<img src="assets/readme/jump.gif" alt="茶店專案的 pricing.py 上的跳轉模式：⌘J 會在每個按鈕與每一列上放一個短代碼。輸入 A 會保留以 A 開頭的代碼，再輸入 I 就會開啟 checkout.py，也就是標示 AI 的那一列。" width="1000" />

### 語音模式

語音模式幫助你用聲音前往 Clew 的任何地方、使用任何功能。

<img src="assets/readme/speak.gif" alt="茶店專案的 pricing.py 上的語音模式：⇧⌘S，Clew 開始聆聽。「開啟收據」會開啟 receipts.py；問收據的總金額從何而來，Clew 會朗讀答案，按一下「詢問」就會顯示文字版，連同它所引用的行。" width="1000" />

## 支援的語言

<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/languages.dark.svg"><img alt="Rust、Python、Lean 4、Blood、Rattle、TypeScript、JavaScript、Dart、Java、Kotlin、Swift、C、C++、C#、Scala、Ruby、Erlang、Elixir、Haskell、Zig、Go、SQL、Dafny、Solidity、Lua、PHP、LaTeX、Typst" src="assets/readme/languages.svg" width="1000"></picture>

## 貢獻

Clew 還很年輕，我們很希望你能一起幫助它。[開啟 issue](https://github.com/RutaTang/Clew/issues) 回報錯誤或提出功能需求，或[送出 pull request](https://github.com/RutaTang/Clew/pulls)。

<a href="https://github.com/RutaTang/Clew/graphs/contributors"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/contributors.svg" alt="Clew 的貢獻者"></a>

<a href="https://github.com/RutaTang/Clew/stargazers"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/star-history.dark.svg"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/star-history.svg" alt="Clew 的 GitHub 星星數變化" width="410"></picture></a>
<a href="https://github.com/RutaTang/Clew/releases"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/download-history.dark.svg"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/download-history.svg" alt="Clew 的下載量變化" width="410"></picture></a>

## 授權

Clew 以 [MIT 授權](LICENSE)釋出。
