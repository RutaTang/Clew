<div align="center">

<img src="assets/logo.png" alt="Clew 로고" width="120">

# Clew: 통합 이해 환경

**어떤 코드베이스든 쉽고 매끄럽게 읽으세요.**

IDE가 코드를 작성하는 곳이라면,<br />
Clew는 코드를 이해하는 통합 이해 환경(Integrated Understanding Environment, IUE)입니다.

[![버전](https://img.shields.io/github/v/release/RutaTang/Clew?style=flat-square&label=version&color=4078f2)](https://github.com/RutaTang/Clew/releases/latest)
[![다운로드 수](https://img.shields.io/github/downloads/RutaTang/Clew/total?style=flat-square&color=50a14f)](https://github.com/RutaTang/Clew/releases)
[![라이선스](https://img.shields.io/badge/license-MIT-yellow?style=flat-square)](LICENSE)

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-Hant.md) · [Français](README.fr.md) · **한국어** · [日本語](README.ja.md)

<a href="https://github.com/RutaTang/Clew/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-macos.ko.dark.svg"><img alt="macOS용 다운로드" src="assets/readme/download-macos.ko.svg" height="48"></picture></a>
&nbsp;<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-windows.ko.dark.svg"><img alt="Windows: 출시 예정" src="assets/readme/download-windows.ko.svg" height="48"></picture>
&nbsp;<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-linux.ko.dark.svg"><img alt="Linux: 출시 예정" src="assets/readme/download-linux.ko.svg" height="48"></picture>

<br />

<img src="assets/readme/hero.png" alt="Python 파일을 연 Clew. 캐럿이 total 함수 위에 있고, 코드 옆의 설명이 이 함수가 무엇을 하는지, 왜 있는지 알려 줍니다." width="1000" />

</div>

## Clew가 하는 일

AI가 만들어 내는 코드가 늘어날수록, AI가 무엇을 만들고 있는지 따라잡기는 점점 더 어려워집니다. Clew는 이 간극을 메우기 위해 설계되었습니다.

아키텍처 시각화, 취약 지점 탐지, 임포트·호출·프로젝트 그래프, 모의 실행, 디버그, 코드 투어 등으로, Clew는 하향식으로든, 상향식으로든, 관심 있는 기능에서 바로 시작하든, 어떤 코드베이스라도 이해할 수 있게 도와줍니다.

<picture><source media="(max-width: 560px)" srcset="assets/readme/note.ko.small.svg"><source media="(prefers-color-scheme: dark)" srcset="assets/readme/note.ko.dark.svg"><img alt="Clew는 또 하나의 편집기나 IDE로 설계된 것이 아니므로, Clew 안에서의 직접 편집을 의도적으로 막아 두었습니다. 대신 작업 흐름은 다음과 같습니다. 1. 코딩 에이전트로 코드를 작성합니다. 2. Clew가 모든 변경을 자동으로 감지합니다. 3. Clew로 코드베이스를 이해합니다." src="assets/readme/note.ko.svg"></picture>

## 쇼케이스

### 개요

개요는 프로젝트가 무엇을 하고, 왜 존재하며, 어떻게 동작하는지 알 수 있게 도와줍니다.

<img src="assets/readme/overview.gif" alt="Python으로 작성된 작은 찻집 프로젝트의 Clew 개요 페이지: 무엇을 하나, 왜 존재하나, 어떻게 동작하나, 그리고 main에서 send까지의 주요 흐름. 주요 흐름의 checkout을 누르면 코드가 열리고 옆에 설명이 나타난다." width="1000" />

### 아키텍처

아키텍처는 프로젝트가 무엇으로 이루어져 있고, 각 부분이 어떻게 연결되며, 각각의 안에 무엇이 있는지 볼 수 있게 도와줍니다.

<img src="assets/readme/architecture.gif" alt="같은 찻집 프로젝트의 Clew 아키텍처 페이지: 점선 테두리 안에 구성 요소가 있고 핵심인 것에는 라벨이 붙어 있으며, 위쪽에 이를 사용하는 쪽이, 옆에 동작 방식이 있다. 누르면 teashop 패키지와 그 연결이 밝아지고, 한 번 더 누르면 안으로 들어가 그 파일들과 주문이 지나가는 경로가 보인다." width="1000" />

### 로드맵

로드맵은 AI가 계획한 경로를 따라 프로젝트를 읽을 수 있게 도와줍니다. 무엇을 먼저 읽을지, 어느 곳이 핵심이고 왜 그런지, 어디까지 읽었는지, 다음에 무엇을 읽을지 보여 줍니다.

<img src="assets/readme/roadmap.gif" alt="같은 찻집 프로젝트의 Clew 로드맵 페이지: 파일들이 이름 붙은 세 단계의 경로를 따라 정거장으로 놓여 있고, 이미 읽은 것에는 체크가, 핵심인 것에는 라벨이, 다음에 읽을 것에는 핀이 있다. 누르면 inventory.py가 왜 중요한지 알려 주고 그곳을 드나드는 길이 밝아지며, 한 번 더 누르면 안으로 들어가 그 클래스와 메서드가 자체 경로를 따라 정거장으로 보인다." width="1000" />

### 취약 지점

취약 지점은 가장 먼저 살펴봐야 할 코드와 그 이유를 찾을 수 있게 도와줍니다.

<img src="assets/readme/weak-spots.gif" alt="코드가 조금 허술한 찻집 프로젝트의 Clew 취약 지점 페이지: 함수와 테이블 여섯 개가 가장 취약한 것부터 나열되고, 다섯 단계 중첩, 모든 예외 잡기, 기본 키 없음 같은 이유가 각각 붙어 있다. 첫 번째인 import_prices를 누르면 코드가 열리고 옆에 설명이 나타난다." width="1000" />

### 호출 그래프

호출 그래프는 어떤 함수가 어떤 함수를 왜 호출하는지 볼 수 있게 도와줍니다.

<img src="assets/readme/call-graph.gif" alt="찻집 프로젝트의 Clew 호출 그래프: 함수 29개가 점으로, 각 함수에서 호출하는 함수로 화살표가 이어진다. checkout을 누르면 지도 옆에 패널이 열려, 하는 일과 이를 호출하는 함수 두 개, 이 함수가 호출하는 다섯 개가 호출 이유와 함께 나타난다." width="1000" />

### 임포트 그래프

임포트 그래프는 어떤 파일이 어떤 파일에 왜 의존하는지 볼 수 있게 도와줍니다.

<img src="assets/readme/import-graph.gif" alt="찻집 프로젝트의 Clew 임포트 그래프: 파일 11개가 점으로, 각 파일에서 임포트하는 파일로 화살표가 이어진다. pricing.py를 누르면 지도 옆에 패널이 열려, 하는 일과 이를 임포트하는 파일 세 개, 이 파일이 임포트하는 두 개가 임포트 이유와 함께 나타난다." width="1000" />

### 모의 실행

모의 실행은 함수를 실제로 실행하지 않고도, 내가 준 입력으로 무엇을 하는지 볼 수 있게 도와줍니다.

<img src="assets/readme/fake-run.gif" alt="찻집 프로젝트의 discounts를 모의 실행: 입력창에 Ada의 주문을 평범한 말로 적고 실행을 누르면 코드 아래에 결과가 열린다. 적용되는 할인 두 가지와 금액, 끝났을 때의 변수, 그리고 가정한 내용이 나타난다." width="1000" />

### 코드 투어

코드 투어는 기능 같은 것이 어떻게 동작하는지 코드를 따라가며 이해할 수 있게 도와줍니다.

<img src="assets/readme/walkthrough.gif" alt="찻집 프로젝트에서 주문 하나를 따라가는 코드 투어: 왼쪽에 여섯 단계, 가운데에 각 단계의 코드, 그 아래에 하는 일이 나온다. 다음 단계를 두 번 누르면 API에서 결제로, 다시 재고를 따로 잡아 두는 곳으로 넘어간다." width="1000" />

### Clew에게 묻기

Clew에게 묻기는 헷갈리는 점을 풀고 코드에 대한 답을 빠르고 매끄럽게 얻을 수 있게 도와줍니다.

<img src="assets/readme/ask.gif" alt="찻집의 결제 코드 위에서 Clew에게 묻기: 카드가 거절되면 차 통은 어떻게 되는지 묻는 추천 질문을 누른다. Clew가 코드를 검색하고 파일 두 개를 읽은 뒤 선반으로 돌아간다고 답한다. 답이 인용한 줄을 누르면 그 줄이 열린다." width="1000" />

### 점프 모드

점프 모드는 키보드로 Clew의 어디로든 이동하고 모든 기능을 사용할 수 있게 도와줍니다.

<img src="assets/readme/jump.gif" alt="찻집의 pricing.py 위에서 쓰는 점프 모드: ⌘J를 누르면 모든 버튼과 행에 짧은 코드가 붙는다. A를 입력하면 A로 시작하는 코드만 남고, 이어서 O를 입력하면 AO가 붙은 행인 checkout.py가 열린다." width="1000" />

### 음성 모드

음성 모드는 음성으로 Clew의 어디로든 이동하고 모든 기능을 사용할 수 있게 도와줍니다.

<img src="assets/readme/speak.gif" alt="찻집의 pricing.py 위에서 쓰는 음성 모드: ⇧⌘S를 누르면 Clew가 듣기 시작한다. “open receipts”라고 말하면 receipts.py가 열린다. 영수증의 합계가 어디서 오는지 물으면 Clew가 답을 소리 내어 읽고, 질문 버튼을 누르면 글로 적힌 답과 인용한 줄이 나온다." width="1000" />

## 지원 언어

<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/languages.dark.svg"><img alt="Rust, Python, Lean 4, Blood, Rattle, TypeScript, JavaScript, Dart, Java, Kotlin, Swift, C, C++, C#, Scala, Ruby, Erlang, Elixir, Haskell, Zig, Go, SQL, Dafny, Solidity, Lua, PHP, LaTeX, Typst" src="assets/readme/languages.svg" width="1000"></picture>

## 기여하기

Clew는 아직 젊은 프로젝트이며, 여러분의 도움을 기다립니다. 버그를 알리거나 기능을 요청하려면 [이슈를 열어 주세요](https://github.com/RutaTang/Clew/issues). [풀 리퀘스트를 보내 주셔도](https://github.com/RutaTang/Clew/pulls) 좋습니다.

<a href="https://github.com/RutaTang/Clew/graphs/contributors"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/contributors.svg" alt="Clew의 기여자"></a>

<a href="https://github.com/RutaTang/Clew/stargazers"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/star-history.dark.svg"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/star-history.svg" alt="Clew의 GitHub 스타 추이" width="410"></picture></a>
<a href="https://github.com/RutaTang/Clew/releases"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/download-history.dark.svg"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/download-history.svg" alt="Clew의 다운로드 추이" width="410"></picture></a>

## 라이선스

Clew는 [MIT 라이선스](LICENSE)로 배포됩니다.
