<div align="center">

<img src="assets/logo.png" alt="Clew のロゴ" width="120">

# Clew：統合理解環境

**どんなコードベースも、楽に、なめらかに読める。**

IDE がコードを書く場所なら、<br />
Clew はコードを理解するための統合理解環境（Integrated Understanding Environment、IUE）です。

[![バージョン](https://img.shields.io/github/v/release/RutaTang/Clew?style=flat-square&label=version&color=4078f2)](https://github.com/RutaTang/Clew/releases/latest)
[![ダウンロード数](https://img.shields.io/github/downloads/RutaTang/Clew/total?style=flat-square&color=50a14f)](https://github.com/RutaTang/Clew/releases)
[![ライセンス](https://img.shields.io/badge/license-MIT-yellow?style=flat-square)](LICENSE)

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-Hant.md) · [Français](README.fr.md) · [한국어](README.ko.md) · **日本語**

<a href="https://github.com/RutaTang/Clew/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-macos.ja.dark.svg"><img alt="macOS 版をダウンロード" src="assets/readme/download-macos.ja.svg" height="48"></picture></a>
&nbsp;<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-windows.ja.dark.svg"><img alt="Windows: 近日公開" src="assets/readme/download-windows.ja.svg" height="48"></picture>
&nbsp;<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-linux.ja.dark.svg"><img alt="Linux: 近日公開" src="assets/readme/download-linux.ja.svg" height="48"></picture>

<br />

<img src="assets/readme/hero.png" alt="Python ファイルを開いた Clew。キャレットは関数 total の上にあり、コードの横の解説が、その関数が何をするのか、なぜあるのかを説明しています。" width="1000" />

</div>

## Clew がすること

AI が生成するコードが増えるほど、AI が何を作っているのかを追いかけるのは難しくなります。Clew は、この隔たりを埋めるために設計されました。

アーキテクチャの可視化、弱点の検出、インポートグラフ、コールグラフ、プロジェクトグラフ、模擬実行、デバッグ、ウォークスルーなどを備え、Clew はトップダウンでも、ボトムアップでも、気になる機能から直接でも、どんなコードベースの理解も助けます。

<picture><source media="(max-width: 560px)" srcset="assets/readme/note.ja.small.svg"><source media="(prefers-color-scheme: dark)" srcset="assets/readme/note.ja.dark.svg"><img alt="Clew はもう一つのエディタや IDE として設計されたものではないので、Clew の中での直接編集は意図的に無効にしています。代わりに、ワークフローは次のとおりです。 1. コーディングエージェントでコードを書きます。 2. Clew がすべての変更を自動的に検知します。 3. Clew を使ってコードベースを理解します。" src="assets/readme/note.ja.svg"></picture>

## ショーケース

### 概要

概要は、プロジェクトが何をするのか、なぜ存在するのか、どう動くのかを知る助けになります。

<img src="assets/readme/overview.gif" alt="Python で書かれた小さな紅茶店についての Clew の概要ページ。何をするか、なぜ存在するか、どう動くか、そして main から send までの主な流れ。主な流れの checkout を押すとそのコードが開き、横に解説が表示される。" width="1000" />

### アーキテクチャ

アーキテクチャは、プロジェクトが何でできているのか、各部分がどうつながっているのか、それぞれの中に何があるのかを見る助けになります。

<img src="assets/readme/architecture.gif" alt="同じ紅茶店についての Clew のアーキテクチャページ。点線の枠の中に構成要素があり、重要なものにはラベルが付き、上にそれを使う側、横にどう動くかの説明がある。押すと teashop パッケージとそのつながりが明るくなり、もう一度押すと中に入って、そのファイルと、注文がたどる道筋が見える。" width="1000" />

### ロードマップ

ロードマップは、AI が立てたルートに沿ってプロジェクトを読んでいく助けになります。最初に何を読むのか、どこが重要でそれはなぜか、どこまで読んだのか、次に何を読むのかがわかります。

<img src="assets/readme/roadmap.gif" alt="同じ紅茶店についての Clew のロードマップページ。ファイルが、名前の付いた 3 つの段階からなるルートに沿って立ち寄り先として並び、読み終えたものにはチェックが、重要なものにはラベルが、次に読むものにはピンが付いている。押すと inventory.py がなぜ重要かが示され、そこに出入りする道が明るくなり、もう一度押すと中に入って、そのクラスとメソッドがそれ自身のルートに沿って並ぶ。" width="1000" />

### 弱点

弱点は、最初に注意を向けるべきコードと、その理由を見つける助けになります。

<img src="assets/readme/weak-spots.gif" alt="少し雑なコードを含む紅茶店についての Clew の弱点ページ。6 つの関数とテーブルが弱い順に並び、5 段のネスト、すべての例外の捕捉、主キーなしといった理由がそれぞれに付いている。先頭の import_prices を押すとそのコードが開き、横に解説が表示される。" width="1000" />

### コールグラフ

コールグラフは、どの関数がどの関数を、なぜ呼び出しているのかを見る助けになります。

<img src="assets/readme/call-graph.gif" alt="紅茶店についての Clew のコールグラフ。29 個の関数が点で描かれ、それぞれから呼び出し先へ矢印が伸びる。checkout を押すと地図の横にパネルが開き、その働き、これを呼び出す 2 つの関数、これが呼び出す 5 つの関数が、呼び出しの理由とともに表示される。" width="1000" />

### インポートグラフ

インポートグラフは、どのファイルがどのファイルに、なぜ依存しているのかを見る助けになります。

<img src="assets/readme/import-graph.gif" alt="紅茶店についての Clew のインポートグラフ。11 個のファイルが点で描かれ、それぞれからインポート先へ矢印が伸びる。pricing.py を押すと地図の横にパネルが開き、その働き、これをインポートする 3 つのファイル、これがインポートする 2 つのファイルが、インポートの理由とともに表示される。" width="1000" />

### 模擬実行

模擬実行は、関数を実際に動かさずに、与えた入力で何をするのかを見る助けになります。

<img src="assets/readme/fake-run.gif" alt="紅茶店の discounts の模擬実行。シートに Ada の注文をふつうの言葉で書いて「実行」を押すと、コードの下に結果が開く。適用される 2 つの割引とその金額、終わったときの変数、置いた仮定が表示される。" width="1000" />

### ウォークスルー

ウォークスルーは、機能のようなものがどう動くのかを、コードをたどりながら理解する助けになります。

<img src="assets/readme/walkthrough.gif" alt="紅茶店の注文をたどるウォークスルー。左に 6 つのステップ、中央に各ステップのコード、その下に何をしているかが並ぶ。「次のステップ」を 2 回押すと、API からチェックアウトへ、さらに缶を取り置く場所へ進む。" width="1000" />

### Clew に質問

「Clew に質問」は、わからないことを解消し、コードについての答えをすばやくスムーズに得る助けになります。

<img src="assets/readme/ask.gif" alt="紅茶店のチェックアウトのコードの上で Clew に質問。カードが拒否されたら缶はどうなるのか、という提案された質問を押すと、Clew はコードを検索し、2 つのファイルを読んで、棚に戻ると答える。引用された行を押すと、その行が開く。" width="1000" />

### ジャンプモード

ジャンプモードは、キーボードで Clew のどこへでも移動し、あらゆる機能を使う助けになります。

<img src="assets/readme/jump.gif" alt="紅茶店の pricing.py でジャンプモードを使う。⌘J を押すと、すべてのボタンと行に短いコードが付く。A を入力すると A で始まるコードだけが残り、続けて O を入力すると、AO と付いた行の checkout.py が開く。" width="1000" />

### 音声モード

音声モードは、声で Clew のどこへでも移動し、あらゆる機能を使う助けになります。

<img src="assets/readme/speak.gif" alt="紅茶店の pricing.py で音声モードを使う。⇧⌘S を押すと Clew が聞き取りを始める。「open receipts」と言うと receipts.py が開く。レシートの合計がどこから来るのかを尋ねると、Clew が答えを読み上げ、「質問」を押すと、文章の答えと引用された行が表示される。" width="1000" />

## 対応言語

<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/languages.dark.svg"><img alt="Rust、Python、Lean 4、Blood、Rattle、TypeScript、JavaScript、Dart、Java、Kotlin、Swift、C、C++、C#、Scala、Ruby、Erlang、Elixir、Haskell、Zig、Go、SQL、Dafny、Solidity、Lua、PHP、LaTeX、Typst" src="assets/readme/languages.svg" width="1000"></picture>

## コントリビュート

Clew はまだ若いプロジェクトです。ぜひ力を貸してください。バグの報告や機能の要望は [issue を開いて](https://github.com/RutaTang/Clew/issues)ください。[プルリクエストを送って](https://github.com/RutaTang/Clew/pulls)いただいてもかまいません。

<a href="https://github.com/RutaTang/Clew/graphs/contributors"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/contributors.svg" alt="Clew のコントリビューター"></a>

<a href="https://github.com/RutaTang/Clew/stargazers"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/star-history.dark.svg"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/star-history.svg" alt="Clew の GitHub スターの推移" width="410"></picture></a>
<a href="https://github.com/RutaTang/Clew/releases"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/download-history.dark.svg"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/download-history.svg" alt="Clew のダウンロード数の推移" width="410"></picture></a>

## ライセンス

Clew は [MIT ライセンス](LICENSE)で公開されています。
