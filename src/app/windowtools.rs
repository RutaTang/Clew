//! The window's own tools, lent to clew's Ask agent beside its code tools
//! and the user's MCP servers': with them it can do in the window what it
//! talks about — open a file at a line, go to a symbol's definition, and run
//! any of the window's commands (the command palette's), so "show me the
//! call graph of this" or "take me to where the config is parsed", said or
//! typed, is done rather than described.
//!
//! They run here, in the client, as the MCP tools do (`AgentToolCall` in,
//! `AgentToolResult` out). Opening and showing need no say-so: they only
//! change what is on screen. A command that costs something — a paid pass,
//! starting or stepping the program, another folder opened — or changes
//! what the microphone takes in or where code is sent
//! ([`PaletteCommand::asks_the_agent`]) waits for the user's approval on a
//! card, as an MCP call does.
//!
//! It is the model that tells a thing to do from a question to answer —
//! "I want to know the architecture" names no command, and asks for the
//! Architecture view all the same. One call runs several commands, in the
//! order they were asked for ("open the architecture and go inside src"),
//! and a call marked `done` ends the turn once the window has done it
//! ([`App::end_turn_in_window`]): nothing is written, nothing said — as
//! when a command is run by its name.
//!
//! [`PaletteCommand::asks_the_agent`]: crate::app::palette::PaletteCommand::asks_the_agent

use std::collections::VecDeque;

use clew_protocol::ExternalTool;
use serde_json::{Value, json};

use crate::app::integrations::call_deadline;
use crate::app::prelude::*;
use crate::*;

/// The tools' names, as the model knows them: unlike any of the server's
/// own, and of any MCP server's (those begin `mcp__`).
pub(crate) const OPEN_FILE: &str = "window_open_file";
pub(crate) const GO_TO_SYMBOL: &str = "window_go_to_symbol";
pub(crate) const LIST_COMMANDS: &str = "window_list_commands";
pub(crate) const RUN_COMMAND: &str = "window_run_command";

/// Most symbols a go-to lists when the name is ambiguous.
const MAX_CANDIDATES: usize = 8;

/// A window command the agent asked to run, waiting for the user's
/// approval.
#[derive(Debug, Clone)]
pub struct PendingCommand {
    pub title: String,
    /// When the turn stops waiting for its result.
    pub deadline: std::time::Instant,
    /// The rest of its call: what ran before it, and what waits behind it.
    pub call: Commands,
}

/// What is left of a `window_run_command` call's commands, waiting on what
/// the one before them set going ([`App::window_commands_next`]).
#[derive(Debug, Clone)]
pub struct WaitingCommands {
    pub stream: u64,
    pub call: u64,
    pub commands: Commands,
    /// When they began to wait: not for ever ([`SETTLES_WITHIN`]).
    pub since: std::time::Instant,
}

/// How long the rest of a call's commands waits on the file the one before
/// them opens, before it runs all the same: as long as the rest of things
/// said one after another does.
const SETTLES_WITHIN: std::time::Duration = std::time::Duration::from_secs(10);

/// The commands of one `window_run_command` call, as it is worked through.
#[derive(Debug, Clone, Default)]
pub struct Commands {
    /// The titles still to run, in order.
    pub rest: VecDeque<String>,
    /// What each one run so far came to, as the model is told.
    pub told: Vec<String>,
    /// What was run so far, as the user reads it.
    pub did: Vec<String>,
    /// The turn ends once all of them have run ([`DONE`]).
    pub done: bool,
}

/// What running one command of a call came to ([`App::run_window_command`]).
enum Ran {
    /// Done: what the model is told of it, what the user reads, and what it
    /// set going.
    Did(String, String, Task<Message>),
    /// It waits for the user's approval, on its card.
    Asks(String),
    /// It could not be run, saying why to the model.
    Cannot(String),
}

/// The argument that ends the turn with a window call.
const DONE: &str = "done";

/// [`DONE`], as each tool that acts on the window offers it.
fn done_parameter() -> Value {
    json!({
        "type": "boolean",
        "description": "Set to true when this call does everything the user asked for, so \
                        that nothing is left to say: the turn ends once the window has done \
                        it, with no answer written. Leave it out when you will go on to \
                        answer, or to do more."
    })
}

/// Whether `name` is one of the window's tools.
pub(crate) fn is_window_tool(name: &str) -> bool {
    matches!(name, OPEN_FILE | GO_TO_SYMBOL | LIST_COMMANDS | RUN_COMMAND)
}

/// The window's tools, as an agent turn is offered them.
pub(crate) fn window_tools() -> Vec<ExternalTool> {
    vec![
        ExternalTool {
            name: OPEN_FILE.into(),
            description: "[The user's Clew window] Open a file of the project in the user's \
                          editor — at a line, when given — so they see it. Use it when the \
                          user asks you to open, show or take them to code; it shows the code \
                          to them, while `read` shows it to you."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "The file, relative to the project root."
                    },
                    "line": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "The 1-based line to show and mark."
                    },
                    DONE: done_parameter()
                },
                "required": ["path"]
            }),
        },
        ExternalTool {
            name: GO_TO_SYMBOL.into(),
            description: "[The user's Clew window] Open the definition of a function, type, \
                          method or other symbol of the project, by name, in the user's \
                          editor. When several share the name, the first is opened and the \
                          rest are listed — call it with `file` to pick one."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "The symbol's name, as written in the code."
                    },
                    "file": {
                        "type": "string",
                        "description": "Only a definition in this file (relative path)."
                    },
                    DONE: done_parameter()
                },
                "required": ["name"]
            }),
        },
        ExternalTool {
            name: LIST_COMMANDS.into(),
            description: "[The user's Clew window] List the commands the user's window \
                          offers right now — its command palette: views and graphs, panels, \
                          sidebar tabs, what can be done at the caret, the debugger's \
                          controls, the theme — with their shortcuts. Call it before \
                          `window_run_command`."
                .into(),
            parameters: json!({ "type": "object", "properties": {} }),
        },
        ExternalTool {
            name: RUN_COMMAND.into(),
            description: "[The user's Clew window] Run the window's commands, by their \
                          exact titles from `window_list_commands` — to show the user a view \
                          (\"Call Graph\", \"Overview\", \"Architecture\"), a panel or a \
                          sidebar tab, change what is shown, scroll (\"Scroll Down\"), or \
                          act at the caret. Several things asked for at once are several \
                          titles in one call, run one after another in the order given. \
                          Commands that cost something (a paid explain \
                          pass, starting or stepping the program, opening another folder) \
                          ask the user first. A title may also be one of these phrases with \
                          its value: \"go to line 30\", \"go inside <part>\" (into a part \
                          on the Architecture page, opened for it), \"scroll to <symbol>\", \
                          \"scroll to the top\", \"scroll to the bottom\", \"search for \
                          <text>\", \"find <text>\"."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "titles": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "The commands' titles, exactly as listed, in the \
                                        order to run them."
                    },
                    DONE: done_parameter()
                },
                "required": ["titles"]
            }),
        },
    ]
}

/// A string argument of a tool call.
fn arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Whether a call says the turn ends with it ([`DONE`]).
fn ends_turn(args: &Value) -> bool {
    args.get(DONE).and_then(Value::as_bool).unwrap_or(false)
}

/// The commands a `window_run_command` call names, in order: its `titles`
/// — or the one `title` a model that knew the tool by its older shape
/// gives.
fn titles(args: &Value) -> VecDeque<String> {
    let listed = args
        .get("titles")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    listed
        .chain(arg(args, "title"))
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map(str::to_string)
        .collect()
}

/// Names in a sentence for the model: “a”, “b”.
fn quoted(names: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    names
        .into_iter()
        .map(|name| format!("“{}”", name.as_ref()))
        .collect::<Vec<_>>()
        .join(", ")
}

impl App {
    /// What a turn is told beside words that were said aloud, where
    /// nothing in them named a command (`App::heard_command`): that it is
    /// the model's to tell what is meant — something to do in the window,
    /// or a question — and the window's commands as they stand, so that
    /// doing it is one step, not a listing first.
    pub(crate) fn said_aloud_context(&self) -> String {
        let commands = self.palette_commands();
        let titles: Vec<&str> = commands
            .iter()
            // The microphone is the reader's to turn off.
            .filter(|c| !c.is_the_voice_key())
            .map(|c| c.title.as_str())
            .collect();
        format!(
            "### Said aloud\n\
             The user said this to their Clew window, and it was transcribed from speech: a \
             word may be misheard, so read it for what was meant.\n\
             First decide what they want. If the window can show or do it — a view, a page, a \
             panel, a file, a symbol, a setting — do it with the window tools instead of \
             describing it, even where no command is named: “I want to know the \
             architecture” asks for the Architecture view. Several things asked for in one \
             breath are done in the order they were said, in one `{RUN_COMMAND}` call where \
             they are commands. Write nothing before a window call. When the window has then \
             done all that was asked, set `{DONE}` on the last call, and the turn ends there \
             with nothing written or read aloud. Answer in words only what the window cannot \
             show{}.\n\
             The window's commands now, for `{RUN_COMMAND}`:\n{}\n",
            if self.voice.prefs.read_aloud.reads(true) {
                ", and briefly: the answer is read aloud"
            } else {
                ""
            },
            titles.join("; ")
        )
    }

    /// The agent turn on `stream` calls window tool `tool`.
    pub(crate) fn on_window_tool(
        &mut self,
        stream: u64,
        call: u64,
        tool: String,
        args: Value,
    ) -> Task<Message> {
        // Only the turn running now: a call of a stopped one crossed the
        // Cancel on its way, and is done nothing about.
        let live = self.proj.link.agent_stream == Some(stream)
            && self
                .proj
                .ask_turns
                .iter()
                .any(|t| t.stream == stream && t.streaming);
        if !live {
            self.window_tool_result(stream, call, "This turn has ended.".into(), true);
            return Task::none();
        }
        match tool.as_str() {
            OPEN_FILE => self.tool_open_file(stream, call, &args),
            GO_TO_SYMBOL => self.tool_go_to_symbol(stream, call, &args),
            LIST_COMMANDS => {
                let listed = self
                    .palette_commands()
                    .iter()
                    .map(|c| {
                        let mut line = format!("- {}", c.title);
                        if let Some(keys) = &c.keys {
                            line.push_str(&format!(" ({keys})"));
                        }
                        if c.asks_the_agent() {
                            line.push_str(" — asks the user first");
                        }
                        line
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                self.push_window_step(stream, tr!("Listed the window's commands"), None);
                self.window_tool_result(
                    stream,
                    call,
                    format!("The window's commands now:\n{listed}"),
                    false,
                );
                Task::none()
            }
            RUN_COMMAND => self.tool_run_command(stream, call, &args),
            _ => {
                self.window_tool_result(
                    stream,
                    call,
                    format!("`{tool}` is not a tool this turn was given."),
                    true,
                );
                Task::none()
            }
        }
    }

    /// The result of window call `call`, back to the turn.
    fn window_tool_result(&mut self, stream: u64, call: u64, content: String, is_error: bool) {
        let _ = self.send_to_server(clew_protocol::Request::AgentToolResult {
            stream,
            call,
            content,
            is_error,
        });
    }

    /// A step chip for what a window tool did, pointing where it went.
    fn push_window_step(&mut self, stream: u64, title: &str, at: Option<(String, usize)>) {
        if let Some(turn) = self.proj.ask_turns.iter_mut().find(|t| t.stream == stream) {
            turn.steps.push(AgentStep {
                tool: "window".into(),
                title: title.to_string(),
                refs: at
                    .map(|(rel, line)| (rel, Some(line)))
                    .into_iter()
                    .collect(),
                state: StepState::Done,
            });
        }
    }

    fn tool_open_file(&mut self, stream: u64, call: u64, args: &Value) -> Task<Message> {
        let Some(path) = arg(args, "path") else {
            self.window_tool_result(stream, call, "Give the file's `path`.".into(), true);
            return Task::none();
        };
        let line = args
            .get("line")
            .and_then(Value::as_u64)
            .map(|l| (l as usize).max(1));
        // Only a file the project lists: never a path climbing out of it.
        let rel = path.trim_start_matches("./").replace('\\', "/");
        let found = self
            .proj
            .project
            .as_ref()
            .and_then(|p| p.files.iter().find(|f| f.rel == rel))
            .map(|f| f.abs.clone());
        let Some(abs) = found else {
            self.window_tool_result(
                stream,
                call,
                format!(
                    "`{rel}` is not a file of the project. Give a path relative to the \
                     project root, as `search` and `read` show them."
                ),
                true,
            );
            return Task::none();
        };
        let at = match line {
            Some(l) => format!("{rel}:{l}"),
            None => rel.clone(),
        };
        self.push_window_step(
            stream,
            &tr!("Opened `{file}`", file = at),
            Some((rel, line.unwrap_or(1))),
        );
        let opened = self.open_file(abs, line, true);
        let told = format!("Opened {at} for the user.");
        let ended = self.window_call_ran(stream, call, told, &[at], ends_turn(args));
        Task::batch([opened, ended])
    }

    fn tool_go_to_symbol(&mut self, stream: u64, call: u64, args: &Value) -> Task<Message> {
        let Some(name) = arg(args, "name").map(str::to_string) else {
            self.window_tool_result(stream, call, "Give the symbol's `name`.".into(), true);
            return Task::none();
        };
        let file = arg(args, "file").map(|f| f.trim_start_matches("./").replace('\\', "/"));
        let symbols = self.fresh_symbol_index();
        let in_file = |s: &&index::SymbolEntry| file.as_ref().is_none_or(|f| s.rel == *f);
        // Exact first, then regardless of case; definitions in tests last.
        let mut found: Vec<&index::SymbolEntry> = symbols
            .iter()
            .filter(|s| s.name == name)
            .filter(in_file)
            .collect();
        if found.is_empty() {
            found = symbols
                .iter()
                .filter(|s| s.name.eq_ignore_ascii_case(&name))
                .filter(in_file)
                .collect();
        }
        found.sort_by_key(|s| s.is_test);
        let Some(first) = found.first().copied() else {
            self.window_tool_result(
                stream,
                call,
                format!(
                    "No symbol named `{name}`{} in the project's index. `search` for it \
                     instead, then open the file with `{OPEN_FILE}`.",
                    file.as_deref()
                        .map(|f| format!(" in `{f}`"))
                        .unwrap_or_default()
                ),
                true,
            );
            return Task::none();
        };
        let (abs, rel, line) = (first.abs.clone(), first.rel.clone(), first.line);
        let mut content = format!("Opened `{}` ({}) at {rel}:{line}.", first.name, first.kind);
        if found.len() > 1 {
            let others: Vec<String> = found[1..]
                .iter()
                .take(MAX_CANDIDATES)
                .map(|s| format!("- {} ({}) at {}:{}", s.name, s.kind, s.rel, s.line))
                .collect();
            content.push_str(&format!(
                "\nOthers by that name{}:\n{}",
                if found.len() - 1 > MAX_CANDIDATES {
                    format!(" ({} in all)", found.len() - 1)
                } else {
                    String::new()
                },
                others.join("\n")
            ));
        }
        self.push_window_step(
            stream,
            &tr!("Went to `{name}`", name = name),
            Some((rel, line)),
        );
        let opened = self.open_file(abs, Some(line), true);
        let ended = self.window_call_ran(stream, call, content, &[name], ends_turn(args));
        Task::batch([opened, ended])
    }

    fn tool_run_command(&mut self, stream: u64, call: u64, args: &Value) -> Task<Message> {
        let rest = titles(args);
        if rest.is_empty() {
            self.window_tool_result(stream, call, "Give the commands' `titles`.".into(), true);
            return Task::none();
        }
        self.run_window_commands(
            stream,
            call,
            Commands {
                rest,
                done: ends_turn(args),
                ..Commands::default()
            },
        )
    }

    /// Run what is left of call `call`'s commands, one after another, each
    /// as the window stands once the one before it is done — a file it
    /// opens landed first ([`App::window_commands_next`]). One that costs
    /// something waits for the user on its card, the rest behind it
    /// ([`App::on_window_command_answered`]); one that cannot be run ends
    /// them, the model told what ran, what did not, and why.
    fn run_window_commands(
        &mut self,
        stream: u64,
        call: u64,
        mut commands: Commands,
    ) -> Task<Message> {
        let mut tasks = Vec::new();
        while let Some(title) = commands.rest.pop_front() {
            match self.run_window_command(stream, call, &title) {
                Ran::Did(told, did, task) => {
                    commands.told.push(told);
                    commands.did.push(did);
                    tasks.push(task);
                    // What it set going is not there yet — a file on its
                    // way to the pane: the next is of that file, and waits
                    // for it. Run at once, "Go to Line 30" after a jump to
                    // a function elsewhere went to line 30 of the file open
                    // before.
                    if !commands.rest.is_empty() && self.window_settling() {
                        self.proj.link.window_waiting = Some(WaitingCommands {
                            stream,
                            call,
                            commands,
                            since: std::time::Instant::now(),
                        });
                        return Task::batch(tasks);
                    }
                }
                Ran::Asks(title) => {
                    self.proj.link.window_pending.insert(
                        (stream, call),
                        PendingCommand {
                            title,
                            deadline: call_deadline(),
                            call: commands,
                        },
                    );
                    self.reveal_ask();
                    tasks.push(self.settle_waiting_answers());
                    tasks.push(self.ask_to_bottom());
                    return Task::batch(tasks);
                }
                Ran::Cannot(why) => {
                    let told = self.cut_short(commands, why);
                    self.window_tool_result(stream, call, told, true);
                    return Task::batch(tasks);
                }
            }
        }
        let told = commands.told.join(" ");
        tasks.push(self.window_call_ran(stream, call, told, &commands.did, commands.done));
        Task::batch(tasks)
    }

    /// Whether what a command set going is still on its way: a file to
    /// the pane in front, or a search of the project.
    fn window_settling(&self) -> bool {
        self.proj.link.pane_pending[self.proj.active].is_some() || self.proj.search.running
    }

    /// The rest of a window call's commands, run once what the one before
    /// them set going is there — after every update, as the rest of things
    /// said one after another is ([`App::said_next`]) — or has not come for
    /// too long. Its turn ended meanwhile, they are dropped.
    pub(crate) fn window_commands_next(&mut self) -> Option<Task<Message>> {
        let waiting = self.proj.link.window_waiting.as_ref()?;
        if self.window_settling() && waiting.since.elapsed() <= SETTLES_WITHIN {
            return None;
        }
        let waiting = self.proj.link.window_waiting.take()?;
        let live = self.proj.link.agent_stream == Some(waiting.stream)
            && self
                .proj
                .ask_turns
                .iter()
                .any(|t| t.stream == waiting.stream && t.streaming);
        live.then(|| self.run_window_commands(waiting.stream, waiting.call, waiting.commands))
    }

    /// What the model is told of a call that stopped short at `why`: what
    /// ran before, and what was left not run.
    fn cut_short(&self, commands: Commands, why: String) -> String {
        let mut told = commands.told;
        told.push(why);
        if !commands.rest.is_empty() {
            told.push(format!("Not run after it: {}.", quoted(&commands.rest)));
        }
        told.join(" ")
    }

    /// A window call did what it was for: the model is told so (`told`) —
    /// or, the call marked as all that was asked (`done`), the turn ends
    /// here ([`App::end_turn_in_window`]), `did` said of it.
    fn window_call_ran(
        &mut self,
        stream: u64,
        call: u64,
        told: String,
        did: &[String],
        done: bool,
    ) -> Task<Message> {
        if done {
            return self.end_turn_in_window(stream, did);
        }
        self.window_tool_result(stream, call, told, false);
        Task::none()
    }

    /// The window has done all the user asked for, and the model said so
    /// (`done` on its call): the turn ends here, as a command run by its
    /// name ends — nothing written under the question, nothing read aloud,
    /// no answer marked to be read; the status line and, for what was said
    /// aloud, the pill say what was done (`did`). The server's turn, waiting
    /// on the call's result, is stopped instead of answered: the model is
    /// asked nothing more.
    pub(crate) fn end_turn_in_window(&mut self, stream: u64, did: &[String]) -> Task<Message> {
        let Some(turn) = self
            .proj
            .ask_turns
            .iter_mut()
            .find(|t| t.stream == stream && t.streaming)
        else {
            return Task::none();
        };
        turn.extras.window_did = true;
        let (question, spoken) = (turn.question.clone(), turn.spoken);
        let _ = self.send_to_server(clew_protocol::Request::Cancel { id: stream });
        let ended = self.on_agent_turn_ended(stream, clew_protocol::StreamOutcome::Done);
        if !did.is_empty() {
            let did = did.join(", ");
            self.status = tr!("“{text}” → {command}", text = question, command = did);
            if spoken {
                self.voice.hear(crate::app::voice::Heard {
                    text: question,
                    outcome: crate::app::voice::HeardOutcome::Ran(did),
                });
            }
        }
        ended
    }

    /// Run the command `title` names for call `call`: a command of that
    /// exact title, or one the words plainly name; else a phrase with a
    /// value, as the user says one.
    fn run_window_command(&mut self, stream: u64, call: u64, title: &str) -> Ran {
        let commands = self.palette_commands();
        // Its exact title; or, failing that, one the words plainly name —
        // not one of several named alike, on a guess.
        let named = match commands.iter().position(|c| c.title == title) {
            Some(i) => crate::app::palette::Named::One(i),
            None => crate::app::palette::command_named(title, &commands),
        };
        if let crate::app::palette::Named::Alike(alike) = &named {
            return Ran::Cannot(format!(
                "More than one command has that name: {}. Call `{RUN_COMMAND}` again with one of these titles, as written.",
                quoted(alike.iter().map(|&i| &commands[i].title))
            ));
        }
        let command = match named {
            crate::app::palette::Named::One(i) => Some(&commands[i]),
            _ => None,
        };
        let Some(command) = command else {
            // No command of that title: a phrase with a value, as the user
            // says one — "go to line 30", "go inside src", "scroll to the
            // bottom", "search for quantity" — but for what spends on a
            // model, which the turn itself does better.
            return match self.spoken_as(title, false) {
                Some((crate::app::spoken::Done::Did(did), task)) => {
                    self.push_window_step(stream, &tr!("Ran {command}", command = did), None);
                    Ran::Did(format!("Did “{title}”: {did}."), did, task)
                }
                Some((crate::app::spoken::Done::Cannot(why), _)) => Ran::Cannot(why),
                None => Ran::Cannot(format!(
                    "The window has no command “{title}” now. Call `{LIST_COMMANDS}` for \
                     the titles it offers."
                )),
            };
        };
        let title = command.title.clone();
        // What the user reads: the title as the palette shows it.
        let shown = command.shown().to_string();
        let (mark, does) = command.cost();
        if !command.asks_the_agent() {
            self.push_window_step(stream, &tr!("Ran {command}", command = shown), None);
            let task = self.run_palette(&title);
            return Ran::Did(format!("Ran “{title}”."), shown, task);
        }
        // Costly: the user says so first, on a card.
        let Some(turn) = self
            .proj
            .ask_turns
            .iter_mut()
            .find(|t| t.stream == stream && t.streaming)
        else {
            return Ran::Cannot("This turn has ended.".into());
        };
        turn.extras
            .step_ids
            .insert(format!("window:{call}"), turn.steps.len());
        turn.steps.push(AgentStep {
            tool: "window".into(),
            title: tr!("Run {command}", command = shown),
            refs: Vec::new(),
            state: StepState::Waiting,
        });
        turn.extras.approvals.push(Approval {
            key: ApprovalKey::Window { call },
            mark: Some(mark),
            title: tr!("Run “{command}”?", command = shown),
            detail: tr!(
                "{effect} Clew asks before anything that runs code or costs money.",
                effect = does
            ),
            options: vec![
                ApprovalOption {
                    id: "once".into(),
                    label: tr!("Run It").into(),
                    allows: true,
                    always: false,
                },
                ApprovalOption {
                    id: "deny".into(),
                    label: tr!("Don't Run").into(),
                    allows: false,
                    always: false,
                },
            ],
        });
        self.status = tr!(
            "The agent wants to run “{command}”. Answer it in Ask",
            command = shown
        );
        Ran::Asks(title)
    }

    /// The user answered the card of window call `call`: allowed, its
    /// command runs and the ones asked for after it follow; declined, they
    /// are not run either — and where the call was all that was asked, the
    /// turn ends there: the model has nothing to add to a no.
    pub(crate) fn on_window_command_answered(
        &mut self,
        stream: u64,
        call: u64,
        allowed: bool,
    ) -> Task<Message> {
        let Some(pending) = self.proj.link.window_pending.remove(&(stream, call)) else {
            return Task::none();
        };
        let id = format!("window:{call}");
        if std::time::Instant::now() >= pending.deadline {
            self.set_step_state(stream, &id, StepState::Failed);
            self.status =
                tr!("That command waited too long for an answer, so the agent went on without it")
                    .into();
            return Task::none();
        }
        let mut commands = pending.call;
        if !allowed {
            self.set_step_state(stream, &id, StepState::Failed);
            if commands.done {
                let ended = self.end_turn_in_window(stream, &[]);
                self.status = tr!(
                    "Didn't run {command}",
                    command = crate::i18n::lookup(&pending.title).trim_end_matches('…')
                );
                return ended;
            }
            let told = self.cut_short(
                commands,
                "The user declined to run this command. Do not ask for it again in this \
                 answer; go on without it."
                    .into(),
            );
            self.window_tool_result(stream, call, told, true);
            return Task::none();
        }
        self.set_step_state(stream, &id, StepState::Done);
        let shown = self
            .palette_commands()
            .iter()
            .find(|c| c.title == pending.title)
            .map(|c| c.shown().to_string());
        let Some(shown) = shown else {
            self.set_step_state(stream, &id, StepState::Failed);
            let told = self.cut_short(
                commands,
                format!(
                    "“{}” can no longer be run: the window changed while it waited.",
                    pending.title
                ),
            );
            self.window_tool_result(stream, call, told, true);
            return Task::none();
        };
        commands.told.push(format!("Ran “{}”.", pending.title));
        commands.did.push(shown);
        let ran = self.run_palette(&pending.title);
        let rest = self.run_window_commands(stream, call, commands);
        Task::batch([ran, rest])
    }
}
