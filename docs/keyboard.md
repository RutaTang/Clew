# Keyboard

**English** · [简体中文](keyboard.zh-CN.md)

Everything Clew does is also a keystroke away (on Linux and Windows, **⌘** is **Ctrl**): **⌘⇧P** opens the command palette, where you can search for any command — the graphs, the sidebar's views and panels, what the right-click menu does at the cursor, the debugger's controls, the theme — and run it with Enter. Typing `>` in the file finder (⌘P) does the same, and **⌘/** lists the shortcuts, with a filter that finds one by its name or its keys. **⌘J** puts a short code of letters on every button and row on screen — the sidebar's files, the strip's tools, a dialog's buttons — and typing a code presses it, as a click would; the command bar also lists what is on screen by name. Every place that takes the keys has a code too: each search and input box, and, larger and in its middle, the code, the file tree and the terminal. In the tree, the arrow keys walk it (→ opens a folder, ← closes it, Enter reads a file). **Tab** goes from one input box to the next, and nowhere else; in the terminal it is the shell's. In a menu, ↑ and ↓ walk the rows and Enter picks one. Or say it: **⌘⇧S** listens for a command or a question (see [Voice](voice.md)).

## Reading keys

With the keys on the code, Vim's reading keys work as they are — no mode to turn on, and nothing that changes a file.

| Keys | What they do |
| --- | --- |
| **h j k l**, **w b e**, **0 ^ $**, **gg G** | Move by a character or a line, a word, to the line's ends, to the file's |
| **{ }**, **%** | The blank line before or after; the bracket that pairs with the one at the cursor |
| **5j**, **30G** | A number first repeats a move, or names the line to go to |
| **zt zz zb** | Put the cursor's line at the top, the middle or the bottom of the view |
| **s** | Puts a letter or two on every word in view; type them to jump there |
| **/**, **n N**, **\* #** | Find in File: type, Enter, then step through the matches from the code; **\*** finds the word at the cursor |
| **v**, **V**, **y**, **yy** | Select from the cursor, or whole lines; copy the selection, or the line |
| **⌘A**, **⌘C** | Select the whole file; copy the selection |
| **gd gr gi gy gc ge**, **K** | Definition, references, implementation, type, call hierarchy, expansion; what the word is |
| **za zR zM** | Fold here, open every fold, close every fold |

On a Mac, **⌃d** and **⌃u** scroll half a page, **⌃f** and **⌃b** a whole one, and **⌃o** and **⌃i** go back and forward. On Linux and Windows, where Ctrl is the command key, use Page Up and Page Down, and **Alt+←** and **Alt+→**.

## Data Files

Many files open as what they hold, in place of their text:

| Opens as | Files |
| --- | --- |
| A table | CSV, TSV, Excel (`.xlsx`), Parquet, SQLite databases, logs, `.env` files, lock files, and AI models (`.onnx`, `.safetensors`, `.gguf`, `.pt`, `.npy`) |
| A tree | JSON, YAML, TOML, and the files in a `.zip`, `.tar.gz` or other archive |
| A diagram | The tables a `.sql` script creates, the jobs of a CI workflow, the services of a Docker Compose file, the steps of an ONNX model, and Mermaid (`.mmd`) |
| A page | Markdown, as GitHub shows it, with its formulas typeset: `$…$` in a line of text, `$$…$$`, a block fenced as `math` and an environment such as `\begin{align}` on a line of their own |

The switch among the buttons at the top right shows the file another way, or as its text, and the next file of that kind opens the way you left this one. JSON Lines opens as a table where its records are alike, and as a tree otherwise. A LaTeX or a Typst file opens as its text, and the switch shows it as a page.

| Keys | What they do |
| --- | --- |
| **h j k l** or the arrow keys | Move by a cell. In a tree, **→** opens a row and **←** closes it |
| **⇧** with an arrow key | Select the cells you pass |
| **0 $**, **g G** | The first and last column; the first and last row |
| **Enter** | In a tree, open or close the row; with **⇧**, everything inside it too. In a `.env` file, show or hide the value |
| **/**, **n N** | Find, then step through the matches |
| **⌘A**, **⌘C**, **y** | Select the whole table; copy what is selected, ready to paste into a spreadsheet |

Click a column's name to sort by it, again to sort the other way, and once more for the file's own order. Drag a column's edge to change its width, or double-click the edge to fit what is in it.

In a `.env` file the values that may be secret are hidden: click one to show it, and again to hide it. Copying a hidden value copies the value itself.

In a diagram, drag to move about and scroll to zoom. Click a card to see what it is joined to, and click it again to go to it: in the text, in the tree, or in the rows of its table. The arrow keys pick the card beside it.

A page scrolls with the arrow keys, **Space** and **⇧Space**, Page Up and Page Down, Home and End, and so does a PDF, where **30G** goes to page 30. **⌘F** goes to the paragraph of a page that has the match. A press on a paragraph is where you are in the file: the margin follows it, and the text opens there.

A log opens at its end, and follows what is written to it while the end is in view.

## A Document and Its PDF

On a Mac, the PDF that **Run** makes of a LaTeX or a Typst document opens beside its source, and the two go together. **Sync Code and PDF**, the two arrows among the buttons at the top right, turns that off and on again, and Clew remembers which.

| What you do | What happens |
| --- | --- |
| Click in the code, move there with the keys, or click a paragraph of its page | The PDF goes to where it is printed, with the word marked |
| Click a word of the PDF | The code goes to where it is written, with the word marked. You stay in the PDF |
| **⌘**-click a word of the PDF, or right-click it and choose **Go to Source** | You are taken to the code, at that word |
| Right-click in the code and choose **Go to PDF** | The PDF opens beside it, at that place |

The last two work with Sync off too.

A place is found by the words around it, so there is nothing to set up: no SyncTeX file, and a PDF made elsewhere, or before your last changes, is followed as well. What is printed nowhere, such as a package's settings, leaves the PDF where it is. On Linux and Windows the PDF opens in your PDF app, and the two are not kept together.

## Windows

**⌘N** opens another window beside the one in front, and **⌘W** closes one. Each window holds one folder: a folder opened where one is open already gets a window of its own, and a folder that is open already brings its window forward. To open another folder in the same window, close the folder first (Close Folder in the command palette).
