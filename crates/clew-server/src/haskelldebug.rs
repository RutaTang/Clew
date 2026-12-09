//! `clew-server haskell-debug --ghci <ghci>`: a debug adapter for Haskell,
//! over GHCi's own debugger.
//!
//! GHCi debugs interpreted code: `:break` sets a breakpoint on a module's
//! line, `:trace main` runs the program until one is reached (keeping an
//! evaluation history), and a stop reports where the program is and the
//! bindings in scope — `_` for a value not yet evaluated, which `:print`
//! shows without forcing it. No adapter speaks DAP for it without a patched
//! GHCi, so this one drives GHCi's own prompt: one command at a time, each
//! reply read up to a prompt of the adapter's own.
//!
//! The program is the launched file's `main`, with the launch's arguments
//! (`:set args`). Its source directories come from the project's `.cabal`
//! and `package.yaml` (`-i`); a project whose dependencies GHCi alone cannot
//! see runs under the command `ghci` names instead — `cabal repl`, `stack
//! repl`. Haskell has no call stack to show: the frames are where the program
//! stopped, then the evaluation history behind it. `next` is `:steplocal`,
//! `stepIn` is `:step`; GHCi cannot step out, nor pause a running program,
//! and says so.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use clew_core::framing::read_message;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout};
use tokio::sync::{Mutex, oneshot, watch};

use crate::dapout::Out;

/// GHCi's prompt while the adapter drives it: what ends each reply. A line
/// of its own: a program that set its output line-buffered (hspec does)
/// left a prompt with no newline unwritten, in GHCi's buffer, until the
/// next command — and the adapter waited for it for ever.
const PROMPT: &str = "<<clew-ghci-ready>>\n";

/// What ends GHCi's words on its error stream for one evaluation: a line
/// the adapter has it write there once the expression is answered.
const ERRORS_END: &str = "<<clew-ghci-said>>";

/// How long GHCi's error stream has to bring that line.
const ERRORS_GRACE: Duration = Duration::from_secs(2);

/// GHCi's error stream. It is the program's own — what it writes there is
/// its output, forwarded as it comes — and where GHCi answers an
/// expression it cannot evaluate. While one is being evaluated, what comes
/// is kept for the evaluation instead: "Not in scope: ‘total’", GHCi's
/// answer to a watch, stood in the program's output at every stop, in
/// pieces, and the watch showed nothing.
#[derive(Default)]
struct Errors {
    held: std::sync::Mutex<Option<String>>,
    came: tokio::sync::Notify,
}

impl Errors {
    /// Keep what comes from now on.
    fn hold(&self) {
        *lock(&self.held) = Some(String::new());
    }

    /// What came since [`Self::hold`], up to the line that ends it — `None`
    /// where that line did not come in time, and nothing can be told apart
    /// from the program's own. Nothing is kept after this.
    async fn take(&self) -> Option<String> {
        let ended = |held: &Option<String>| {
            held.as_deref()
                .and_then(|kept| kept.find(ERRORS_END).map(|at| kept[..at].to_string()))
        };
        let wait = async {
            loop {
                let came = self.came.notified();
                if let Some(said) = ended(&lock(&self.held)) {
                    return said;
                }
                came.await;
            }
        };
        let said = tokio::time::timeout(ERRORS_GRACE, wait).await.ok();
        *lock(&self.held) = None;
        said
    }
}

/// Forward GHCi's error stream as the program's, but for what [`Errors`]
/// holds.
async fn forward_errors(
    mut stream: Box<dyn AsyncRead + Unpin + Send>,
    out: Out,
    errors: Arc<Errors>,
) {
    let mut buf = [0u8; 4096];
    let mut text = clew_core::dapwire::Utf8Carry::default();
    loop {
        let n = match stream.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let Some(whole) = text.push(&buf[..n]) else {
            continue;
        };
        let kept = match lock(&errors.held).as_mut() {
            Some(held) => {
                held.push_str(&whole);
                true
            }
            None => false,
        };
        match kept {
            true => errors.came.notify_waiters(),
            false => out.output("stderr", whole).await,
        }
    }
    if let Some(rest) = text.finish() {
        out.output("stderr", rest).await;
    }
}

/// A lock a panic elsewhere has not made unusable.
fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// GHCi's answer on its error stream as one line to show: without where
/// in the typed line it is (`<interactive>:1:1: error:`).
fn error_said(said: &str) -> String {
    said.lines()
        .map(|line| {
            let line = line.trim();
            match line.strip_prefix("<interactive>:") {
                Some(rest) => rest
                    .split_once("error:")
                    .map_or(rest, |(_, after)| after)
                    .trim(),
                None => line,
            }
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// How long GHCi has to start and load the program.
const LOAD_TIMEOUT: Duration = Duration::from_secs(300);

/// How long a command that runs no program code may take.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);

/// Most `:step`s a step out takes before it stops where it got to.
const MAX_STEPS_OUT: usize = 10_000;

/// How long GHCi has to exit once its session is over.
const EXIT_GRACE: Duration = Duration::from_secs(3);

/// Most bytes of one reply kept: a program printing without end between two
/// prompts must not hold the adapter's memory.
const MAX_REPLY: usize = 8 * 1024 * 1024;

/// Run the adapter on this process's stdin/stdout. `ghci` is the command
/// that starts GHCi, its arguments included (`ghci`, `cabal repl`).
pub async fn run(ghci: Vec<String>) -> Result<(), String> {
    serve(ghci, tokio::io::stdin(), tokio::io::stdout()).await
}

/// [`run`], over the given streams.
pub async fn serve<I, O>(ghci: Vec<String>, input: I, output: O) -> Result<(), String>
where
    I: AsyncRead + Unpin + Send + 'static,
    O: AsyncWrite + Unpin + Send + 'static,
{
    let mut adapter = Adapter {
        ghci,
        out: Out::new(output),
        session: None,
        process: None,
        breakpoints: HashMap::new(),
        stop: Arc::new(Mutex::new(None)),
        args: Vec::new(),
        cwd: PathBuf::new(),
        errors: Arc::default(),
    };
    let mut input = BufReader::new(input);
    while let Ok(Some(message)) = read_message(&mut input).await {
        if message["type"] != "request" {
            continue;
        }
        if !adapter.handle(&message).await {
            break;
        }
    }
    adapter.end().await;
    Ok(())
}

/// Where the program stopped: the binding being evaluated, its source
/// span, and the bindings GHCi listed there.
#[derive(Debug, Clone, PartialEq)]
struct Stop {
    name: String,
    path: String,
    line: u64,
    column: u64,
    bindings: Vec<Binding>,
}

/// One `name :: Type = value` GHCi listed.
#[derive(Debug, Clone, PartialEq)]
struct Binding {
    name: String,
    kind: String,
    value: String,
}

/// GHCi itself: its exit code once it has one, and how to stop it.
struct Process {
    exited: watch::Receiver<Option<i32>>,
    kill: Option<oneshot::Sender<()>>,
}

struct Adapter {
    ghci: Vec<String>,
    out: Out,
    session: Option<Arc<Mutex<Ghci>>>,
    process: Option<Process>,
    /// Each file's breakpoints: GHCi's numbers for them.
    breakpoints: HashMap<String, Vec<String>>,
    /// Where the program is stopped, if it is.
    stop: Arc<Mutex<Option<Stop>>>,
    args: Vec<String>,
    /// GHCi's working directory: what the paths it names are relative to.
    cwd: PathBuf,
    /// GHCi's error stream, kept for an evaluation while one runs.
    errors: Arc<Errors>,
}

impl Adapter {
    /// Handle one request; `false` once the session is over.
    async fn handle(&mut self, request: &Value) -> bool {
        let command = request["command"].as_str().unwrap_or("");
        let args = &request["arguments"];
        let answer = match command {
            "initialize" => Ok(json!({
                "supportsConfigurationDoneRequest": true,
                "supportsEvaluateForHovers": true,
                "supportsTerminateRequest": true,
            })),
            "launch" => match self.launch(args).await {
                Ok(()) => {
                    self.out.respond(request, Ok(json!({}))).await;
                    self.out.event("initialized", json!({})).await;
                    return true;
                }
                Err(e) => Err(e),
            },
            "setBreakpoints" => self.set_breakpoints(args).await,
            "configurationDone" => {
                self.out.respond(request, Ok(json!({}))).await;
                self.run_on(":trace main", "breakpoint").await;
                return true;
            }
            "threads" => Ok(json!({ "threads": [{ "id": 1, "name": "main" }] })),
            "continue" | "next" | "stepIn" => {
                let (ghci, reason) = match command {
                    "continue" => (":trace", "breakpoint"),
                    "next" => (":steplocal", "step"),
                    _ => (":step", "step"),
                };
                self.out
                    .respond(request, Ok(json!({ "allThreadsContinued": true })))
                    .await;
                self.run_on(ghci, reason).await;
                return true;
            }
            "stepOut" => {
                let origin = self
                    .stop
                    .lock()
                    .await
                    .as_ref()
                    .map(|at| enclosing(&at.name));
                match origin {
                    Some(origin) => {
                        self.out
                            .respond(request, Ok(json!({ "allThreadsContinued": true })))
                            .await;
                        self.step_out(origin).await;
                        return true;
                    }
                    None => Err("the program is not stopped".into()),
                }
            }
            "pause" => Err("GHCi cannot pause a running program".into()),
            "stackTrace" => self.stack_trace().await,
            "scopes" => self.scopes(args).await,
            "variables" => self.variables(args).await,
            "evaluate" => self.evaluate(args).await,
            "disconnect" | "terminate" => {
                self.out.respond(request, Ok(json!({}))).await;
                return false;
            }
            other => Err(format!("{other} is not supported")),
        };
        self.out.respond(request, answer).await;
        true
    }

    /// Start GHCi, have it load the program with the project's source
    /// directories, and set its arguments.
    async fn launch(&mut self, args: &Value) -> Result<(), String> {
        let program = args["program"]
            .as_str()
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .ok_or("no program to run")?;
        let cwd = args["cwd"]
            .as_str()
            .map(PathBuf::from)
            .or_else(|| program.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        self.cwd = cwd.clone();
        self.args = args["args"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        // A launch configuration may name another GHCi (`cabal repl`).
        let ghci: Vec<String> = match args["ghci"].as_str().filter(|g| !g.trim().is_empty()) {
            Some(command) => command.split_whitespace().map(str::to_string).collect(),
            None => self.ghci.clone(),
        };
        let (program_name, ghci_args) = ghci.split_first().ok_or("no GHCi to run")?;
        let mut command = clew_core::spawn::tokio_command(program_name);
        command
            .args(ghci_args)
            .arg(ignore_dot_ghci(program_name))
            .current_dir(&cwd)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        let mut child = command
            .spawn()
            .map_err(|e| format!("cannot run {program_name}: {e}"))?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(forward_errors(
                Box::new(stderr),
                self.out.clone(),
                self.errors.clone(),
            ));
        }
        let (exit_tx, exited) = watch::channel(None);
        let (kill, killed) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let status = tokio::select! {
                status = child.wait() => status.ok(),
                _ = killed => {
                    let _ = child.kill().await;
                    child.wait().await.ok()
                }
            };
            let _ = exit_tx.send(Some(status.and_then(|s| s.code()).unwrap_or(-1)));
        });
        self.process = Some(Process {
            exited,
            kill: Some(kill),
        });
        let mut ghci = Ghci {
            stdin,
            stdout: BufReader::new(stdout),
        };
        // Our own prompt, and stops on uncaught exceptions; no colours
        // (cabal's GHCi has them), and no warning of modules its package
        // does not list: the source folders put before it are what let
        // breakpoints bind in the library's code.
        ghci.write(&format!(
            ":set prompt \"{}\\n\"\n:set prompt-cont \"\"\n:set -fbreak-on-error\n:set -fdiagnostics-color=never -Wno-missing-home-modules\n",
            PROMPT.trim_end()
        ))
        .await?;
        for _ in 0..4 {
            ghci.reply(LOAD_TIMEOUT).await?;
        }
        let dirs = source_dirs(&cwd);
        if !dirs.is_empty() {
            let list = dirs
                .iter()
                .map(|d| d.to_string_lossy())
                .collect::<Vec<_>>()
                .join(":");
            ghci.command(&format!(":set -i{list}"), COMMAND_TIMEOUT)
                .await?;
        }
        let loaded = ghci
            .command(
                &format!(":load {}", program.to_string_lossy()),
                LOAD_TIMEOUT,
            )
            .await?;
        if !loaded.trim().is_empty() {
            self.out
                .output("console", format!("{}\n", loaded.trim_end()))
                .await;
        }
        if loaded.contains("Failed,") {
            return Err("the program did not compile. See the output".into());
        }
        let quoted: Vec<String> = self.args.iter().map(|a| haskell_string(a)).collect();
        // `:set args` takes them as Haskell would read a command line.
        ghci.command(&format!(":set args {}", quoted.join(" ")), COMMAND_TIMEOUT)
            .await?;
        self.session = Some(Arc::new(Mutex::new(ghci)));
        Ok(())
    }

    fn session(&self) -> Result<Arc<Mutex<Ghci>>, String> {
        self.session
            .clone()
            .ok_or_else(|| "no program is running".to_string())
    }

    /// Replace one file's breakpoints.
    async fn set_breakpoints(&mut self, args: &Value) -> Result<Value, String> {
        let path = args["source"]["path"]
            .as_str()
            .ok_or("a breakpoint needs its file's path")?
            .to_string();
        let lines: Vec<u64> = args["breakpoints"]
            .as_array()
            .map(|bps| bps.iter().filter_map(|bp| bp["line"].as_u64()).collect())
            .unwrap_or_default();
        let session = match self.session() {
            Ok(session) => session,
            Err(_) => {
                let unverified: Vec<Value> = lines
                    .iter()
                    .map(|line| json!({ "verified": false, "line": line, "message": "no program is running" }))
                    .collect();
                return Ok(json!({ "breakpoints": unverified }));
            }
        };
        let module = std::fs::read_to_string(&path)
            .map(|source| module_name(&source))
            .unwrap_or_else(|_| "Main".into());
        let mut ghci = session.lock().await;
        for number in self.breakpoints.remove(&path).unwrap_or_default() {
            let _ = ghci
                .command(&format!(":delete {number}"), COMMAND_TIMEOUT)
                .await;
        }
        let mut numbers = Vec::new();
        let mut answers = Vec::new();
        for line in lines {
            let said = ghci
                .command(&format!(":break {module} {line}"), COMMAND_TIMEOUT)
                .await?;
            match parse_activated(&said) {
                Some((number, at)) => {
                    numbers.push(number);
                    answers.push(json!({ "verified": true, "line": at }));
                }
                None => answers.push(json!({
                    "verified": false, "line": line,
                    "message": said.trim().lines().last().unwrap_or("not set"),
                })),
            }
        }
        self.breakpoints.insert(path, numbers);
        Ok(json!({ "breakpoints": answers }))
    }

    /// Run the program on with `command` in the background: where it stops
    /// — or that it ended — arrives as an event once it does.
    async fn run_on(&self, command: &'static str, reason: &'static str) {
        let Ok(session) = self.session() else {
            return;
        };
        let out = self.out.clone();
        let stop = self.stop.clone();
        tokio::spawn(async move {
            let mut ghci = session.lock().await;
            // No timeout: the program runs as long as it runs.
            let reply = ghci.command(command, Duration::MAX).await;
            let Ok(reply) = reply else {
                *stop.lock().await = None;
                out.terminated(None).await;
                return;
            };
            let (printed, stopped) = parse_stop(&reply);
            if !printed.is_empty() {
                out.output("stdout", printed).await;
            }
            // Stopped at the program's own exit — `exitWith`, a test
            // runner's `exitFailure` — no error to stop at: it ends, with
            // its code. It stopped at `<unknown>`, and then ended "0".
            if stopped
                .as_ref()
                .is_some_and(|at| at.name == "<exception thrown>")
            {
                let named = ghci
                    .command(
                        "show (Unsafe.Coerce.unsafeCoerce _exception :: Control.Exception.SomeException)",
                        COMMAND_TIMEOUT,
                    )
                    .await
                    .unwrap_or_default();
                if let Some(code) = exit_code_of(&named) {
                    let _ = ghci.command(":continue", Duration::MAX).await;
                    *stop.lock().await = None;
                    out.terminated(Some(code)).await;
                    return;
                }
            }
            match stopped {
                Some(at) => {
                    let exception = at.name == "<exception thrown>";
                    *stop.lock().await = Some(at);
                    let reason = if exception { "exception" } else { reason };
                    out.event(
                        "stopped",
                        json!({ "reason": reason, "threadId": 1, "allThreadsStopped": true }),
                    )
                    .await;
                }
                None => {
                    *stop.lock().await = None;
                    // Ended by an exception (`*** Exception: ExitFailure
                    // 1`): its code, not 0.
                    let code = match reply.rfind("*** Exception:") {
                        Some(at) => exit_code_of(&reply[at..]).unwrap_or(1),
                        None => 0,
                    };
                    out.terminated(Some(code)).await;
                }
            }
        });
    }

    /// Step out of the binding the program is stopped in: GHCi has no such
    /// command, so it `:step`s on until it is somewhere outside it — or the
    /// program ends.
    async fn step_out(&self, origin: String) {
        let Ok(session) = self.session() else {
            return;
        };
        let out = self.out.clone();
        let stop = self.stop.clone();
        tokio::spawn(async move {
            let mut ghci = session.lock().await;
            let mut last = None;
            for _ in 0..MAX_STEPS_OUT {
                let Ok(reply) = ghci.command(":step", Duration::MAX).await else {
                    break;
                };
                let (printed, stopped) = parse_stop(&reply);
                if !printed.is_empty() {
                    out.output("stdout", printed).await;
                }
                match stopped {
                    Some(at) if within(&at.name, &origin) => last = Some(at),
                    Some(at) => {
                        last = Some(at);
                        break;
                    }
                    None => {
                        *stop.lock().await = None;
                        out.terminated(Some(0)).await;
                        return;
                    }
                }
            }
            *stop.lock().await = last;
            out.event(
                "stopped",
                json!({ "reason": "step", "threadId": 1, "allThreadsStopped": true }),
            )
            .await;
        });
    }

    /// Where the program stopped, then its evaluation history.
    async fn stack_trace(&self) -> Result<Value, String> {
        let Some(at) = self.stop.lock().await.clone() else {
            return Ok(json!({ "totalFrames": 0, "stackFrames": [] }));
        };
        let mut frames = vec![frame(
            1,
            &at.name,
            &self.absolute(&at.path),
            at.line,
            at.column,
        )];
        let session = self.session()?;
        let history = session
            .lock()
            .await
            .command(":history", COMMAND_TIMEOUT)
            .await?;
        for (i, (name, path, line, column)) in parse_history(&history).into_iter().enumerate() {
            frames.push(frame(
                i as u64 + 2,
                &format!("{name} (earlier)"),
                &self.absolute(&path),
                line,
                column,
            ));
        }
        Ok(json!({ "totalFrames": frames.len(), "stackFrames": frames }))
    }

    async fn scopes(&self, args: &Value) -> Result<Value, String> {
        // Only where the program is stopped has bindings to show.
        let reference = match args["frameId"].as_u64() {
            Some(1) => 1,
            _ => 0,
        };
        Ok(
            json!({ "scopes": [{ "name": "Bindings", "variablesReference": reference, "expensive": false }] }),
        )
    }

    async fn variables(&self, args: &Value) -> Result<Value, String> {
        if args["variablesReference"].as_u64() != Some(1) {
            return Ok(json!({ "variables": [] }));
        }
        let Some(at) = self.stop.lock().await.clone() else {
            return Ok(json!({ "variables": [] }));
        };
        let variables: Vec<Value> = at
            .bindings
            .iter()
            .map(|b| {
                json!({
                    "name": b.name,
                    "value": shown_value(&b.value),
                    "type": b.kind,
                    "variablesReference": 0,
                })
            })
            .collect();
        Ok(json!({ "variables": variables }))
    }

    /// A name is shown as GHCi prints it, unforced (`:print`); anything else
    /// is evaluated — forcing what it needs.
    async fn evaluate(&self, args: &Value) -> Result<Value, String> {
        let expression = args["expression"].as_str().unwrap_or("").trim().to_string();
        if expression.is_empty() || expression.contains('\n') {
            return Err("enter a single line to evaluate".into());
        }
        let session = self.session()?;
        let command = match is_identifier(&expression) {
            true => format!(":print {expression}"),
            false => expression.clone(),
        };
        // What GHCi says of the expression on its error stream is the
        // evaluation's, not the program's: kept, up to a line GHCi is had
        // to write there once it has answered.
        let (reply, said) = {
            let mut ghci = session.lock().await;
            self.errors.hold();
            let reply = ghci.command(&command, COMMAND_TIMEOUT).await;
            let end = ["System.IO.hPutStrLn System.IO.stderr \"", ERRORS_END, "\""].concat();
            let ended = ghci.command(&end, COMMAND_TIMEOUT).await;
            let said = self.errors.take().await;
            (reply.and_then(|reply| ended.map(|_| reply))?, said)
        };
        if let Some(said) = said.as_deref().map(error_said).filter(|s| !s.is_empty()) {
            return Err(said);
        }
        let text = strip_location(&reply);
        if text.contains("error:") {
            return Err(text);
        }
        // `:print x` says `x = value`.
        let value = match text.split_once(" = ") {
            Some((name, value)) if name.trim() == expression => value.to_string(),
            _ => text,
        };
        Ok(json!({ "result": shown_value(&value), "variablesReference": 0 }))
    }

    /// A path GHCi named, made absolute against its working directory.
    fn absolute(&self, path: &str) -> String {
        match Path::new(path).is_absolute() {
            true => path.to_string(),
            false => self.cwd.join(path).to_string_lossy().into_owned(),
        }
    }

    /// The session is over: stop GHCi.
    async fn end(&mut self) {
        if let Some(session) = self.session.take()
            && let Ok(mut ghci) = session.try_lock()
        {
            let _ = ghci.write(":quit\n").await;
        }
        if let Some(process) = &mut self.process {
            let mut exited = process.exited.clone();
            let lingered = tokio::time::timeout(EXIT_GRACE, exited.wait_for(Option::is_some))
                .await
                .is_err();
            if lingered && let Some(kill) = process.kill.take() {
                let _ = kill.send(());
            }
            if !self.out.has_terminated() {
                self.out.terminated(None).await;
            }
        }
    }
}

/// GHCi, driven at its prompt.
struct Ghci {
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Ghci {
    async fn write(&mut self, text: &str) -> Result<(), String> {
        self.stdin
            .write_all(text.as_bytes())
            .await
            .map_err(|e| format!("GHCi is gone: {e}"))?;
        self.stdin
            .flush()
            .await
            .map_err(|e| format!("GHCi is gone: {e}"))
    }

    /// Run `command`; what GHCi said, up to its next prompt.
    async fn command(&mut self, command: &str, limit: Duration) -> Result<String, String> {
        self.write(&format!("{command}\n")).await?;
        self.reply(limit).await
    }

    /// What GHCi says up to its next prompt.
    async fn reply(&mut self, limit: Duration) -> Result<String, String> {
        let read = read_reply(&mut self.stdout);
        match limit {
            Duration::MAX => read.await,
            limit => tokio::time::timeout(limit, read)
                .await
                .map_err(|_| "GHCi did not answer in time".to_string())?,
        }
    }
}

/// What `out` says up to GHCi's next prompt, the prompt left out. At most
/// [`MAX_REPLY`] bytes of it are kept; the prompt is known by the last
/// bytes read, however much came before them. It was looked for at the end
/// of what was kept, so a program that printed more than was kept ran to a
/// prompt that was never seen, and its session waited on it for good.
async fn read_reply<R: AsyncRead + Unpin>(out: &mut R) -> Result<String, String> {
    let prompt = PROMPT.as_bytes();
    let mut said: Vec<u8> = Vec::new();
    // The last bytes read, as many as the prompt is long.
    let mut last: std::collections::VecDeque<u8> =
        std::collections::VecDeque::with_capacity(prompt.len());
    let mut read: usize = 0;
    let mut byte = [0u8; 1];
    loop {
        let n = out
            .read(&mut byte)
            .await
            .map_err(|e| format!("GHCi is gone: {e}"))?;
        if n == 0 {
            return Err("GHCi ended".to_string());
        }
        read += 1;
        if said.len() < MAX_REPLY {
            said.push(byte[0]);
        }
        if last.len() == prompt.len() {
            last.pop_front();
        }
        last.push_back(byte[0]);
        // The prompt ends its line: only there is it looked for.
        if byte[0] == b'\n' && last.iter().eq(prompt) {
            // Those of the prompt's own bytes that were kept are not the
            // reply's.
            said.truncate(said.len().min(read - prompt.len()));
            return Ok(without_colours(&String::from_utf8_lossy(&said)));
        }
    }
}

fn frame(id: u64, name: &str, path: &str, line: u64, column: u64) -> Value {
    let file = Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    json!({
        "id": id,
        "name": name,
        "source": { "path": path, "name": file },
        "line": line,
        "column": column,
    })
}

/// The top-level binding a stop is in: its name up to the first component
/// that is not a module's (`Main.total.s` is in `Main.total`).
fn enclosing(name: &str) -> String {
    let mut kept = Vec::new();
    for part in name.split('.') {
        kept.push(part);
        if !part.starts_with(|c: char| c.is_uppercase()) {
            break;
        }
    }
    kept.join(".")
}

/// Whether the stop named `name` is within the binding `origin`.
fn within(name: &str, origin: &str) -> bool {
    name == origin
        || name
            .strip_prefix(origin)
            .is_some_and(|rest| rest.starts_with('.'))
}

/// A value as GHCi shows it, an unevaluated one (`_`) said so.
fn shown_value(value: &str) -> String {
    match value.trim() {
        "_" => "_ (not evaluated)".to_string(),
        other => other.to_string(),
    }
}

/// What a run printed, and where it stopped — if it did: GHCi says
/// `Stopped in <name>, <file>:<span>`, lists the bindings in scope as
/// `name :: Type = value`, and ends with the span in brackets. The program's
/// own output comes before, a line it had not finished included.
fn parse_stop(reply: &str) -> (String, Option<Stop>) {
    let Some(at) = reply.find("Stopped in ") else {
        return (without_location(reply), None);
    };
    let printed = reply[..at].to_string();
    let rest = &reply[at + "Stopped in ".len()..];
    let mut lines = rest.lines();
    let head = lines.next().unwrap_or("");
    let (name, location) = head.split_once(", ").unwrap_or((head, ""));
    let (path, line, column) = parse_span(location);
    let mut bindings: Vec<Binding> = Vec::new();
    for line in lines {
        if is_location(line) {
            break;
        }
        match parse_binding(line) {
            Some(binding) => bindings.push(binding),
            // A value printed over several lines.
            None => {
                if let Some(last) = bindings.last_mut() {
                    last.value.push('\n');
                    last.value.push_str(line);
                }
            }
        }
    }
    bindings.retain(|b| b.name != "_result");
    let stop = Stop {
        name: name.to_string(),
        path,
        line,
        column,
        bindings,
    };
    (printed, Some(stop))
}

/// `name :: Type = value`.
fn parse_binding(line: &str) -> Option<Binding> {
    let (name, rest) = line.split_once(" :: ")?;
    if name.is_empty() || name.contains(' ') {
        return None;
    }
    let (kind, value) = rest.split_once(" = ").unwrap_or((rest, "_"));
    Some(Binding {
        name: name.to_string(),
        kind: kind.to_string(),
        value: value.to_string(),
    })
}

/// `app/Main.hs:13:11-22` (or `:(7,3)-(8,9)`, a span over lines): the file,
/// line and column it starts at.
fn parse_span(span: &str) -> (String, u64, u64) {
    // The file may hold a colon; the span is what follows its last `.hs:`.
    let Some(at) = span
        .rfind(".hs:")
        .map(|i| i + 3)
        .or_else(|| span.rfind(".lhs:").map(|i| i + 4))
    else {
        return (span.to_string(), 0, 0);
    };
    let path = span[..at].to_string();
    let rest = &span[at + 1..];
    let numbers: Vec<u64> = rest
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect();
    let line = numbers.first().copied().unwrap_or(0);
    let column = numbers.get(1).copied().unwrap_or(1);
    (path, line, column)
}

/// `:history`'s entries (`-1  : Main.total (app/Main.hs:7:11-16)`), latest
/// first.
fn parse_history(history: &str) -> Vec<(String, String, u64, u64)> {
    history
        .lines()
        .filter_map(|line| {
            let (_, entry) = line.split_once(" : ")?;
            let (name, span) = entry.split_once(" (")?;
            let (path, line, column) = parse_span(span.trim_end_matches(')'));
            Some((name.trim().to_string(), path, line, column))
        })
        .collect()
}

/// `Breakpoint 0 activated at app/Main.hs:7:11-16`: its number and line.
fn parse_activated(said: &str) -> Option<(String, u64)> {
    let line = said.lines().find(|l| l.starts_with("Breakpoint "))?;
    let rest = line.strip_prefix("Breakpoint ")?;
    let (number, rest) = rest.split_once(' ')?;
    let (_, span) = rest.split_once(" at ")?;
    let (_, line, _) = parse_span(span);
    Some((number.to_string(), line))
}

/// A run's output as it printed it — spaces and line ends kept — less the
/// `[span]` line GHCi ends a reply with while stopped.
fn without_location(reply: &str) -> String {
    reply
        .split_inclusive('\n')
        .filter(|l| !is_location(l))
        .collect()
}

/// A reply without the `[span]` line GHCi ends it with while stopped.
fn strip_location(reply: &str) -> String {
    reply
        .lines()
        .filter(|l| !is_location(l))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// Whether `line` is the `[file:span]` GHCi prints before its prompt while
/// stopped.
fn is_location(line: &str) -> bool {
    let line = line.trim();
    line.starts_with('[') && line.ends_with(']') && line.contains(".hs:")
}

/// The module a source file declares (`module A.B where`), `Main` for one
/// that declares none.
fn module_name(source: &str) -> String {
    for line in source.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("module ") {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '\''))
                .collect();
            if !name.is_empty() {
                return name;
            }
        }
    }
    "Main".to_string()
}

/// Whether `text` is one Haskell name (`xs`, `s'`, `Data.Map.empty`).
fn is_identifier(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '\'' | '.'))
}

/// The exit code an `ExitCode` exception says (`ExitFailure 3`: 3,
/// `ExitSuccess`: 0); none for another exception.
fn exit_code_of(said: &str) -> Option<i32> {
    if said.contains("ExitSuccess") {
        return Some(0);
    }
    let rest = &said[said.find("ExitFailure")? + "ExitFailure".len()..];
    let digits: String = rest
        .trim_start()
        .trim_start_matches('(')
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    digits.parse().ok()
}

/// A Haskell string literal for `text`, as `:set args` takes them.
fn haskell_string(text: &str) -> String {
    format!("{text:?}")
}

/// The project's Haskell source directories, as `-i` takes them: what its
/// `.cabal` and `package.yaml` files name, then the conventional ones there
/// are.
fn source_dirs(root: &Path) -> Vec<PathBuf> {
    let mut rels: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if clew_core::imports::is_haskell_manifest(&name) {
                rels.push(name);
            }
        }
    }
    rels.push("Main.hs".into());
    let manifests = clew_core::imports::source_manifests(root, &rels);
    let mut dirs: Vec<PathBuf> = Vec::new();
    for (_, named) in &manifests.haskell {
        for dir in named {
            let dir = root.join(dir);
            if dir.is_dir() && !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    for conventional in ["src", "app", "lib"] {
        let dir = root.join(conventional);
        if dir.is_dir() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// GHCi's words without a terminal's colours: under `cabal repl` it
/// colours its history and its messages (`\x1b[1mspec\x1b[0m`), and the
/// stack read them as part of each frame's name.
fn without_colours(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            // Parameters, then the command's letter.
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// GHCi's `-ignore-dot-ghci`, as the program GHCi is started through
/// takes it: cabal's `repl` and stack's `ghci` pass GHCi's own flags on
/// (`--repl-options`, `--ghci-options`), and refused the flag itself
/// ("unrecognized 'repl' option").
fn ignore_dot_ghci(program: &str) -> &'static str {
    let name = Path::new(program)
        .file_stem()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match name.as_str() {
        "cabal" => "--repl-options=-ignore-dot-ghci",
        "stack" => "--ghci-options=-ignore-dot-ghci",
        _ => "-ignore-dot-ghci",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reply ends at the prompt however much a program printed before
    /// it: what is kept is capped, the prompt is still seen, and none of the
    /// prompt is in the reply — where the cap falls inside it, either.
    #[tokio::test]
    async fn a_reply_longer_than_is_kept_still_ends_at_its_prompt() {
        async fn reply_to(printed: usize) -> String {
            let mut out = vec![b'x'; printed];
            out.extend_from_slice(PROMPT.as_bytes());
            out.extend_from_slice(b"after");
            let mut out = out.as_slice();
            let reply = read_reply(&mut out).await.expect("the prompt, seen");
            assert_eq!(out, b"after", "nothing past the prompt is read");
            reply
        }
        assert_eq!(reply_to(0).await, "");
        assert_eq!(reply_to(5).await, "xxxxx");
        // Printed past what is kept: it used to wait for good.
        let long = reply_to(MAX_REPLY + 4096).await;
        assert_eq!(long.len(), MAX_REPLY);
        assert!(long.bytes().all(|b| b == b'x'));
        // What is kept ends inside the prompt, and just before it.
        for short_of in [0, 1, 5, PROMPT.len()] {
            let printed = MAX_REPLY - short_of;
            let reply = reply_to(printed).await;
            assert_eq!(reply.len(), printed, "{short_of} short of the cap");
            assert!(reply.bytes().all(|b| b == b'x'));
        }
        // A stream that ends with no prompt is GHCi gone, not a reply.
        let mut ended: &[u8] = b"no prompt";
        assert_eq!(read_reply(&mut ended).await.unwrap_err(), "GHCi ended");
    }

    /// GHCi's flag through cabal and stack, which pass it on.
    #[test]
    fn ghcis_flag_goes_through_cabal_and_stack() {
        assert_eq!(
            ignore_dot_ghci("/usr/bin/cabal"),
            "--repl-options=-ignore-dot-ghci"
        );
        assert_eq!(ignore_dot_ghci("stack"), "--ghci-options=-ignore-dot-ghci");
        assert_eq!(
            ignore_dot_ghci("/opt/ghc/bin/ghci-9.4.7"),
            "-ignore-dot-ghci"
        );
        assert_eq!(
            without_colours("\x1b[1mspec:total\x1b[0m (test/CartSpec.hs:9:19-27)"),
            "spec:total (test/CartSpec.hs:9:19-27)"
        );
    }

    /// A program's exit, read off the `ExitCode` exception GHCi names.
    #[test]
    fn a_programs_exit_is_read_off_its_exception() {
        assert_eq!(exit_code_of("\"ExitFailure 1\""), Some(1));
        assert_eq!(exit_code_of("*** Exception: ExitFailure 3\n"), Some(3));
        assert_eq!(exit_code_of("\"ExitSuccess\""), Some(0));
        assert_eq!(exit_code_of("\"Prelude.head: empty list\""), None);
    }
    use crate::dapout::testing::Client;

    /// What GHCi answers an expression with on its error stream is said in
    /// a line, without the place in the line typed.
    #[test]
    fn ghcis_errors_are_said_in_a_line() {
        assert_eq!(
            error_said("\n<interactive>:1:1: error: Not in scope: ‘total’\n"),
            "Not in scope: ‘total’"
        );
        assert_eq!(
            error_said(
                "\n<interactive>:5:12: error:\n    parse error (possibly incorrect indentation or mismatched brackets)\n"
            ),
            "parse error (possibly incorrect indentation or mismatched brackets)"
        );
        assert_eq!(
            error_said("<interactive>:1:1: error: [GHC-88464]\n    Variable not in scope: nope\n"),
            "[GHC-88464] Variable not in scope: nope"
        );
        assert_eq!(error_said("\n"), "");
    }

    /// Kept while an expression is evaluated, GHCi's error stream is the
    /// evaluation's up to the line that ends it; any other time, and once
    /// that line has not come, it is the program's.
    #[tokio::test]
    async fn an_evaluations_errors_are_kept_from_the_programs_output() {
        let (mut client, _input, output) = Client::pipes();
        let out = Out::new(output);
        let errors: Arc<Errors> = Arc::default();
        let (mut ghci, stream) = tokio::io::duplex(1024);
        tokio::spawn(forward_errors(Box::new(stream), out, errors.clone()));
        // Everything forwarded so far, the error stream's with it.
        fn forwarded(client: &Client) -> String {
            client
                .seen
                .iter()
                .filter(|m| m["event"] == "output")
                .filter_map(|m| m["body"]["output"].as_str())
                .collect()
        }
        ghci.write_all(b"warming up\n").await.unwrap();
        for _ in 0..25 {
            if forwarded(&client).contains("warming up") {
                break;
            }
            client.gather(Duration::from_millis(200)).await;
        }
        assert!(forwarded(&client).contains("warming up"));
        errors.hold();
        ghci.write_all("\n<interactive>:1:1: error: Not in ".as_bytes())
            .await
            .unwrap();
        ghci.write_all(format!("scope: x\n{ERRORS_END}\n").as_bytes())
            .await
            .unwrap();
        assert_eq!(
            errors.take().await.as_deref().map(error_said).as_deref(),
            Some("Not in scope: x")
        );
        ghci.write_all(b"after\n").await.unwrap();
        for _ in 0..25 {
            if forwarded(&client).contains("after") {
                break;
            }
            client.gather(Duration::from_millis(200)).await;
        }
        let said = forwarded(&client);
        assert!(
            said.contains("after") && !said.contains("Not in scope"),
            "{said}"
        );
    }

    #[test]
    fn ghcis_replies_are_read() {
        let reply = "total Stopped in Main.total.s, app/Main.hs:7:11-16\n_result :: Int = _\nxs :: [Int] = [2,3]\n[app/Main.hs:7:11-16] ";
        let (printed, stop) = parse_stop(reply);
        assert_eq!(printed, "total ");
        let stop = stop.unwrap();
        assert_eq!(
            (
                stop.name.as_str(),
                stop.path.as_str(),
                stop.line,
                stop.column
            ),
            ("Main.total.s", "app/Main.hs", 7, 11)
        );
        assert_eq!(
            stop.bindings,
            [Binding {
                name: "xs".into(),
                kind: "[Int]".into(),
                value: "[2,3]".into()
            }]
        );
        let (printed, stop) = parse_stop("10 [\"a\"]\n");
        assert_eq!((printed.as_str(), stop), ("10 [\"a\"]\n", None));
        // Output split across replies keeps its spaces.
        let (printed, _) = parse_stop("total 10 ");
        assert_eq!(printed, "total 10 ");
        let (printed, _) = parse_stop("done\n[app/Main.hs:7:11-16] ");
        assert_eq!(printed, "done\n");
        assert_eq!(
            parse_span("src/A.hs:(7,3)-(8,9)"),
            ("src/A.hs".into(), 7, 3)
        );
        assert_eq!(
            parse_activated("Breakpoint 2 activated at app/Main.hs:13:11-22\n"),
            Some(("2".into(), 13))
        );
        assert_eq!(
            parse_activated("No breakpoints found at that location.\n"),
            None
        );
        assert_eq!(
            parse_history(
                "-1  : Main.total (app/Main.hs:7:11-16)\n-2  : Main.main (app/Main.hs:13:11-22)\n<end of history>\n"
            ),
            [
                ("Main.total".into(), "app/Main.hs".into(), 7, 11),
                ("Main.main".into(), "app/Main.hs".into(), 13, 11)
            ]
        );
        assert_eq!(
            module_name("{-# LANGUAGE CPP #-}\nmodule Data.Shop (total) where\n"),
            "Data.Shop"
        );
        assert_eq!(module_name("main = pure ()\n"), "Main");
        assert!(is_identifier("xs'") && is_identifier("Data.Map.empty"));
        assert!(!is_identifier("length xs") && !is_identifier("1 + 2"));
        assert_eq!(shown_value("_"), "_ (not evaluated)");
        assert_eq!(enclosing("Main.total.s"), "Main.total");
        assert_eq!(enclosing("Data.Shop.total.go.x"), "Data.Shop.total");
        assert!(within("Main.total.s", "Main.total") && within("Main.total", "Main.total"));
        assert!(!within("Main.totals", "Main.total") && !within("Main.main", "Main.total"));
    }

    /// A Haskell program debugged for real, under GHCi: held at its
    /// breakpoints, where it stopped and its bindings read, names shown
    /// without forcing them and expressions evaluated, run on to its end with
    /// its output. Needs `ghci`.
    #[tokio::test]
    #[ignore = "needs GHC's ghci; run explicitly"]
    async fn a_haskell_program_is_debugged_under_ghci() {
        let dir = clew_core::testutil::TempDir::new("haskell-dbg-project");
        std::fs::create_dir_all(dir.join("app")).unwrap();
        let program = dir.join("app/Main.hs");
        std::fs::write(
            &program,
            "module Main where\n\nimport System.Environment (getArgs)\n\ntotal :: [Int] -> Int\ntotal xs =\n  let s = sum xs\n  in s * 2\n\nmain :: IO ()\nmain = do\n  args <- getArgs\n  let t = total [2, 3]\n  putStrLn (\"total \" ++ show t ++ \" \" ++ show args)\n",
        )
        .unwrap();
        let ghci = clew_core::lsp::store::find_on_path_unresolved("ghci").expect("ghci");
        let (mut client, input, output) = Client::pipes();
        let running = tokio::spawn(serve(
            vec![ghci.to_string_lossy().into_owned()],
            input,
            output,
        ));
        client
            .request("initialize", json!({ "adapterID": "clew" }))
            .await;
        let launch = client
            .send(
                "launch",
                json!({ "program": program.to_string_lossy(), "args": ["a b", "c"], "cwd": dir.to_string_lossy() }),
            )
            .await;
        let launched = client.answer(launch).await;
        assert_eq!(launched["success"], true, "{launched}: {:?}", client.seen);
        client.event("initialized").await;
        let source = json!({ "path": program.to_string_lossy() });
        let set = client
            .request("setBreakpoints", json!({ "source": source, "breakpoints": [{ "line": 7 }, { "line": 13 }, { "line": 2 }] }))
            .await;
        assert_eq!(set["breakpoints"][0]["verified"], true, "{set}");
        assert_eq!(set["breakpoints"][1]["verified"], true, "{set}");
        assert_eq!(
            set["breakpoints"][2]["verified"], false,
            "no code on line 2: {set}"
        );
        client.request("configurationDone", json!({})).await;

        // Lazily, `t` is wanted first (line 13), then `s` in `total` (7).
        let mut visited = Vec::new();
        let mut saw_xs = false;
        let mut stepped_out = false;
        loop {
            let message = client.event_any(&["stopped", "terminated"]).await;
            if message["event"] == "terminated" {
                break;
            }
            let stack = client.request("stackTrace", json!({ "threadId": 1 })).await;
            let top = &stack["stackFrames"][0];
            assert_eq!(top["source"]["path"], program.to_string_lossy().as_ref());
            let line = top["line"].as_u64().unwrap();
            visited.push(line);
            if line == 7 {
                let scopes = client.request("scopes", json!({ "frameId": 1 })).await;
                let bindings = client
                    .request(
                        "variables",
                        json!({ "variablesReference": scopes["scopes"][0]["variablesReference"] }),
                    )
                    .await;
                let xs = bindings["variables"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|v| v["name"] == "xs")
                    .cloned()
                    .unwrap_or_else(|| panic!("xs in {bindings}"));
                assert_eq!(xs["value"], "[2,3]");
                assert_eq!(xs["type"], "[Int]");
                let shown = client
                    .request("evaluate", json!({ "expression": "xs", "frameId": 1 }))
                    .await;
                assert_eq!(shown["result"], "[2,3]");
                let sum = client
                    .request(
                        "evaluate",
                        json!({ "expression": "length xs + 100", "frameId": 1 }),
                    )
                    .await;
                assert_eq!(sum["result"], "102");
                // A name that is not there, and a line that does not
                // parse: said in the evaluation's answer.
                for (expression, why) in [("nowhere", "ot in scope"), ("length [1,", "parse error")]
                {
                    let seq = client
                        .send(
                            "evaluate",
                            json!({ "expression": expression, "frameId": 1 }),
                        )
                        .await;
                    let refused = client.answer(seq).await;
                    assert_eq!(refused["success"], false, "{expression}: {refused}");
                    assert!(
                        refused["message"].as_str().unwrap().contains(why),
                        "{expression}: {refused}"
                    );
                }
                saw_xs = true;
                // Out of `total`: somewhere not within it.
                client.request("stepOut", json!({ "threadId": 1 })).await;
                let next = client.event_any(&["stopped", "terminated"]).await;
                if next["event"] == "stopped" {
                    let stack = client.request("stackTrace", json!({ "threadId": 1 })).await;
                    let name = stack["stackFrames"][0]["name"]
                        .as_str()
                        .unwrap()
                        .to_string();
                    assert!(!name.starts_with("Main.total"), "out of total: {name}");
                    stepped_out = true;
                } else {
                    stepped_out = true;
                    break;
                }
            }
            client.request("continue", json!({ "threadId": 1 })).await;
            assert!(visited.len() < 10, "{visited:?}");
        }
        assert!(visited.contains(&13) && visited.contains(&7), "{visited:?}");
        assert!(saw_xs);
        assert!(stepped_out, "stepped out of total");
        assert!(
            client.output().contains("total 10 [\"a b\",\"c\"]"),
            "{}",
            client.output()
        );
        // And not in the program's output.
        assert!(
            !client.output().contains("in scope") && !client.output().contains("parse error"),
            "{}",
            client.output()
        );
        client.request("disconnect", json!({})).await;
        assert_eq!(running.await.unwrap(), Ok(()));
    }
}
