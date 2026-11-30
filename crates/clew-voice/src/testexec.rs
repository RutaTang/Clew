//! The `clew-speak` stand-ins the tests write: shell scripts, written whole
//! and run once before a test starts one.
//!
//! Running a file just written can fail on Linux with `ETXTBSY` ("Text file
//! busy"): a child that another thread of the suite forked while the script
//! was still open for writing inherited that descriptor, and until the child
//! execs (closing it) the kernel will not run the file. The window is a
//! moment, met now and then in a parallel suite; it is waited out here, not
//! met by the code under test, where it read as a `clew-speak` that would not
//! start.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The word a stand-in exits on at once: run with it to settle, it does
/// nothing a test would see (a stand-in that records each start does not
/// record this one).
const WARM_UP: &str = "--clew-warm-up";

/// Write `script` — a `#!/bin/sh` script — to `path` as an executable
/// stand-in, and run it once with [`WARM_UP`] until it runs.
pub(crate) fn write_stand_in(path: &Path, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    let body = script.strip_prefix("#!/bin/sh\n").unwrap_or(script);
    let text = format!("#!/bin/sh\n[ \"$1\" = {WARM_UP} ] && exit 0\n{body}");
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let ran = Command::new(path)
            .arg(WARM_UP)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        match ran {
            Ok(_) => return,
            Err(e)
                if e.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => panic!("{} does not run: {e}", path.display()),
        }
    }
}
