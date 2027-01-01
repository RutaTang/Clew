<div align="center">

<img src="assets/logo.png" alt="Logo de Clew" width="120">

# Clew : Environnement de compréhension intégré

**Lisez n’importe quelle base de code, facilement et avec fluidité.**

Si un IDE est l’endroit où vous écrivez du code,<br />
Clew est un IUE (Integrated Understanding Environment) : l’endroit où vous le comprenez.

[![Version](https://img.shields.io/github/v/release/RutaTang/Clew?style=flat-square&label=version&color=4078f2)](https://github.com/RutaTang/Clew/releases/latest)
[![Téléchargements](https://img.shields.io/github/downloads/RutaTang/Clew/total?style=flat-square&color=50a14f)](https://github.com/RutaTang/Clew/releases)
[![Licence](https://img.shields.io/badge/license-MIT-yellow?style=flat-square)](LICENSE)

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-Hant.md) · **Français** · [한국어](README.ko.md) · [日本語](README.ja.md)

<a href="https://github.com/RutaTang/Clew/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-macos.fr.dark.svg"><img alt="Télécharger pour macOS" src="assets/readme/download-macos.fr.svg" height="48"></picture></a>
&nbsp;<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-windows.fr.dark.svg"><img alt="Windows: Bientôt" src="assets/readme/download-windows.fr.svg" height="48"></picture>
&nbsp;<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-linux.fr.dark.svg"><img alt="Linux: Bientôt" src="assets/readme/download-linux.fr.svg" height="48"></picture>

<br />

<img src="assets/readme/hero.png" alt="Clew avec un fichier Python ouvert. Le curseur est sur la fonction total, et une explication à côté du code dit ce que fait la fonction et pourquoi elle existe." width="1000" />

</div>

## Ce que fait Clew

Plus l’IA génère de code, plus il devient difficile de suivre ce qu’elle construit. Clew est conçu pour combler cet écart.

Avec la visualisation de l’architecture, la détection des points faibles, les graphes des imports, d’appels et du projet, l’Exécution simulée, le débogage, les visites guidées et bien plus, Clew vous aide à comprendre n’importe quelle base de code, de haut en bas, de bas en haut ou directement à partir de la fonctionnalité qui vous intéresse.

<picture><source media="(max-width: 560px)" srcset="assets/readme/note.fr.small.svg"><source media="(prefers-color-scheme: dark)" srcset="assets/readme/note.fr.dark.svg"><img alt="Clew n’est pas conçu pour être un éditeur ou un IDE de plus, nous avons donc volontairement désactivé la modification directe dans Clew. Voici plutôt comment travailler : 1. Utilisez votre agent de code pour écrire le code. 2. Clew détecte automatiquement tous les changements. 3. Utilisez Clew pour comprendre la base de code." src="assets/readme/note.fr.svg"></picture>

## Démonstrations

### Vue d’ensemble

La Vue d’ensemble vous aide à savoir ce que fait un projet, pourquoi il existe et comment il fonctionne.

<img src="assets/readme/overview.gif" alt="La Vue d’ensemble de Clew pour une petite boutique de thé écrite en Python : ce qu’il fait, pourquoi il existe, comment il fonctionne, et le flux principal de main à send. Un clic sur checkout dans le flux principal ouvre son code, avec son explication à côté." width="1000" />

### Architecture

L’Architecture vous aide à voir de quoi un projet est fait, comment ses parties sont reliées et ce que contient chacune d’elles.

<img src="assets/readme/architecture.gif" alt="La page Architecture de Clew pour la même boutique de thé : ses parties dans un cadre en pointillés, les essentielles étiquetées, ce qui les utilise au-dessus, et son fonctionnement à côté. Un clic, et le paquet teashop s’allume avec ses liens ; un second y fait entrer, jusqu’à ses propres fichiers et au chemin qu’y suit une commande." width="1000" />

### Feuille de route

La Feuille de route vous aide à lire un projet en suivant un itinéraire que l’IA lui prépare : ce qu’il faut lire d’abord, quelles étapes sont essentielles et pourquoi, où vous en êtes, et ce qu’il faut lire ensuite.

<img src="assets/readme/roadmap.gif" alt="La page Feuille de route de Clew pour la même boutique de thé : ses fichiers comme étapes le long d’un itinéraire en trois parties nommées, ceux déjà lus cochés, les essentiels étiquetés, et une épingle sur celui à lire ensuite. Un clic, et inventory.py dit pourquoi il compte et s’allume avec les routes qui y mènent et qui en partent ; un second y fait entrer, jusqu’à sa classe et ses méthodes, étapes d’un itinéraire à elles." width="1000" />

### Points faibles

Les Points faibles vous aident à trouver le code qui demande votre attention en premier et pourquoi.

<img src="assets/readme/weak-spots.gif" alt="La page Points faibles de Clew pour une boutique de thé au code un peu négligé : six fonctions et tables, la plus faible en premier, chacune avec ses raisons, comme cinq niveaux d’imbrication, une exception attrapée sans distinction ou l’absence de clé primaire. Un clic sur la première, import_prices, ouvre son code, avec son explication à côté." width="1000" />

### Graphe d’appels

Le graphe d’appels vous aide à voir quelles fonctions en appellent d’autres et pourquoi.

<img src="assets/readme/call-graph.gif" alt="Le graphe d’appels de la boutique de thé dans Clew : 29 fonctions en points, une flèche de chacune vers ce qu’elle appelle. Un clic sur checkout ouvre un panneau à côté de la carte : ce qu’elle fait, les deux fonctions qui l’appellent et les cinq qu’elle appelle, chacune avec la raison de l’appel." width="1000" />

### Graphe des imports

Le graphe des imports vous aide à voir quels fichiers dépendent d’autres et pourquoi.

<img src="assets/readme/import-graph.gif" alt="Le graphe des imports de la boutique de thé dans Clew : 11 fichiers en points, une flèche de chacun vers ce qu’il importe. Un clic sur pricing.py ouvre un panneau à côté de la carte : ce qu’il fait, les trois fichiers qui l’importent et les deux qu’il importe, chacun avec la raison de l’import." width="1000" />

### Exécution simulée

L’exécution simulée vous aide à voir ce que fait une fonction avec vos entrées, sans l’exécuter.

<img src="assets/readme/fake-run.gif" alt="Une exécution simulée de discounts dans la boutique de thé : la fenêtre dit avec des mots simples ce qu’Ada a commandé, et un clic sur Exécuter ouvre le résultat sous le code : les deux remises obtenues et leur montant, les variables à la fin et ce qui a été supposé." width="1000" />

### Visite guidée

La visite guidée vous aide à comprendre, à travers le code, comment fonctionne quelque chose comme une fonctionnalité.

<img src="assets/readme/walkthrough.gif" alt="La visite guidée d’une commande dans la boutique de thé : six étapes à gauche, le code de chacune au milieu et, dessous, ce qu’il fait. Deux clics sur Étape suivante mènent de l’API au paiement, puis à la mise de côté des boîtes." width="1000" />

### Demandez à Clew

« Demandez à Clew » vous aide à dissiper vos doutes et à obtenir des réponses sur le code, rapidement et sans accroc.

<img src="assets/readme/ask.gif" alt="Une question à Clew devant le code du paiement de la boutique de thé : un clic sur une question proposée, que deviennent les boîtes quand une carte est refusée. Clew cherche dans le code, lit deux fichiers et répond qu’elles retournent en rayon ; un clic sur une ligne citée l’ouvre." width="1000" />

### Mode Saut

Le mode Saut vous aide à aller partout dans Clew et à utiliser toutes ses fonctions avec le clavier.

<img src="assets/readme/jump.gif" alt="Le mode Saut devant le fichier pricing.py de la boutique de thé : ⌘J pose un court code sur chaque bouton et chaque ligne. Taper A ne garde que les codes qui commencent ainsi, puis O ouvre checkout.py, la ligne marquée AO." width="1000" />

### Mode vocal

Le mode vocal vous aide à aller partout dans Clew et à utiliser toutes ses fonctions avec la voix.

<img src="assets/readme/speak.gif" alt="Le mode vocal devant le fichier pricing.py de la boutique de thé : ⇧⌘S, et Clew écoute. « Open receipts » ouvre receipts.py ; à la question de savoir d’où vient le total du reçu, Clew lit sa réponse à voix haute, et un clic sur Questions la montre par écrit, avec les lignes qu’elle cite." width="1000" />

## Langages pris en charge

<picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/languages.dark.svg"><img alt="Rust, Python, Lean 4, Blood, Rattle, TypeScript, JavaScript, Dart, Java, Kotlin, Swift, C, C++, C#, Scala, Ruby, Erlang, Elixir, Haskell, Zig, Go, SQL, Dafny, Solidity, Lua, PHP, LaTeX, Typst" src="assets/readme/languages.svg" width="1000"></picture>

## Contribuer

Clew est jeune, et nous serions ravis d’avoir votre aide. [Ouvrez une issue](https://github.com/RutaTang/Clew/issues) pour signaler un bug ou demander une fonctionnalité, ou [envoyez une pull request](https://github.com/RutaTang/Clew/pulls).

<a href="https://github.com/RutaTang/Clew/graphs/contributors"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/contributors.svg" alt="Les contributeurs de Clew"></a>

<a href="https://github.com/RutaTang/Clew/stargazers"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/star-history.dark.svg"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/star-history.svg" alt="Les étoiles GitHub de Clew au fil du temps" width="410"></picture></a>
<a href="https://github.com/RutaTang/Clew/releases"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/download-history.dark.svg"><img src="https://raw.githubusercontent.com/RutaTang/Clew/readme-charts/download-history.svg" alt="Les téléchargements de Clew au fil du temps" width="410"></picture></a>

## Licence

Clew est publié sous la [licence MIT](LICENSE).
