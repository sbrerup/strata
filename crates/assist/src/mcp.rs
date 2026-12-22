//! The MCP server: one JSON message on each line of the input and the output.

use crate::live;
use crate::read::whole;
use crate::session::{self, MAX_REQUEST, Session, new_output};
use serde_json::{Map, Value, json};
use std::ffi::OsString;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use strata_assets::Assets;
use strata_core::{Result, fail};

/// Newer clients send this with every request and never introduce themselves.
const MODERN: &str = "2026-07-28";
/// Older clients agree on one of these at the start.
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub struct Options {
    /// Work on the window the builder used last instead of on a file.
    pub editor: bool,
    pub compact: bool,
    pub input: Option<PathBuf>,
    pub output: Option<PathBuf>,
}
/// What follows `strata --mcp`: `[--compact] [input] [--output new.strata]` or
/// `[--compact] --editor`.
pub fn options(args: &[OsString]) -> Result<Options> {
    let compact = args.first().is_some_and(|a| a == "--compact");
    let mut rest = &args[usize::from(compact)..];
    if rest.first().is_some_and(|a| a == "--editor") {
        if rest.len() > 1 {
            fail!("Usage: strata --mcp [--compact] --editor");
        }
        return Ok(Options { editor: true, compact, input: None, output: None });
    }
    let input = rest.first().filter(|a| *a != "--output");
    rest = &rest[usize::from(input.is_some())..];
    let output = match rest {
        [] => None,
        [flag, output] if flag == "--output" => Some(output),
        _ => fail!(
            "Usage: strata --mcp [--compact] [input.strata | input.bp | input.litematic] [--output new.strata]"
        ),
    };
    Ok(Options { editor: false, compact, input: input.map(PathBuf::from), output: output.map(PathBuf::from) })
}
/// Runs `strata --mcp` with these further arguments on the standard streams. Returns the
/// exit code, and explains a failure on standard error.
pub fn run(args: &[OsString]) -> u8 {
    match options(args).and_then(|options| serve(options, io::stdin().lock(), io::stdout().lock())) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Strata MCP: {e}");
            1
        }
    }
}
/// Serves until the input ends.
pub fn serve(options: Options, input: impl BufRead, output: impl Write) -> Result {
    serve_in(live::folder(), options, input, output)
}
/// The same for windows that announce themselves in another folder than `live::folder()`.
pub fn serve_in(
    folder: PathBuf,
    options: Options,
    mut input: impl BufRead,
    mut output: impl Write,
) -> Result {
    let mut server = Server::new(folder, options)?;
    let mut text = Vec::new();
    loop {
        let reply = match read_line(&mut input, &mut text)? {
            Line::End => return Ok(()),
            Line::TooLong => Some(refusal(Value::Null, -32600, "Request exceeds one MiB")),
            Line::Whole => match serde_json::from_slice(&text) {
                Ok(message @ (Value::Object(_) | Value::Array(_))) => server.handle(message),
                _ => Some(refusal(Value::Null, -32700, "Parse error")),
            },
        };
        let Some(reply) = reply else { continue };
        let mut line = reply.to_string();
        line.push('\n');
        if output.write_all(line.as_bytes()).and_then(|()| output.flush()).is_err() {
            return Ok(()); // Nobody reads the answers any more.
        }
    }
}

enum Line {
    Whole,
    /// Skipped to its end. A client that forgets the end cannot fill the memory.
    TooLong,
    /// A last line without its end does not count.
    End,
}
/// Reads the next line into `text`, without its end.
fn read_line(input: &mut impl BufRead, text: &mut Vec<u8>) -> io::Result<Line> {
    text.clear();
    let mut long = false;
    loop {
        let read = match input.fill_buf() {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            read => read?,
        };
        if read.is_empty() {
            return Ok(if long { Line::TooLong } else { Line::End });
        }
        let end = read.iter().position(|b| *b == b'\n');
        let part = &read[..end.unwrap_or(read.len())];
        long |= text.len() + part.len() > MAX_REQUEST;
        if !long {
            text.extend_from_slice(part);
        }
        let used = part.len() + usize::from(end.is_some());
        input.consume(used);
        if end.is_some() {
            return Ok(if long { Line::TooLong } else { Line::Whole });
        }
    }
}

type Fields = Map<String, Value>;
/// The code and message of a refused request.
type Refusal = (i32, &'static str);

fn refusal(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}
fn object(value: Option<Value>) -> Fields {
    match value {
        Some(Value::Object(fields)) => fields,
        _ => Fields::new(),
    }
}

enum Project {
    File(Box<Session>),
    /// The open project, once the agent has looked at it, and where to find others.
    Window(Option<String>, PathBuf),
}
struct Server {
    project: Project,
    compact: bool,
    /// An older client has introduced itself.
    initialized: bool,
    second: Instant,
    calls: usize,
}
impl Server {
    fn new(folder: PathBuf, options: Options) -> Result<Self> {
        let project = if options.editor {
            Project::Window(None, folder)
        } else {
            let output = options.output.map(|path| new_output(&path, "strata")).transpose()?;
            Project::File(Box::new(Session::open(options.input.as_deref(), output, Assets::open())?))
        };
        Ok(Self { project, compact: options.compact, initialized: false, second: Instant::now(), calls: 0 })
    }
    fn editor(&self) -> bool {
        matches!(self.project, Project::Window(..))
    }
    fn output(&self) -> bool {
        matches!(&self.project, Project::File(session) if session.output.is_some())
    }
    /// Whether the list of tools has it.
    fn offers(&self, tool: &str) -> bool {
        let hidden = self.compact && !self.output() && tool == "apply_proposal";
        !hidden && session::tool(tool, self.compact, self.editor()).is_some()
    }
    /// None for notifications, which get no reply whatever they say.
    fn handle(&mut self, message: Value) -> Option<Value> {
        let mut message = object(Some(message));
        let method = message.get("method").and_then(Value::as_str).unwrap_or_default().to_owned();
        if message.get("jsonrpc").is_none_or(|v| v != "2.0") || method.is_empty() {
            return Some(refusal(Value::Null, -32600, "Invalid Request"));
        }
        let id = message.remove("id").map(|id| whole(&id).map_or(id, Value::from))?;
        if !id.is_string() && !id.is_number() {
            return Some(refusal(Value::Null, -32600, "Invalid request ID"));
        }
        let params = message.remove("params");
        if params.as_ref().is_some_and(|p| !p.is_object()) {
            return Some(refusal(id, -32602, "Expected an object for params"));
        }
        let mut params = object(params);
        let meta = object(params.remove("_meta"));
        let version = meta.get("io.modelcontextprotocol/protocolVersion");
        let result = match version {
            Some(version) if version != MODERN => {
                let mut reply = refusal(id, -32022, "Unsupported protocol version");
                reply["error"]["data"] = json!({"supported": [MODERN], "requested": version});
                return Some(reply);
            }
            Some(_)
                if !meta.get("io.modelcontextprotocol/clientCapabilities").is_some_and(Value::is_object) =>
            {
                Err((-32602, "Missing client capabilities"))
            }
            Some(_) => self.modern(&method, params),
            None => self.legacy(&method, params),
        };
        Some(match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((code, message)) => refusal(id, code, message),
        })
    }
    fn modern(&mut self, method: &str, params: Fields) -> std::result::Result<Value, Refusal> {
        let mut result = if method == "server/discover" {
            json!({
                "supportedVersions": [MODERN],
                "capabilities": {"tools": {}},
                "instructions": session::instructions(self.editor()),
            })
        } else {
            self.common(method, params)?
        };
        result["resultType"] = "complete".into();
        result["_meta"] = json!({"io.modelcontextprotocol/serverInfo": info()});
        if ["tools/list", "server/discover"].contains(&method) {
            result["ttlMs"] = 0.into();
            result["cacheScope"] = "private".into();
        }
        Ok(result)
    }
    fn legacy(&mut self, method: &str, params: Fields) -> std::result::Result<Value, Refusal> {
        if method == "initialize" {
            let wanted = params.get("protocolVersion").and_then(Value::as_str).unwrap_or_default();
            if wanted.is_empty() {
                return Err((-32602, "Missing protocolVersion"));
            }
            self.initialized = true;
            return Ok(json!({
                "protocolVersion": LEGACY.iter().find(|v| **v == wanted).unwrap_or(&LEGACY[0]),
                "capabilities": {"tools": {}},
                "serverInfo": info(),
                "instructions": session::instructions(self.editor()),
            }));
        }
        if !self.initialized && method != "ping" {
            return Err((-32600, "Initialize first or supply MCP request metadata"));
        }
        self.common(method, params)
    }
    fn common(&mut self, method: &str, mut params: Fields) -> std::result::Result<Value, Refusal> {
        match method {
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": session::tools(self.compact, self.editor(), self.output())})),
            "tools/call" => {
                let args = params.remove("arguments").unwrap_or_else(|| json!({}));
                if !args.is_object() {
                    return Err((-32602, "Expected a tool arguments object"));
                }
                let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
                if !self.offers(name) {
                    return Err((-32602, "Unknown tool"));
                }
                // The model should read why a tool refused, so that is a result as well.
                Ok(self.call(name, &args).map_or_else(
                    |e| json!({"content": [{"type": "text", "text": e.0}], "isError": true}),
                    answer,
                ))
            }
            _ => Err((-32601, "Method not found")),
        }
    }
    fn call(&mut self, tool: &str, args: &Value) -> Result<Value> {
        if self.second.elapsed() >= Duration::from_secs(1) {
            (self.second, self.calls) = (Instant::now(), 0);
        }
        self.calls += 1;
        if self.calls > 120 {
            fail!("Too many tool calls. Retry in a second.");
        }
        match &mut self.project {
            Project::File(session) => session.call(tool, args),
            Project::Window(window, folder) => {
                // Looking at the project follows the builder to the window used last. Other
                // calls stay with the project that the agent has seen.
                if tool == "inspect_project" && args.get("proposal_id").is_none() {
                    *window = Some(live::open_session(folder)?);
                }
                let Some(window) = window else { fail!("Start with inspect_project.") };
                live::call_session(window, tool, args)
            }
        }
    }
}
fn info() -> Value {
    json!({"name": "strata", "version": "2.0"})
}
fn answer(mut data: Value) -> Value {
    let picture = data.as_object_mut().and_then(|fields| fields.remove("png_base64"));
    let mut content = vec![json!({"type": "text", "text": data.to_string()})];
    if let Some(picture @ Value::String(_)) = picture {
        content.push(json!({"type": "image", "mimeType": "image/png", "data": picture}));
    }
    json!({"content": content, "structuredContent": data, "isError": false})
}
