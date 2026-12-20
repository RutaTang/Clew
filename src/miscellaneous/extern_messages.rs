//! Messages clew's other crates (clew-core, clew-server, clew-voice) write
//! in English that may reach the screen inside a translated sentence — the
//! `{error}` of "Could not save: {error}". Each is a template, its format
//! arguments named places (`{arg1}` for one the code does not name), so
//! [`crate::i18n::message`] can find the one a message was written from and
//! put its parts into the translation. `i18n`'s tests keep this list in
//! step with those crates' source.

use crate::tr_noop;

/// Every such message, as its crate writes it.
pub(crate) const MESSAGES: &[&str] = &[
    tr_noop!("'{arg1}' not found in archive"),
    tr_noop!("'{binary}' was not found on PATH. To fix this, {arg1}, or choose where it is"),
    tr_noop!(
        "'{tool}' is required to install this server but was not found on PATH. Install it, or choose a server program of your own"
    ),
    tr_noop!("1 unreadable entry (first: {error})"),
    tr_noop!("A doc example is run by rustdoc, with no debugger."),
    tr_noop!("ACP agent `{name}`: {why}"),
    tr_noop!("Built the tests of {name}, but couldn't list them."),
    tr_noop!("CMake could not build {target} (its output is above)."),
    tr_noop!("CMake could not configure the build (its output is above)."),
    tr_noop!("CTest lists no test of {name}: build the project again, then debug it."),
    tr_noop!("CTest's list of tests could not be read."),
    tr_noop!("Cargo built, and reported no program to run."),
    tr_noop!("Cargo could not be started: {why}"),
    tr_noop!("Clew cannot use {other}:// proxies"),
    tr_noop!("Clew has no model to answer with. Add an API key in Clew's settings ({arg1})"),
    tr_noop!(
        "Clew is not open, so the user could not be asked. Ask them to open Clew, then try again."
    ),
    tr_noop!("Clew lost track of this language server after an internal error. Restart it"),
    tr_noop!(
        "Clew needs the user name and password in environment variables ({PERCENT_ENCODING}) because it cannot read proxy passwords from the keychain. It then uses those variables instead of all of the system's proxy settings, so set {arg1}"
    ),
    tr_noop!("EmbeddingGemma is not downloaded. Download it in Settings → Embeddings"),
    tr_noop!("Flutter found no device to run this app on."),
    tr_noop!("GHCi cannot pause a running program"),
    tr_noop!("GHCi is gone: {e}"),
    tr_noop!("Invalid pattern: {e}"),
    tr_noop!("LaTeX wasn't found here. Install TeX Live, MiKTeX or Tectonic."),
    tr_noop!("MCP server `{name}`: {why}"),
    tr_noop!(
        "No Clew window has this project open, so the test run did not start. Ask the user to open {arg1} in Clew, then try again."
    ),
    tr_noop!("No {manifest} was found above {name}, so it has no build to run it."),
    tr_noop!("No {manifest} was found above {name}, so its tests have no project to run in."),
    tr_noop!("Node did not answer in time"),
    tr_noop!("Node did not open its inspector within {arg1} s"),
    tr_noop!("Node's inspector did not answer"),
    tr_noop!("Node's inspector did not answer: {e}"),
    tr_noop!("Node's inspector refused the connection: {arg1}"),
    tr_noop!("Node.js cannot run JSX by itself: add tsx to the project ({add}), then debug again."),
    tr_noop!("Node.js cannot run JSX by itself: add tsx to the project ({add}), then run again."),
    tr_noop!("Node.js exited before its debugger started listening: {said}"),
    tr_noop!(
        "Node.js loads an import only by its file's full name, so it cannot load {import}: add tsx to the project ({add}), then debug again."
    ),
    tr_noop!(
        "Node.js loads an import only by its file's full name, so it cannot load {import}: add tsx to the project ({add}), then run again."
    ),
    tr_noop!(
        "Node.js {major}.{minor} cannot run TypeScript by itself (22.6 and later can): update Node.js or add tsx to the project ({add}), then debug again."
    ),
    tr_noop!(
        "Node.js {major}.{minor} cannot run TypeScript by itself (22.6 and later can): update Node.js or add tsx to the project ({add}), then run again."
    ),
    tr_noop!("Not interpreted (no breakpoints there): {arg1}\n"),
    tr_noop!("Only a Rust program or test is debugged here."),
    tr_noop!("Only a program or a test is debugged here: this task is run, not debugged."),
    tr_noop!("TLS with the proxy {name} failed: {arg1}"),
    tr_noop!("The MCP server failed: {why}"),
    tr_noop!("The build ended before its JVM started under the debugger. See its output."),
    tr_noop!("The build failed."),
    tr_noop!("The build was stopped."),
    tr_noop!("The other {arg1} functions of the cycle, by signature:\n"),
    tr_noop!("The package has no script named {script}."),
    tr_noop!("The project's TypeScript {v} (runs the project's own code)"),
    tr_noop!("The test run did not finish in time."),
    tr_noop!("The tests ended before their host waited for the debugger. See their output."),
    tr_noop!("The tool failed: {content}"),
    tr_noop!(
        "The user did not answer in Clew, so the install was withdrawn. Ask them whether they want it, then try again."
    ),
    tr_noop!("These tests are in more than one program: debug them one at a time."),
    tr_noop!(
        "This build runs its tests where the debugger can't reach them, so they run without it."
    ),
    tr_noop!(
        "This call was not run because at most {MAX_CALLS_PER_STEP} tool calls run per step. Request it again in your next step if you still need it."
    ),
    tr_noop!(
        "This project's tests run by CTest from a CMake build: build it, then run the test again."
    ),
    tr_noop!(
        "This script lists the packages it needs (# /// script), and uv isn't installed to install them, so it runs with the project's Python. Install uv to run it with its own packages."
    ),
    tr_noop!("TypeScript {v} (installed in {place})"),
    tr_noop!("Typst wasn't found here. Install it from typst.app."),
    tr_noop!("WAV format {tag} at {bits} bits is not supported"),
    tr_noop!("When built, there are no tests in {name}."),
    tr_noop!("When built, there is no test named {name}."),
    tr_noop!("Xdebug closed the connection"),
    tr_noop!(
        "Xdebug did not connect within {arg1} s. Is it Xdebug 3, and is it enabled for {arg2}?"
    ),
    tr_noop!("Xdebug did not connect: {e}"),
    tr_noop!(
        "Xdebug is not loaded in {arg1}. Install it (pecl install xdebug, or your system's php-xdebug package) and enable it"
    ),
    tr_noop!("Xdebug refused: {why}"),
    tr_noop!("Xdebug sent <{arg1}> instead of <init>"),
    tr_noop!("Xdebug sent a reply that is not XML: {e}"),
    tr_noop!("Xdebug's control socket broke: {e}"),
    tr_noop!("Xdebug's control socket did not answer: {e}"),
    tr_noop!("Xdebug's control socket said: {e}"),
    tr_noop!("`args` is not a list of strings"),
    tr_noop!("`cwd` must be an absolute path (or start with `~/`)"),
    tr_noop!("`env.{k}` is not a string"),
    tr_noop!("`env` is not a table of strings"),
    tr_noop!("`{arg1}` cannot name a server"),
    tr_noop!("`{arg1}` cannot name an agent"),
    tr_noop!("`{arg1}` was not found. Give its full path, or install it"),
    tr_noop!("`{key}.{k}` is not a string"),
    tr_noop!("`{key}` contains something that is not a string"),
    tr_noop!("`{key}` is not a list of strings"),
    tr_noop!("`{key}` is not a table of strings"),
    tr_noop!("`{method}` was not answered"),
    tr_noop!("`{name}` is not a tool of this session"),
    tr_noop!(
        "`{symbol}` does not appear on line {line1} of {rel}. Pass the line the symbol is on, as shown by read/search/outline"
    ),
    tr_noop!("a TOML string edit must name exactly one key"),
    tr_noop!("a TOML string edit needs a nonempty key name and no entry values"),
    tr_noop!(
        "a TypeScript program needs Node 22.6 or later, which strips its types, but this host has {major}.{minor}. Run its compiled JavaScript instead"
    ),
    tr_noop!("a `{kind}` token, which MCP does not use"),
    tr_noop!("a body that is not JSON: {e}"),
    tr_noop!("a command set by the project must be approved first"),
    tr_noop!("a filter longer than {MAX_LOG_TEXT} bytes"),
    tr_noop!("a header line exceeds {MAX_HEADER_LINE_BYTES} bytes"),
    tr_noop!(
        "a header name contains characters that are not allowed (use letters, digits and !#$%&'*+-.^_`|~). Write each header as `Name: value`"
    ),
    tr_noop!("a message that is not JSON ({e})"),
    tr_noop!("a message without Content-Length"),
    tr_noop!("a name can use only letters, digits, `-` and `_`"),
    tr_noop!("a quote is not closed"),
    tr_noop!(
        "a server name can use only letters, digits, `-` and `_`, up to {MAX_NAME_LEN} characters"
    ),
    tr_noop!("a state directory on its path is a symlink or not a directory"),
    tr_noop!("a text could not be read: {e}"),
    tr_noop!("a {n}-byte message exceeds the {MAX_FRAME_BYTES}-byte limit"),
    tr_noop!("an empty `command`"),
    tr_noop!("an envelope without an `entries` array"),
    tr_noop!("an index must be a whole number"),
    tr_noop!("an object without a numeric `schema_version`"),
    tr_noop!("an offset past {MAX_LOG_SKIP} commits"),
    tr_noop!("an x-mcp-header outside the schema's plain properties"),
    tr_noop!("answered the CONNECT to {authority} with {status_line}: {what}"),
    tr_noop!("answered with address type {other}"),
    tr_noop!("archive contents exceed the unpack size limit, so it was not unpacked"),
    tr_noop!("archive entry {name} has no name, so it was not unpacked"),
    tr_noop!("archive entry {name} is a link, so it was not unpacked"),
    tr_noop!("archive entry {name} is not a plain relative path, so it was not unpacked"),
    tr_noop!("archive entry {name} is of an unsupported kind ({other}), so it was not unpacked"),
    tr_noop!("archive has over {arg1} entries, so it was not unpacked"),
    tr_noop!("bad JSON response: {e}"),
    tr_noop!("bad JSON: {e}"),
    tr_noop!("bad zip: {e}"),
    tr_noop!(
        "both sides speak protocol v{PROTOCOL_VERSION}, but they were built from different protocol sources (client {fingerprint}, server {arg1}). Rebuild or redeploy so they match"
    ),
    tr_noop!("call graph node {i} links to node {bad}, but the graph has {n} nodes"),
    tr_noop!("cannot ask about {rel} because it is a symlink, not a file of the project"),
    tr_noop!("cannot be parsed: {e}"),
    tr_noop!("cannot be read: {e}"),
    tr_noop!("cannot fingerprint the {language} server command: {e}"),
    tr_noop!("cannot install outside the server store"),
    tr_noop!("cannot install outside the store"),
    tr_noop!("cannot list {arg1}: {e}"),
    tr_noop!("cannot listen for Xdebug: {e}"),
    tr_noop!("cannot listen for the node: {e}"),
    tr_noop!("cannot lock the config: {e}"),
    tr_noop!("cannot lock {arg1}: {e}"),
    tr_noop!("cannot make a scratch directory: {last}"),
    tr_noop!("cannot make the staged command executable: {e}"),
    tr_noop!("cannot make {arg1}: {e}"),
    tr_noop!("cannot open {rel}: {e}"),
    tr_noop!("cannot reach Node's inspector: {e}"),
    tr_noop!("cannot reach the JVM's agent: {e}"),
    tr_noop!("cannot read .clew/{rel}: {e}. It was left untouched"),
    tr_noop!("cannot read node's output: {e}"),
    tr_noop!("cannot read the git version from {arg1}"),
    tr_noop!("cannot read {arg1}: {e}"),
    tr_noop!("cannot read {rel} (missing, a symlink, too large, or not text)"),
    tr_noop!("cannot read {rel} (missing, too large, or not text)"),
    tr_noop!("cannot remove a path outside the server store"),
    tr_noop!("cannot resolve path: {e}"),
    tr_noop!("cannot run {arg1}: {e}"),
    tr_noop!("cannot run {program_name}: {e}"),
    tr_noop!("cannot write {arg1}: {e}"),
    tr_noop!("chose a login method Clew did not offer ({other})"),
    tr_noop!(
        "clew's own {what} is missing from the {arg1} install — without it the server would run the project's copy; remove the server and install it again"
    ),
    tr_noop!(
        "clew-server download failed checksum verification (expected {expected}, got {actual})"
    ),
    tr_noop!("clew-speak, which makes embeddings on this computer, is not installed with Clew"),
    tr_noop!("conflicting Content-Length headers"),
    tr_noop!("correct them in its setting ({example}, {PERCENT_ENCODING})"),
    tr_noop!("could not connect to the debug adapter on {addr}: {error}"),
    tr_noop!("could not connect to the embedding model"),
    tr_noop!("could not connect to the keyword spotter"),
    tr_noop!("could not connect to the proxy {arg1}: {e}"),
    tr_noop!("could not connect to the voice"),
    tr_noop!("could not connect to {arg1}"),
    tr_noop!("could not create a staging directory for the install"),
    tr_noop!("could not load the speech model {arg1}: {e}"),
    tr_noop!("could not lock embeddings.json: {e}"),
    tr_noop!("could not lock explain.json: {e}"),
    tr_noop!("could not look up the proxy {host}: {e}"),
    tr_noop!("could not look up {host}: {why}"),
    tr_noop!("could not look up {name}: {e}"),
    tr_noop!("could not probe {arg1}: {e}"),
    tr_noop!("could not reach {authority} (it answered the CONNECT with {status_line})"),
    tr_noop!("could not reach {target} (SOCKS4 code 91, request rejected or failed)"),
    tr_noop!("could not reach {target}: {why}"),
    tr_noop!("could not run {name}: {e}"),
    tr_noop!("could not save the model: {e}"),
    tr_noop!("could not send the request to the embedding model: {e}"),
    tr_noop!("could not start a request thread: {e}"),
    tr_noop!("could not start listening: {e}"),
    tr_noop!("could not start the embedding model: {e}"),
    tr_noop!("could not start the keyword spotter: {e}"),
    tr_noop!("could not start the speaker: {e}"),
    tr_noop!("could not start the speech model: {e}"),
    tr_noop!("could not start the voice: {e}"),
    tr_noop!("could not start {arg1}: {e}"),
    tr_noop!("could not take the CONNECT to {authority} now: {status_line}"),
    tr_noop!(
        "debugpy is not installed on the remote host. Install it there (python3 -m pip install debugpy, or uv pip install debugpy)"
    ),
    tr_noop!(
        "did not look up {name} because the system's resolver is still looking up {arg1} other names"
    ),
    tr_noop!("dotnet could not build {project} (its output is above)."),
    tr_noop!("download failed: {e}"),
    tr_noop!("download {arg1} (SHA-256 {arg2}) into Clew's data directory"),
    tr_noop!("embedding index {idx} appears twice"),
    tr_noop!("embedding index {idx} is out of range"),
    tr_noop!("embedding the query failed ({e}). Use `search` instead"),
    tr_noop!("embedding {idx} contains a value that is not a number or is out of range"),
    tr_noop!("embedding {idx} is empty"),
    tr_noop!("embedding {idx} is not a list of numbers"),
    tr_noop!("embedding {pos} has a non-integer index"),
    tr_noop!("embeddings API error {arg1}: {msg}"),
    tr_noop!(
        "embeddings endpoint redirected to {arg1}, and Clew did not follow the redirect. Set the Base URL in Settings to the real endpoint"
    ),
    tr_noop!("embeddings response exceeded {arg1} MiB, too large to be an answer to this request"),
    tr_noop!("enter a single line to evaluate"),
    tr_noop!("entry {arg1} is not an object"),
    tr_noop!("expected a name after ."),
    tr_noop!("expected {expected} embeddings, got {arg1}"),
    tr_noop!("failed to launch {arg1}: {e}"),
    tr_noop!(
        "file watching is unavailable for {arg1} ({e}). Changes made outside Clew will not appear until you reopen the project"
    ),
    tr_noop!(
        "file watching reported a problem ({first}). Changes made outside Clew may not appear until you reopen the project"
    ),
    tr_noop!("find \"{query}\" (index mismatch)"),
    tr_noop!("find \"{query}\" (no index)"),
    tr_noop!("gave no answer to the user name and password ({how}) and may have refused them"),
    tr_noop!("git blame of {rel}: {e}"),
    tr_noop!("git changes unavailable: {e}"),
    tr_noop!("git could not be started: {e}"),
    tr_noop!(
        "git could not list the tracked files, so ignored files that git tracks may be missing ({e})"
    ),
    tr_noop!("git did not finish within {arg1}s and was stopped"),
    tr_noop!("git exited with status {code}"),
    tr_noop!("git failed: {stderr}"),
    tr_noop!("git history unavailable: {e}"),
    tr_noop!("git was stopped by a signal"),
    tr_noop!("git {version} is too old for Clew (it needs {arg1}.{arg2} or newer)"),
    tr_noop!("git's exit could not be read: {e}"),
    tr_noop!("git's output exceeded {arg1} MiB and it was stopped"),
    tr_noop!("git's output exceeded {limit} bytes and it was stopped"),
    tr_noop!("grew past {arg1} MB while it was being searched, so only part of it was searched"),
    tr_noop!("has both a `command` and a `url`"),
    tr_noop!("hovering does not run methods. Evaluate the expression instead"),
    tr_noop!("image/svg+xml ({arg1} MB, too large)"),
    tr_noop!("install completed but '{arg1}' is missing"),
    tr_noop!("install failed: {e}"),
    tr_noop!("installed pytest but {arg1} still can't import it"),
    tr_noop!("installing the {language} server failed"),
    tr_noop!("invalid Content-Length {v}"),
    tr_noop!("it accepts only {schemes} logins, which Clew does not support"),
    tr_noop!("it could not be asked: {e}"),
    tr_noop!("it did not answer in time"),
    tr_noop!("it is a {other} package"),
    tr_noop!("it is larger than {cap} bytes"),
    tr_noop!("it is not a plain file"),
    tr_noop!("it is not valid UTF-8"),
    tr_noop!("it is null"),
    tr_noop!("it resolves outside the project"),
    tr_noop!("it stopped reading its input (nothing accepted for {limit})"),
    tr_noop!("it threw java.lang.ArithmeticException: / by zero"),
    tr_noop!("it was written by a newer Clew (schema {current}, but this client writes {writing})"),
    tr_noop!("it would be too large to be read again ({size} MiB)"),
    tr_noop!("its `{arg1}` is not a format's number"),
    tr_noop!(
        "its configuration defines a filter driver named {arg1}, which cannot be switched off"
    ),
    tr_noop!(
        "its configuration defines {arg1} filter drivers to switch off, more than the {arg2} that git can handle in reasonable time"
    ),
    tr_noop!("its content is not valid {arg1}"),
    tr_noop!("its contents are not what Clew keeps there"),
    tr_noop!(
        "its filter drivers cannot be switched off because there is no scratch directory ({e})"
    ),
    tr_noop!("its filter drivers cannot be switched off: {e}"),
    tr_noop!("its package is served over {transport}"),
    tr_noop!("larger than {arg1} MB"),
    tr_noop!("launch a .java file, or name the mainClass to run"),
    tr_noop!("left .clew/{rel} untouched instead of overwriting it: {why}"),
    tr_noop!("listing the directory took longer than {arg1}s"),
    tr_noop!("lsp.toml command: {e}"),
    tr_noop!("lsp.toml could not be read"),
    tr_noop!("lsp.toml init_options: {e}"),
    tr_noop!("lsp.toml is not a regular file"),
    tr_noop!("lsp.toml is too large"),
    tr_noop!("lsp.toml was not read because a .clew directory is a symlink"),
    tr_noop!("malformed header line {line}"),
    tr_noop!("method not found: {method}"),
    tr_noop!("missing checksum for the clew-server build ({e})"),
    tr_noop!("more than {MAX_HEADER_LINES} header lines in one message"),
    tr_noop!("needs a `command` or a `url`"),
    tr_noop!("neither an array nor a versioned envelope"),
    tr_noop!("no MCP server `{name}` in the configuration"),
    tr_noop!("no answer in {limit}"),
    tr_noop!("no audio could be made from the text"),
    tr_noop!("no audio in the WAV file"),
    tr_noop!("no changes for {rel} because it is a symlink, not a file of the project"),
    tr_noop!("no clew-server build for '{arg1}' at v{version} protocol {protocol} ({e})"),
    tr_noop!("no control socket {name} here"),
    tr_noop!("no control socket {name}: {e}"),
    tr_noop!("no debug adapter for {other}"),
    tr_noop!("no field {name} there"),
    tr_noop!("no free port for the debugger: {e}"),
    tr_noop!("no history for {rel} because it is a symlink, not a file of the project"),
    tr_noop!(
        "no history for {rel} because that is the project itself. Ask for a file or folder in it"
    ),
    tr_noop!("no hover info for `{symbol}`"),
    tr_noop!("no language server is configured for {language}"),
    tr_noop!("no language server is configured for {language}. Use `search` instead"),
    tr_noop!("no language server support for {rel}"),
    tr_noop!("no local port for the sign-in to come back to: {e}"),
    tr_noop!("no managed server '{arg1}'"),
    tr_noop!("no method {name} takes these arguments"),
    tr_noop!("no method {name} taking {arg1} arguments"),
    tr_noop!("no model folder: {e}"),
    tr_noop!("no outline for {rel} (unsupported language)"),
    tr_noop!("no output name for a single-file artifact"),
    tr_noop!("no phrase to listen for"),
    tr_noop!("no program was named"),
    tr_noop!("no request thread: {e}"),
    tr_noop!("no servers in it"),
    tr_noop!("no speaker or headphones are available"),
    tr_noop!("no speech model at {arg1}"),
    tr_noop!("no text in response (stop reason: {reason})"),
    tr_noop!("no variable or class {class_name} here"),
    tr_noop!("no variable {name} here"),
    tr_noop!("no working directory: {e}"),
    tr_noop!("no {language} language server is configured for this project"),
    tr_noop!("no {what} found for `{symbol}`"),
    tr_noop!("node gave no version: {arg1}"),
    tr_noop!("not JSON: {e}"),
    tr_noop!("not a WAV file"),
    tr_noop!("not a git repository"),
    tr_noop!("not a ws:// address: {url}"),
    tr_noop!("not an array"),
    tr_noop!("not running git in this repository: {why}"),
    tr_noop!("not supported for this language"),
    tr_noop!("not valid JSON: {e}"),
    tr_noop!("nothing to evaluate"),
    tr_noop!("nothing was installed for {language}: {refusal}"),
    tr_noop!("on the remote host: {e}"),
    tr_noop!("only HTTPS URLs are allowed: {url}"),
    tr_noop!("only HTTPS addresses are asked"),
    tr_noop!("only HTTPS download URLs are allowed"),
    tr_noop!("path resolves outside the project"),
    tr_noop!("process {proc} stopped reading stdin (queue overflow), so it was killed"),
    tr_noop!("project root unavailable: {e}"),
    tr_noop!("pulls in {project} project files and {system} system headers"),
    tr_noop!("put them in its setting, as {example}"),
    tr_noop!(
        "pytest isn't installed, and {arg1} has no pip to install it with. Install pytest into it (uv add --dev pytest, or python -m ensurepip first)"
    ),
    tr_noop!(
        "pytest isn't installed, and {arg1} is managed by the system, which won't take packages (PEP 668). Create a virtual environment for the project (python3 -m venv .venv): Clew uses it from then on"
    ),
    tr_noop!("pytest=={PYTEST_VERSION} could not be installed: {last}"),
    tr_noop!("query does not compile: {e}"),
    tr_noop!("read failed: {e}"),
    tr_noop!("read response: {arg1}"),
    tr_noop!("reading git's output failed: {e}"),
    tr_noop!("refused an invalid edit id for {rel}"),
    tr_noop!("refused the CONNECT to {authority}: {status_line}"),
    tr_noop!("refused the CONNECT to {target} (SOCKS4 code {other})"),
    tr_noop!("refused the CONNECT to {target}: {why}"),
    tr_noop!("refused the edit to {rel} because it is too large"),
    tr_noop!("refused the invalid commit id {sha}"),
    tr_noop!("refused the invalid path {rel} ({e})"),
    tr_noop!("refused the invalid ref {base}"),
    tr_noop!("refused the invalid state path {rel}"),
    tr_noop!(
        "refused the state file {rel}, which belongs to project {want} while this server has {arg1} open"
    ),
    tr_noop!("refused to read more than {MAX_BATCH} files in one request"),
    tr_noop!(
        "refused to run this project's lsp.toml command for {language} because it is not approved. Open a {language} file in Clew and approve it there"
    ),
    tr_noop!("refused to start a language server in {folder}: not a folder of the project"),
    tr_noop!(
        "refused {arg1} bytes of input for process {proc} (the limit is {MAX_PROC_INPUT_BYTES}), so the process was stopped"
    ),
    tr_noop!("refused {rel} because it is outside the project"),
    tr_noop!("refused {rel} because it lies outside the project"),
    tr_noop!("refused {rel} because the state file is too large"),
    tr_noop!("registering Clew with the authorization server failed: {arg1}"),
    tr_noop!("request failed: {arg1}"),
    tr_noop!("request failed: {m}"),
    tr_noop!("request timed out"),
    tr_noop!("resolving the native adapter failed"),
    tr_noop!("resolving the {language} server failed"),
    tr_noop!("resolving the {lang} adapter failed"),
    tr_noop!("rustdoc lists no doc example there."),
    tr_noop!("search error: {e}"),
    tr_noop!(
        "server {arg1} is not a plain name. It can use only ASCII letters, digits and . - _ +, must start with a letter or digit, and can be at most {arg2} characters long"
    ),
    tr_noop!("set by the project (.clew/lsp.toml), so there is nothing to install"),
    tr_noop!("stream error: {m}"),
    tr_noop!("stream read: {e}"),
    tr_noop!("tar extract failed: {e}"),
    tr_noop!("the Dart SDK you chose cannot be run: {why}"),
    tr_noop!("the Erlang node exited before its debugger connected. See its output"),
    tr_noop!("the JVM did not answer in time"),
    tr_noop!("the JVM did not say where its debugger listens"),
    tr_noop!("the JVM exited before its debugger started listening"),
    tr_noop!("the JVM exited before its debugger started. See its output"),
    tr_noop!("the JVM is gone"),
    tr_noop!("the JVM is gone: {e}"),
    tr_noop!("the JVM's agent did not complete the handshake: {e}"),
    tr_noop!("the JVM's debug agent gave an unexpected handshake reply"),
    tr_noop!("the JVM's debugger listens at {address}"),
    tr_noop!("the SOCKS proxy {arg1} {why}"),
    tr_noop!("the SOCKS proxy {name} broke off its handshake: {e}"),
    tr_noop!("the SOCKS proxy {name} closed the connection in its handshake"),
    tr_noop!("the Zig toolchain you chose cannot be run: {why}"),
    tr_noop!("the `{name}` tool failed with these arguments. Try different ones, or another tool"),
    tr_noop!("the agent did not answer in time"),
    tr_noop!("the agent needs you to sign in: {how}"),
    tr_noop!("the agent speaks ACP version {arg1}, and Clew speaks {PROTOCOL_VERSION}"),
    tr_noop!("the agent's answer is not valid ACP: {why}"),
    tr_noop!("the archive has no {arg1}"),
    tr_noop!("the archive is damaged: {e}"),
    tr_noop!("the arguments for `{arg1}` are not an object: {other}"),
    tr_noop!("the audio is cut short"),
    tr_noop!("the audio is unreadable: {e}"),
    tr_noop!("the authorization server answered HTTP {status}"),
    tr_noop!("the authorization server does not support PKCE (S256)"),
    tr_noop!("the authorization server has no {key}"),
    tr_noop!("the authorization server's metadata names another issuer ({named}, not {issuer})"),
    tr_noop!("the build stopped unexpectedly"),
    tr_noop!(
        "the clew-speak installed with Clew is older than Clew and cannot listen for the wake phrase"
    ),
    tr_noop!("the clew-speak installed with Clew is older than Clew and cannot run {arg1}"),
    tr_noop!(
        "the client speaks protocol v{protocol}, but this clew-server speaks v{PROTOCOL_VERSION}. Update so both sides match"
    ),
    tr_noop!("the connection failed: {e}"),
    tr_noop!("the connection to Xdebug broke: {e}"),
    tr_noop!("the connection to it broke: {why}"),
    tr_noop!("the connection to the server broke: {error}"),
    tr_noop!(
        "the conversation is too large to send ({arg1} KB). Ask a narrower question or clear the chat"
    ),
    tr_noop!("the current work {other}"),
    tr_noop!("the current work {vs}, uncommitted edits included"),
    tr_noop!("the debug adapter announced an unusable address {token}"),
    tr_noop!("the debug adapter did not report its listening port within {arg1} s"),
    tr_noop!("the debug adapter exited ({status}) before accepting a connection on {addr}"),
    tr_noop!("the debug adapter exited ({status}) before it was ready"),
    tr_noop!("the debug adapter failed: {e}"),
    tr_noop!("the debug adapter listens on {addr}, not on loopback, so Clew did not connect to it"),
    tr_noop!("the debug adapter printed too much before reporting its port"),
    tr_noop!(
        "the deprecated SSE transport is not supported. Use the server's Streamable HTTP URL or its command"
    ),
    tr_noop!("the download could not be opened: {e}"),
    tr_noop!(
        "the download does not match the published {arg1} (its {arg2} is {digest}, not {arg3}), so it was discarded"
    ),
    tr_noop!(
        "the download does not match the published {arg1} ({arg2} bytes, not {bytes}), so it was discarded"
    ),
    tr_noop!("the download is larger than {arg1} should be"),
    tr_noop!("the download is not an archive: {e}"),
    tr_noop!("the download's checksum is {actual}, but {arg1} was expected"),
    tr_noop!("the embedding model answered before it was ready"),
    tr_noop!("the embedding model answered with the wrong number of vectors"),
    tr_noop!("the embedding model could not start: {why}"),
    tr_noop!("the embedding model ended unexpectedly: {why}"),
    tr_noop!("the embedding model returned a vector with invalid values"),
    tr_noop!("the embedding model sent an invalid reply: {e}"),
    tr_noop!("the embedding model stopped answering"),
    tr_noop!("the embedding model took too long to load"),
    tr_noop!("the embedding model's reply could not be read: {e}"),
    tr_noop!("the embeddings request stopped unexpectedly"),
    tr_noop!("the endpoint changed its vector length mid-build ({arg1} then {arg2})"),
    tr_noop!("the endpoint returned no vector"),
    tr_noop!("the endpoint returned vectors of different lengths ({arg1} and {arg2})"),
    tr_noop!("the file at this path was replaced"),
    tr_noop!("the file {e}. It was left untouched, not overwritten"),
    tr_noop!("the install approval is malformed, so Clew did not run the install"),
    tr_noop!(
        "the install changed after it was approved (was .clew/lsp.toml edited?), so Clew did not run it. Review the new prompt and approve that instead"
    ),
    tr_noop!(
        "the install was prepared for version {arg1}, but {version} was requested, so Clew did not run it"
    ),
    tr_noop!("the keyword spotter answered before it was ready"),
    tr_noop!("the keyword spotter could not keep up. This computer may be too busy"),
    tr_noop!("the keyword spotter ended"),
    tr_noop!("the keyword spotter sent an invalid reply: {e}"),
    tr_noop!("the keyword spotter stopped accepting audio"),
    tr_noop!("the keyword spotter stopped answering"),
    tr_noop!("the keyword spotter stopped while starting. It may be damaged"),
    tr_noop!("the keyword spotter took too long to load"),
    tr_noop!("the microphone did not open in time"),
    tr_noop!("the microphone failed: {e}"),
    tr_noop!("the microphone's sample format ({other}) is not supported"),
    tr_noop!("the model answered {p}, not a probability"),
    tr_noop!("the model could not be loaded"),
    tr_noop!("the model could not be loaded: {e}"),
    tr_noop!("the model could not be loaded: {file}: {e}"),
    tr_noop!("the model failed: {e}"),
    tr_noop!("the model has no dict"),
    tr_noop!("the model has no {name}"),
    tr_noop!("the model made no answer"),
    tr_noop!("the model made no answer: {e}"),
    tr_noop!("the model made no vector"),
    tr_noop!("the model made no vectors: {e}"),
    tr_noop!("the model returned an empty answer (stop reason: {reason})"),
    tr_noop!("the model returned empty vectors"),
    tr_noop!("the model runtime could not start: {e}"),
    tr_noop!("the model runtime is missing"),
    tr_noop!("the model runtime is too old"),
    tr_noop!("the model's folder cannot be read: {e}"),
    tr_noop!("the node did not answer in time"),
    tr_noop!("the node did not connect within {arg1} s"),
    tr_noop!("the node did not connect: {e}"),
    tr_noop!("the node is gone"),
    tr_noop!("the node is gone: {e}"),
    tr_noop!(
        "the packages {arg1} lists are not installed on the remote host. Install them there: uv sync --script {arg2}"
    ),
    tr_noop!("the program did not compile. See the output"),
    tr_noop!("the program ended before Xdebug connected. See its output"),
    tr_noop!("the program ended before Xdebug read the command"),
    tr_noop!("the program has ended"),
    tr_noop!("the program is gone"),
    tr_noop!("the program is gone: {e}"),
    tr_noop!("the program is not stopped"),
    tr_noop!("the project: {e}"),
    tr_noop!("the proxy {arg1} answered HTTP 407 (Proxy Authentication Required): {what}"),
    tr_noop!("the proxy {name} answered the CONNECT with over {arg1} KiB of headers"),
    tr_noop!(
        "the proxy {name} began to answer the CONNECT to {authority} with a 407 and broke off ({how}): {what}"
    ),
    tr_noop!("the proxy {name} broke off its answer to the CONNECT to {authority} ({how})"),
    tr_noop!("the proxy {name} closed the connection instead of answering the CONNECT"),
    tr_noop!(
        "the proxy {name} did not answer the CONNECT to {authority} ({arg1}). It may have rejected the user name and password in its setting"
    ),
    tr_noop!("the proxy {name} failed the CONNECT to {authority}: {arg1}"),
    tr_noop!("the proxy {name} failed the CONNECT to {authority}: {how}"),
    tr_noop!("the registry's answer: {e}"),
    tr_noop!("the reply could not be encoded: {e}"),
    tr_noop!("the reply from the keyword spotter could not be read: {e}"),
    tr_noop!("the reply from {arg1} could not be read: {e}"),
    tr_noop!("the response exceeded {arg1} MB"),
    tr_noop!("the response has a line longer than {kib} KiB"),
    tr_noop!("the response headers exceed {arg1} KiB"),
    tr_noop!("the response is not valid HTTP: {e}"),
    tr_noop!("the script's packages could not be installed: {last}"),
    tr_noop!(
        "the semantic index has {dims}-dimensional vectors, but the query embedding has {arg1}. The embedding endpoint changed its output, so rebuild the index"
    ),
    tr_noop!("the semantic index is unusable ({e}). Use `search` instead"),
    tr_noop!("the semantic index {arg1} is not a plain file, so it was ignored"),
    tr_noop!("the semantic index {arg1} is unreadable ({e}) and will be rebuilt"),
    tr_noop!(
        "the semantic index {arg1} is {arg2} MiB, over the {arg3} MiB read limit, so it will be ignored and rebuilt"
    ),
    tr_noop!("the semantic index {arg1} was written by a newer Clew, so it was ignored"),
    tr_noop!("the server answered HTTP {status}"),
    tr_noop!("the server answered HTTP {status}: {body}"),
    tr_noop!("the server asked for something Clew does not support ({arg1})"),
    tr_noop!("the server chose MCP {version}, which Clew does not speak"),
    tr_noop!("the server did not answer in time"),
    tr_noop!("the server does not say where to sign in (no protected resource metadata)"),
    tr_noop!(
        "the server needs you to sign in (HTTP {status}). Go to Settings → Integrations → Sign In"
    ),
    tr_noop!("the server redirected to {arg1}. Configure that URL instead"),
    tr_noop!(
        "the server refused the request (HTTP {status}) because it needs credentials. Add them as a header (such as Authorization) in the server's settings"
    ),
    tr_noop!(
        "the server refused the request (HTTP {status}) because it needs credentials. Add them as a header (such as Authorization) in the server's settings ({detail})"
    ),
    tr_noop!("the server speaks MCP {arg1}, and Clew speaks {arg2} and {arg3}"),
    tr_noop!("the server speaks MCP {arg1}, which Clew does not"),
    tr_noop!("the server's answer is not valid MCP: {why}"),
    tr_noop!("the server's metadata describes another resource ({named})"),
    tr_noop!("the session is ending"),
    tr_noop!("the sign-in came back from another authorization server, so it was rejected"),
    tr_noop!("the sign-in response did not say who sent it, so it was rejected"),
    tr_noop!("the sign-in response does not match the request, so it was rejected"),
    tr_noop!("the sign-in was not finished in the browser in time"),
    tr_noop!("the sign-in was refused: {error}"),
    tr_noop!("the sign-in was refused: {error}: {d}"),
    tr_noop!("the speaker did not open in time"),
    tr_noop!("the speaker failed: {e}"),
    tr_noop!("the speaker's sample format ({other}) is not supported"),
    tr_noop!("the speech model failed: {e}"),
    tr_noop!("the staged command has mode {mode}, not 0500, so Clew did not run it"),
    tr_noop!("the state edit's format does not match the file extension"),
    tr_noop!("the state operation on .clew/{rel} failed unexpectedly"),
    tr_noop!("the state worker is gone: {rel}"),
    tr_noop!("the stream ended inside a message"),
    tr_noop!("the stream opened more than {arg1} tool calls"),
    tr_noop!("the stream sent a line over {arg1} MB"),
    tr_noop!("the streamed response exceeded {arg1} MB"),
    tr_noop!("the task stopped unexpectedly"),
    tr_noop!("the token endpoint gave a malformed {field}"),
    tr_noop!("the tokenizer could not be read: {e}"),
    tr_noop!(
        "the update contains Clew {v}, which is not newer than the running {running}, so it was not installed"
    ),
    tr_noop!("the update declares an unreadable version {candidate}"),
    tr_noop!("the value of header `{name}` contains a line break"),
    tr_noop!("the voice answered before it was ready"),
    tr_noop!("the voice ended unexpectedly"),
    tr_noop!("the voice is not downloaded"),
    tr_noop!("the voice is not running"),
    tr_noop!("the voice sent an invalid reply: {e}"),
    tr_noop!("the voice stopped accepting text: {e}"),
    tr_noop!("the voice stopped while starting. Its model may be damaged"),
    tr_noop!("the voice took too long to load"),
    tr_noop!("the voice took too long to speak"),
    tr_noop!("the voice's audio is unreadable: {e}"),
    tr_noop!("the voice's reply could not be read: {e}"),
    tr_noop!("the xz decoder failed unexpectedly"),
    tr_noop!("the {arg1} highlight query does not compile"),
    tr_noop!("the {arg1} server program you chose cannot be run: {why}"),
    tr_noop!("the {arg1} tool failed unexpectedly"),
    tr_noop!(
        "the {language} language server is not installed. The user can open a {language} file in Clew to install it. Use `search` for now"
    ),
    tr_noop!("the {language} server is not installed"),
    tr_noop!(
        "the {language} server is not installed on this host. It must be installed first, with the user's consent"
    ),
    tr_noop!("the {language} server is set by the project (.clew/lsp.toml)"),
    tr_noop!(
        "the {language} server is set by the project (.clew/lsp.toml), so there is nothing to install"
    ),
    tr_noop!(
        "the {lang} debug adapter speaks DAP over a TCP port on this host, which a remote client cannot reach"
    ),
    tr_noop!("this Python has no pip. Install pytest into it another way (uv add --dev pytest)"),
    tr_noop!(
        "this Python is managed by the system and won't take packages (PEP 668). Create a virtual environment for the project (python3 -m venv .venv): Clew uses it from then on"
    ),
    tr_noop!(
        "this Xdebug cannot pause a running PHP program. It takes no commands while the program runs (supports_async is off), and it has no control socket (Xdebug 3.4 and later, on Linux)"
    ),
    tr_noop!("this build of Clew ships no clew-server named {asset}"),
    tr_noop!(
        "this project's lsp.toml init_options for {language} are not approved, so they were not sent to the language server"
    ),
    tr_noop!(
        "this project's lsp.toml init_options for {language} cannot be fingerprinted ({e}), so they were not sent to the server"
    ),
    tr_noop!("this server is not installed by Clew, so there is nothing to install"),
    tr_noop!(
        "this server speaks only the old HTTP+SSE transport (MCP 2024-11-05), which Clew does not support. Use its Streamable HTTP endpoint, or run it over stdio"
    ),
    tr_noop!("through the proxy {proxy}: {why}"),
    tr_noop!("timed out because the SOCKS proxy {name} did not finish its handshake"),
    tr_noop!(
        "timed out because the download stayed below {arg1} KiB/s for {arg2} s (after the first {arg3} s)"
    ),
    tr_noop!("timed out because the peer {what} for {seconds} s"),
    tr_noop!("timed out connecting to {arg1}"),
    tr_noop!("timed out looking up {host}"),
    tr_noop!("too much sign-in data to save. Sign out of an MCP server"),
    tr_noop!("unexpected answer from {arg1}"),
    tr_noop!("unexpected ls-tree entry for {rel}"),
    tr_noop!("unknown tool: {name}"),
    tr_noop!("unknown tool: {other}"),
    tr_noop!("unknown tool: {tool}"),
    tr_noop!("unpack failed: {e}"),
    tr_noop!("unpack of {arg1} failed: {e}"),
    tr_noop!("unsupported remote platform {platform}"),
    tr_noop!("unusable proxy setting {arg1}: {why}"),
    tr_noop!("update check failed: {e}"),
    tr_noop!("uv installed the script's packages, but its environment wasn't found afterwards"),
    tr_noop!(
        "version {arg1} is not a plain version. It can use only ASCII letters, digits and . - _ +, must start with a letter or digit, and can be at most {arg2} characters long"
    ),
    tr_noop!("waiting for {name}: {e}"),
    tr_noop!("was written by a newer Clew"),
    tr_noop!("writing to it failed: {e}"),
    tr_noop!("x-mcp-header `{header}` appears twice"),
    tr_noop!("x-mcp-header of `{arg1}` is not a header name"),
    tr_noop!("x-mcp-header on `{arg1}`, which is not a string, integer or boolean"),
    tr_noop!("xz decode failed: {e}"),
    tr_noop!("zig could not build {arg1} by its project's build.zig:\n{arg2}"),
    tr_noop!("zig could not build {arg1}:\n{arg2}"),
    tr_noop!(
        "{STEPS_LEFT_WARNING} exploration steps remain. Gather only what is still missing, then call `answer`."
    ),
    tr_noop!("{address} is not the address of a service"),
    tr_noop!("{arg1} (requires {arg2} on PATH)"),
    tr_noop!("{arg1} (showing the first {MAX_NODES} of {arg2})"),
    tr_noop!("{arg1} answered before it was ready"),
    tr_noop!("{arg1} answered {p}, not a probability"),
    tr_noop!("{arg1} could not be run as Python 3"),
    tr_noop!("{arg1} did not answer in time"),
    tr_noop!("{arg1} ended while checking whether you had finished speaking"),
    tr_noop!(
        "{arg1} has not been allowed to build this project (it runs {runs}). Open a {arg2} file in Clew to allow it"
    ),
    tr_noop!("{arg1} has several programs ({arg2}), and no default-run to say which to run."),
    tr_noop!("{arg1} is a library, with no program to run."),
    tr_noop!("{arg1} is not a directory"),
    tr_noop!("{arg1} is not a project state file"),
    tr_noop!("{arg1} is not an Erlang source file (.erl)"),
    tr_noop!("{arg1} is not an executable file"),
    tr_noop!("{arg1} is not available for this platform"),
    tr_noop!("{arg1} is not installed on the remote host. Install it there: {arg2}"),
    tr_noop!("{arg1} is not loaded"),
    tr_noop!("{arg1} is not running"),
    tr_noop!("{arg1} is not valid TOML: {problem}"),
    tr_noop!("{arg1} is outside the project. Clew serves only the project's files"),
    tr_noop!("{arg1} made at line {arg2}"),
    tr_noop!("{arg1} more tools past the first {MAX_TOOLS}"),
    tr_noop!("{arg1} sent an invalid reply: {e}"),
    tr_noop!("{arg1} stopped accepting audio: {e}"),
    tr_noop!("{arg1} stopped while starting. Its model may be damaged"),
    tr_noop!("{arg1} took too long to answer"),
    tr_noop!("{arg1} took too long to load"),
    tr_noop!(
        "{arg1} {arg2} is not available. Clew ships a verified {arg3} only in version {arg4}. Remove the version from .clew/lsp.toml, or set a command of your own there."
    ),
    tr_noop!("{arg1}: a staged copy that does not match the approval could not be removed: {e}"),
    tr_noop!("{arg1}: changed while it was being staged, so Clew did not run it"),
    tr_noop!("{arg1}: grew past the size cap"),
    tr_noop!("{arg1}: grew past the size cap while being staged"),
    tr_noop!("{arg1}: larger than {arg2} MB, so it was not fingerprinted"),
    tr_noop!("{arg1}: not a readable regular file"),
    tr_noop!("{arg1}: version {arg2} is not a plain version, so Clew will not install it"),
    tr_noop!("{arg1}: {e}. It changed after it was approved. Open the file again to re-approve it"),
    tr_noop!("{base} is not a revision"),
    tr_noop!("{base} shares no commit with HEAD"),
    tr_noop!("{current} (through the proxy {arg1}): {arg2}"),
    tr_noop!("{current}: HTTP {status} with a Location that is not UTF-8"),
    tr_noop!("{current}: HTTP {status} without a Location"),
    tr_noop!("{current}: an unreadable redirect to {location} ({e})"),
    tr_noop!("{current}: did not follow a redirect to a non-HTTPS URL: {next}"),
    tr_noop!("{current}: the transfer took too long and was stopped"),
    tr_noop!("{cwd} is not a folder"),
    tr_noop!("{c} is not understood here"),
    tr_noop!("{edit_id} is not an edit id"),
    tr_noop!("{expression} is not bound here"),
    tr_noop!(
        "{e}. A {arg1}:// proxy gets the address that Clew looks up on this computer. For a name that only the proxy's side of the network knows, use {instead}:// instead, which passes the name to the proxy"
    ),
    tr_noop!("{file} did not compile (the compiler's output is above)."),
    tr_noop!("{host} has no address"),
    tr_noop!("{host} is not a host name TLS can verify: {e}"),
    tr_noop!("{issuer} publishes no authorization server metadata"),
    tr_noop!("{lock_name} is not a lock file name"),
    tr_noop!("{mime} ({arg1} MB, too large)"),
    tr_noop!("{module} did not compile. See the output"),
    tr_noop!("{name} did not finish within {arg1} s and was stopped"),
    tr_noop!(
        "{name} has no main function to run: run its tests with Run Test, or open the program's own file."
    ),
    tr_noop!("{name} in the archive is not the file it should be"),
    tr_noop!("{name} in the archive is not the size it should be"),
    tr_noop!("{name} is a library or a test project, so it has no program to run."),
    tr_noop!("{name} needs an object to call it on"),
    tr_noop!("{name} was cancelled and stopped"),
    tr_noop!("{name} was cancelled before it started"),
    tr_noop!("{name}. Run the agent's command in a terminal, then ask again"),
    tr_noop!("{name}. Run the agent's command with {arg1} in a terminal, then ask again"),
    tr_noop!("{n} entries skipped (name is not UTF-8)"),
    tr_noop!("{n} tracked files shown despite .gitignore or a build-directory name"),
    tr_noop!("{n} unreadable entries (first: {error})"),
    tr_noop!("{op} is not defined on numbers"),
    tr_noop!("{op} is not defined on these values"),
    tr_noop!("{op} is not understood here"),
    tr_noop!("{other} is not supported"),
    tr_noop!("{other} wasn't found here."),
    tr_noop!("{path} cannot be parsed: {e}"),
    tr_noop!("{path} cannot be read: {e}"),
    tr_noop!("{path} does not exist"),
    tr_noop!("{path} is not a regular file"),
    tr_noop!("{path} was written by a newer Clew"),
    tr_noop!("{pm} wasn't found here. Install Node.js, then run again."),
    tr_noop!("{program} is not a full path"),
    tr_noop!("{program} is not on PATH"),
    tr_noop!("{rel} could not be read"),
    tr_noop!("{rel} has no program to debug"),
    tr_noop!("{rel} has no program to run"),
    tr_noop!("{rel} has no tests to run"),
    tr_noop!("{rel} has only {arg1} lines (asked for line {line1})"),
    tr_noop!("{rel} has only {total} lines (asked to start at {start})"),
    tr_noop!(
        "{rel} is built by its project's own build (make, Meson, Bazel): name its program in .clew/launch.json to run it."
    ),
    tr_noop!("{rel} is not JavaScript or TypeScript"),
    tr_noop!("{rel} is not a notebook Clew can parse"),
    tr_noop!("{rel} is not a path inside the project"),
    tr_noop!("{rel} is not changed by the current work ({label})"),
    tr_noop!("{rel}: a symlink, or not a regular file"),
    tr_noop!("{rel}: grew past the {limit}-byte limit"),
    tr_noop!("{rel}: not a readable notebook"),
    tr_noop!("{rel}: too large ({arg1} MB, limit {arg2} MB)"),
    tr_noop!("{rev} is not a revision"),
    tr_noop!(
        "{runner} is not installed in this project: install its dependencies ({install}), then run again."
    ),
    tr_noop!("{sha} is not a commit id"),
    tr_noop!("{so_far} is not a folder"),
    tr_noop!("{target} was built, but its program wasn't found in {folder}."),
    tr_noop!("{token} is not understood here"),
    tr_noop!("{url} is not a URL: {e}"),
    tr_noop!("{url}: a range other than `bytes=N-` was asked for: {value}"),
    tr_noop!("{url}: an MCP server is reached over http(s), not {other}"),
    tr_noop!(
        "{url}: an authorization endpoint must use https. Clew will not send credentials unencrypted"
    ),
    tr_noop!("{url}: could not start the transfer: {e}"),
    tr_noop!("{url}: more than {MAX_REDIRECTS} redirects"),
    tr_noop!("{url}: not sent because its host name is ambiguous"),
    tr_noop!("{url}: plain http to another machine would send everything unencrypted. Use https"),
    tr_noop!("{url}: the response exceeds the {arg1} byte limit"),
    tr_noop!("{url}: the response is {total} bytes, over the {cap} byte limit"),
    tr_noop!("{url}: the server sent part of the download without saying which part"),
    tr_noop!("{url}: the server sent the download from byte {start}, not {from}"),
    tr_noop!("{url}: the server sent the rest of the download compressed"),
    tr_noop!("{url}: the transfer stopped unexpectedly"),
    tr_noop!("{url}: the transfer took too long and was stopped"),
    tr_noop!(
        "{who} endpoint redirected to {location}, which Clew didn't follow to keep the API key safe. Set the Base URL in Settings to the real endpoint"
    ),
];

/// Parts the code puts into those messages (why a connection timed out,
/// how to install a toolchain, what to do about a proxy), each said in the
/// reader's language where it fills a place. Kept by hand; `i18n`'s tests
/// check each is still in the crates' source.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const PARTS: &[&str] = &[
    tr_noop!("sent nothing"),
    tr_noop!("it refused the user name and password"),
    tr_noop!("it asks for a user name and password"),
    tr_noop!("accepted no data"),
    tr_noop!("install the Dart or Flutter SDK"),
    tr_noop!("install Lean with elan"),
    tr_noop!("install Node.js, which brings npm"),
    tr_noop!("install Deno"),
    tr_noop!("install Eclipse JDT LS, for example with “brew install jdtls”"),
    tr_noop!("install it with “gem install ruby-lsp”"),
    tr_noop!("install it with “dotnet tool install --global csharp-ls”"),
    tr_noop!("install the Erlang Language Platform (elp) from its releases"),
    tr_noop!("install it with “ghcup install hls”"),
    tr_noop!(
        "install JetBrains’ Kotlin LSP, for example with “brew install JetBrains/utils/kotlin-lsp”"
    ),
    tr_noop!("install it with “brew install kotlin-language-server”"),
    tr_noop!("install it with Coursier: “cs install metals”"),
    tr_noop!("install Expert, the Elixir language server, from its releases"),
    tr_noop!("install it with “brew install elixir-ls”"),
    tr_noop!("install its toolchain"),
    tr_noop!("percent-encoding any character in them that is not a letter or a digit"),
    tr_noop!(
        "list the host under “Bypass proxy settings for these hosts” in System Settings › Network › Details › Proxies, or in no_proxy, which Clew reads in place of NO_PROXY"
    ),
    tr_noop!("list the host in no_proxy, which Clew reads in place of NO_PROXY"),
];

/// Advice those crates add to a message as a sentence after it, said apart
/// from the message it follows. Kept by hand, checked as [`PARTS`] are.
pub(crate) const TAILS: &[&str] = &[
    tr_noop!(
        ". If they are wrong, correct them in its setting ({arg1}, {PERCENT_ENCODING}). If they are right, try again later, or {bypass}"
    ),
    tr_noop!(
        ". Set a local relay that can log in for Clew, such as cntlm or px, as the proxy instead, or {bypass}"
    ),
    tr_noop!(". To reach the host without the proxy, {bypass}"),
    tr_noop!(". To fix this, {give}, or {bypass}"),
];

/// What other programs clew runs say that reaches the screen inside clew's
/// own messages ("git failed: {stderr}", "cannot be read: {e}"): git's
/// complaints (git is run in the C locale, so in these words), ssh's, and
/// the system's error texts. The common ones, kept by hand; others stay
/// as the program wrote them.
pub(crate) const EXTERNAL: &[&str] = &[
    // An MCP server's own failures (`clew_core::mcp::McpError`).
    tr_noop!("the server is not running"),
    tr_noop!("fatal: not a git repository (or any of the parent directories): {arg1}"),
    tr_noop!(
        "fatal: ambiguous argument '{arg1}': unknown revision or path not in the working tree."
    ),
    tr_noop!("fatal: bad revision '{arg1}'"),
    tr_noop!("fatal: bad object {arg1}"),
    tr_noop!("fatal: path '{arg1}' does not exist in '{arg2}'"),
    tr_noop!("fatal: path '{arg1}' exists on disk, but not in '{arg2}'"),
    tr_noop!("fatal: your current branch '{arg1}' does not have any commits yet"),
    tr_noop!("fatal: unable to access '{arg1}': {arg2}"),
    tr_noop!("{arg1}: Permission denied ({arg2})."),
    tr_noop!("Permission denied ({arg1})."),
    tr_noop!("Host key verification failed."),
    tr_noop!("ssh: connect to host {arg1} port {arg2}: Connection refused"),
    tr_noop!("ssh: connect to host {arg1} port {arg2}: Connection timed out"),
    tr_noop!("ssh: connect to host {arg1} port {arg2}: Operation timed out"),
    tr_noop!("ssh: connect to host {arg1} port {arg2}: No route to host"),
    tr_noop!("ssh: Could not resolve hostname {arg1}: Name or service not known"),
    tr_noop!(
        "ssh: Could not resolve hostname {arg1}: nodename nor servname provided, or not known"
    ),
    tr_noop!("ssh: Could not resolve hostname {arg1}: Temporary failure in name resolution"),
    tr_noop!("Connection closed by {arg1} port {arg2}"),
    tr_noop!("Connection timed out during banner exchange"),
    tr_noop!("kex_exchange_identification: read: Connection reset by peer"),
    tr_noop!("No such file or directory (os error {arg1})"),
    tr_noop!("Permission denied (os error {arg1})"),
    tr_noop!("File exists (os error {arg1})"),
    tr_noop!("Is a directory (os error {arg1})"),
    tr_noop!("Not a directory (os error {arg1})"),
    tr_noop!("Connection refused (os error {arg1})"),
    tr_noop!("Connection reset by peer (os error {arg1})"),
    tr_noop!("Connection timed out (os error {arg1})"),
    tr_noop!("Operation timed out (os error {arg1})"),
    tr_noop!("Broken pipe (os error {arg1})"),
    tr_noop!("No space left on device (os error {arg1})"),
    tr_noop!("Read-only file system (os error {arg1})"),
    tr_noop!("Too many open files (os error {arg1})"),
    tr_noop!("Directory not empty (os error {arg1})"),
    tr_noop!("Network is unreachable (os error {arg1})"),
    tr_noop!("No route to host (os error {arg1})"),
    tr_noop!("Address already in use (os error {arg1})"),
];
