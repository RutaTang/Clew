# Your Data

**English** · [简体中文](data.zh-CN.md)

Clew keeps your data in two places, both on your computer: its own folder, and `.clew` in a project.

## Clew's Own Folder

| System | Folder |
| --- | --- |
| macOS | `~/Library/Application Support/clew` |
| Linux | `~/.local/share/clew`, or `clew` in `$XDG_DATA_HOME` |
| Windows | `%APPDATA%\clew` |

On macOS and Linux, only your account can open it.

| In it | What it holds |
| --- | --- |
| `config.toml` | Your settings, with your AI keys |
| `cache/` | A folder for each project: its explanations, Overview, Architecture, Roadmap and search index; and your conversations with Ask, breakpoints and run configurations there |
| `plugins.toml`, `plugins/` | Your plugins, and what builds them. What one saves is in `plugins/data/<its id>/` |
| `recent.json`, `connections.toml`, `known_hosts`, `languages.toml` | The folders you opened, your SSH connections, and what you chose for each project's languages |
| `trust.toml` | The projects you trust, and the programs you let run |
| `mcp-oauth.json`, `plugins/tokens.json` | Your sign-ins to MCP servers and to plugins' services |
| `usage.jsonl` | What each AI call used |
| Everything else | Downloads, such as language servers, debuggers and voices. They can be downloaded again |

## A Project's Folder

| In `.clew` | What it holds | Commit it? |
| --- | --- | --- |
| `bookmarks.json`, `notes.json` | Your notes and progress | If you want to share them |
| `lsp.toml`, `launch.json` | The project's language servers and debug configurations | Yes |
| `history.json`, `reading.toml`, `cache/` | Your reading trail, the platform you read for, and your walkthroughs | No. Clew's `.gitignore` there leaves them out |

For a project over SSH, `.clew` is on that computer, and the rest is on yours.

## What You Can Delete

- **The downloads**, at any time.
- **A project's folder in `cache/`.** Its explanations have to be made again, which costs AI calls. Its conversations, breakpoints and run configurations are gone.
- **All of Clew's own folder**, to start as new. Your settings, keys and plugins go with it.

## Versions

You can update Clew, or go back to an older version, without losing what it kept.

- **A newer Clew** reads what an older one kept. When a file takes a new form, the old one stays beside it, as `overview.format-2.json`.
- **An older Clew** leaves what a newer one kept as it is: it goes on without that file, says so, and never writes over it.
- **A file that cannot be read** is left as it is too, for you to mend or delete, unless Clew can make it again, as it can the search index.

This holds for every version after 0.14.0. Earlier ones keep to it for some files only.

What a [plugin](plugins.md) saves is its own, and it keeps track of its own versions.
