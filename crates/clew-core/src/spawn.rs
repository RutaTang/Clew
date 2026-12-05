//! The commands every child process of Clew is started from.
//!
//! On Windows, Clew's window is a GUI program (in a release build), with no
//! console of its own. A console program it starts — git, a language server,
//! a debug adapter, its own `clew-server` — would be handed a console window
//! of its own by the system, flashing up on the screen for every `git` call.
//! Each is started without one (`CREATE_NO_WINDOW`): it still has a console,
//! which whatever it starts in turn shares, but no window ever shows it. On
//! every other system these are the plain commands.

use std::ffi::OsStr;

/// `CREATE_NO_WINDOW`: a console program runs with a console of its own that
/// is never shown.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A [`std::process::Command`] for `program`, which starts no window.
pub fn command(program: impl AsRef<OsStr>) -> std::process::Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    command
}

/// A [`tokio::process::Command`] for `program`, which starts no window.
pub fn tokio_command(program: impl AsRef<OsStr>) -> tokio::process::Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut command = tokio::process::Command::new(program);
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// What tells a tool that the reader of its output shows colours, as a
/// terminal does. Its output piped to Clew, each takes it for a file and
/// writes plain words — Cargo's green `Finished`, a test's `ok`, pytest's
/// and Node's reds and greens all came out black — where a run's output
/// draws the colours a terminal would (`notebook::ansi_spans`).
/// `CLICOLOR_FORCE` is the convention clang, CMake, Zig and others follow;
/// `FORCE_COLOR`, Node's and its runners', Python's own from 3.13, and
/// most libraries'; `PY_COLORS`, pytest's; Cargo has its own. Sixteen
/// colours (`FORCE_COLOR=1`): what the output draws. And a `TERM`, where
/// Clew was started with none (from the Finder, the Dock): a Rust test
/// binary told `--color always` still writes its `ok` plain without a
/// terminal's name to look its colours up by.
const COLOUR_ENV: &[(&str, &str)] = &[
    ("CLICOLOR_FORCE", "1"),
    ("FORCE_COLOR", "1"),
    ("PY_COLORS", "1"),
    ("CARGO_TERM_COLOR", "always"),
    ("TERM", "xterm"),
];

/// Whether the tools Clew runs for the reader are asked for their colours:
/// not where the reader's own environment says none (`NO_COLOR`).
pub fn colours_wanted() -> bool {
    std::env::var_os("NO_COLOR").is_none_or(|no| no.is_empty())
}

/// The variables that ask a run for its colours ([`COLOUR_ENV`]): none
/// where none are wanted ([`colours_wanted`]), and not one the reader's
/// environment already sets, which keeps its value.
pub fn colour_env() -> Vec<(String, String)> {
    if !colours_wanted() {
        return Vec::new();
    }
    COLOUR_ENV
        .iter()
        .filter(|(name, _)| std::env::var_os(name).is_none())
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

/// [`colour_env`], set on `command` — before the run's own variables are,
/// so that those win.
pub fn in_colour(command: &mut std::process::Command) {
    command.envs(colour_env());
}

/// How a program run to its end ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunEnd {
    /// It ran and exited with this code.
    Exited(i64),
    /// It was stopped, and everything it started with it.
    Stopped,
}

/// Run `command` to its end, each line it writes handed to `said` as it
/// comes, with whether it was written to stderr; its input is closed and
/// its output piped here. Blocking; stopped, with everything it started,
/// once `cancel` is set.
pub fn run_streaming(
    mut command: std::process::Command,
    mut said: impl FnMut(&str, bool),
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<RunEnd, String> {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;
    use std::sync::atomic::Ordering;
    use std::time::Duration;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // A group of its own: what it starts runs under it, and stopping it stops all of it.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = spawn_as_a_shell_would(&mut command).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let _job = crate::procgroup::adopt_scoped(&child);
    let (lines_tx, lines) = std::sync::mpsc::channel::<(bool, String)>();
    let readers: Vec<std::thread::JoinHandle<()>> = [
        child
            .stdout
            .take()
            .map(|s| (false, Box::new(s) as Box<dyn std::io::Read + Send>)),
        child
            .stderr
            .take()
            .map(|s| (true, Box::new(s) as Box<dyn std::io::Read + Send>)),
    ]
    .into_iter()
    .flatten()
    .map(|(stderr, stream)| {
        let tx = lines_tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                if tx.send((stderr, line)).is_err() {
                    break;
                }
            }
        })
    })
    .collect();
    drop(lines_tx);
    let status = loop {
        while let Ok((stderr, line)) = lines.try_recv() {
            said(&line, stderr);
        }
        if cancel.load(Ordering::SeqCst) {
            crate::procgroup::kill(child.id());
            let _ = child.kill();
            let _ = child.wait();
            return Ok(RunEnd::Stopped);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if let Ok((stderr, line)) = lines.recv_timeout(Duration::from_millis(100)) {
                    said(&line, stderr);
                }
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    for reader in readers {
        let _ = reader.join();
    }
    while let Ok((stderr, line)) = lines.try_recv() {
        said(&line, stderr);
    }
    Ok(RunEnd::Exited(status.code().map_or(-1, i64::from)))
}

/// Spawn `command` as a shell would run it: a file with no `#!` line of
/// its own (Mill's launcher, a script written without one) is not a
/// program the system starts (`ENOEXEC`), and a shell runs it with `sh`
/// instead — a project's `./mill` ran in a terminal and failed in Clew
/// with "Exec format error".
pub fn spawn_as_a_shell_would(
    command: &mut std::process::Command,
) -> std::io::Result<std::process::Child> {
    match command.spawn() {
        #[cfg(unix)]
        Err(e) if e.raw_os_error() == Some(libc_enoexec()) => {
            let mut sh = std::process::Command::new("sh");
            sh.arg(command.get_program()).args(command.get_args());
            if let Some(dir) = command.get_current_dir() {
                sh.current_dir(dir);
            }
            for (name, value) in command.get_envs() {
                match value {
                    Some(value) => sh.env(name, value),
                    None => sh.env_remove(name),
                };
            }
            sh.stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());
            {
                use std::os::unix::process::CommandExt;
                sh.process_group(0);
            }
            sh.spawn()
        }
        other => other,
    }
}

/// `ENOEXEC`: the file is not one the system knows how to start.
#[cfg(unix)]
const fn libc_enoexec() -> i32 {
    8
}

#[cfg(test)]
mod tests {
    /// The commands run what they name, with what they are given — on
    /// Windows without a window, which changes nothing else.
    #[test]
    fn a_command_runs_its_program() {
        #[cfg(windows)]
        let (program, args) = ("cmd", ["/C", "echo here"]);
        #[cfg(not(windows))]
        let (program, args) = ("/bin/sh", ["-c", "echo here"]);
        let out = super::command(program).args(args).output().unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "here");
    }

    /// A script with no `#!` line runs through `sh`, as a shell runs it.
    #[cfg(unix)]
    #[test]
    fn a_script_without_its_interpreter_runs_as_a_shell_runs_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::testutil::TempDir::new("spawn-no-shebang");
        let script = dir.join("tool");
        std::fs::write(&script, "echo ran \"$1\"\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut said = Vec::new();
        let mut command = super::command(&script);
        command.arg("there");
        let end = super::run_streaming(
            command,
            |line, _| said.push(line.to_string()),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(end, super::RunEnd::Exited(0));
        assert_eq!(said, ["ran there"]);
    }

    /// A run is asked for its colours, as a terminal asks: by the
    /// variables tools read for it — except one the reader's environment
    /// sets already, and none at all where it says `NO_COLOR`.
    #[test]
    fn a_run_is_asked_for_its_colours() {
        let names = |env: Vec<(String, String)>| -> Vec<String> {
            env.into_iter().map(|(name, _)| name).collect()
        };
        {
            let _env = crate::testutil::EnvVars::new()
                .remove("NO_COLOR")
                .remove("CLICOLOR_FORCE")
                .remove("FORCE_COLOR")
                .remove("PY_COLORS")
                .remove("CARGO_TERM_COLOR")
                .remove("TERM");
            assert!(super::colours_wanted());
            assert_eq!(
                super::colour_env(),
                [
                    ("CLICOLOR_FORCE", "1"),
                    ("FORCE_COLOR", "1"),
                    ("PY_COLORS", "1"),
                    ("CARGO_TERM_COLOR", "always"),
                    ("TERM", "xterm"),
                ]
                .map(|(name, value)| (name.to_string(), value.to_string()))
            );
            let mut command = super::command("tool");
            command.env("FORCE_COLOR", "3");
            super::in_colour(&mut command);
            command.env("PY_COLORS", "0");
            let set = |name: &str| {
                command
                    .get_envs()
                    .find(|(key, _)| *key == name)
                    .and_then(|(_, value)| value.map(|v| v.to_string_lossy().into_owned()))
            };
            assert_eq!(set("CARGO_TERM_COLOR").as_deref(), Some("always"));
            assert_eq!(
                set("PY_COLORS").as_deref(),
                Some("0"),
                "the run's own, set after"
            );
        }
        {
            // The reader's own choice of a variable stands.
            let _env = crate::testutil::EnvVars::new()
                .remove("NO_COLOR")
                .set("FORCE_COLOR", "3");
            assert!(!names(super::colour_env()).contains(&"FORCE_COLOR".to_string()));
        }
        let _none = crate::testutil::EnvVars::new().set("NO_COLOR", "1");
        assert!(!super::colours_wanted());
        assert!(super::colour_env().is_empty());
        // Set to nothing, it says nothing.
        let _empty = crate::testutil::EnvVars::new().set("NO_COLOR", "");
        assert!(super::colours_wanted());
    }

    #[tokio::test]
    async fn a_tokio_command_runs_its_program() {
        #[cfg(windows)]
        let (program, args) = ("cmd", ["/C", "echo here"]);
        #[cfg(not(windows))]
        let (program, args) = ("/bin/sh", ["-c", "echo here"]);
        let out = super::tokio_command(program)
            .args(args)
            .output()
            .await
            .unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "here");
    }
}
