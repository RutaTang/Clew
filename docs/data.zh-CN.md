# 你的数据

[English](data.md) · **简体中文**

Clew 把数据放在两个地方，都在你的电脑上：它自己的文件夹，以及项目里的 `.clew`。

## Clew 自己的文件夹

| 系统 | 文件夹 |
| --- | --- |
| macOS | `~/Library/Application Support/clew` |
| Linux | `~/.local/share/clew`，或 `$XDG_DATA_HOME` 下的 `clew` |
| Windows | `%APPDATA%\clew` |

在 macOS 和 Linux 上，只有你的账户能打开它。

| 其中 | 内容 |
| --- | --- |
| `config.toml` | 你的设置，包括 AI 密钥 |
| `cache/` | 每个项目一个文件夹：它的解释、概览、架构、路线图和搜索索引，以及你在其中的提问对话、断点和运行配置 |
| `plugins.toml`、`plugins/` | 你的插件，以及构建插件的工具。插件保存的数据在 `plugins/data/<插件的 id>/` |
| `recent.json`、`connections.toml`、`known_hosts`、`languages.toml` | 你打开过的文件夹、SSH 连接，以及你为各个项目的语言所做的选择 |
| `trust.toml` | 你信任的项目，以及你允许运行的程序 |
| `mcp-oauth.json`、`plugins/tokens.json` | 你在 MCP 服务器和插件所连服务上的登录 |
| `usage.jsonl` | 每次 AI 调用的用量 |
| 其余 | 下载的内容，例如语言服务器、调试器和语音，都可以重新下载 |

## 项目的文件夹

| `.clew` 中 | 内容 | 要提交吗？ |
| --- | --- | --- |
| `bookmarks.json`、`notes.json` | 你的笔记和进度 | 想和团队共享时提交 |
| `lsp.toml`、`launch.json` | 项目的语言服务器和调试配置 | 要 |
| `history.json`、`reading.toml`、`cache/` | 你的阅读轨迹、按哪个平台阅读，以及你的导览 | 不要。Clew 在那里写的 `.gitignore` 已将它们排除 |

通过 SSH 打开的项目，`.clew` 在那台电脑上，其余的在你的电脑上。

## 可以删除什么

- **下载的内容**：随时可以删。
- **`cache/` 中某个项目的文件夹**：解释需要重新生成，会产生 AI 调用费用；其中的对话、断点和运行配置会丢失。
- **Clew 自己的整个文件夹**：一切从头开始，你的设置、密钥和插件也会一并删除。

## 版本

更新 Clew，或退回旧版本，都不会丢失它保存的数据。

- **较新的 Clew** 能读取较旧版本保存的数据。文件换成新格式时，原来的文件会留在旁边，例如 `overview.format-2.json`。
- **较旧的 Clew** 会让较新版本保存的文件保持原样：不使用它，会告诉你，也绝不覆盖它。
- **无法读取的文件** 同样保持原样，由你修复或删除；Clew 能重新生成的除外，例如搜索索引。

0.14.0 之后的每个版本都是如此。更早的版本只对部分文件这样做。

[插件](plugins.zh-CN.md)保存的数据属于插件自己，版本也由它自己管理。
