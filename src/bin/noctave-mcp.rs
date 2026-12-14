//! Rust-only MCP server. Keep stdout exclusively for JSON-RPC.
#[path = "../mcp_wire.rs"]
mod wire;
use serde_json::{Value as V, json};
use std::io::{self, BufReader, Write};
use wire::{Endpoint, receive, send};

use std::{
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    time::Duration,
};
impl Endpoint {
    pub fn connect(&self) -> io::Result<TcpStream> {
        let stream = TcpStream::connect_timeout(
            &SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.port).into(),
            Duration::from_millis(300),
        )?;
        stream.set_read_timeout(Some(Duration::from_secs(20)))?;
        stream.set_write_timeout(Some(Duration::from_secs(3)))?;
        Ok(stream)
    }
}
fn tools() -> Vec<V> {
    let mut tools = Vec::new();
    let mut add = |name: &str, desc: &str, fields: &[(&str, &str)], required: &[&str]| {
        let mut props = json!({"session":{"type":"string","description":"Session UUID. Required when several DAWs are running."},"project_id":{"type":"string","description":"Optional expected project UUID to reject stale commands."},"revision":{"type":"integer","description":"Optional expected document revision from status."}});
        for (k, t) in fields {
            props[*k] = match *t {
                "any" => json!({}),
                "array" => json!({"type":"array","items":{"type":"object"}}),
                _ => json!({"type":t}),
            }
        }
        tools.push(json!({"name":name,"description":desc,"inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false}}));
    };
    add(
        "noctave_sessions",
        "List open Noctave Lab sessions. Use before editing.",
        &[],
        &[],
    );
    add(
        "noctave_status",
        "Live audio, transport, meters, selection, tasks, messages, document and undo status.",
        &[],
        &[],
    );
    add(
        "noctave_read",
        "Read a project JSON pointer (/tracks/0/clips or /routing). Omit path for track summary. Special paths @devices @assistants @effects @ui @jobs @candidates @tuner. Arrays paged by offset/limit.",
        &[
            ("path", "string"),
            ("offset", "integer"),
            ("limit", "integer"),
        ],
        &[],
    );
    add(
        "noctave_catalog",
        "Discover actions with Rust argument signatures or edit operations with examples. Use topic actions, edits or tools. Filter by search.",
        &[("topic", "string"), ("search", "string")],
        &[],
    );
    add(
        "noctave_action",
        "Dispatch a catalog action. Unit: action='Play'. Tuple: action='SetPlaybackStart', data=4. Struct: action='AuditionNote', data={track:uuid,note:60,velocity:0.5}. Check status for async completion. confirm=true for recording, hardware or destructive actions.",
        &[
            ("action", "string"),
            ("data", "any"),
            ("confirm", "boolean"),
        ],
        &["action"],
    );
    add(
        "noctave_edit",
        "Apply one undoable transaction. Use catalog topic edits first. Example ops=[{op:'track',kind:'Midi',name:'Piano'}]. Use dry_run to validate. UUIDs, beats, linear gain, pan -1..1.",
        &[("ops", "array"), ("dry_run", "boolean")],
        &["ops"],
    );
    add(
        "noctave_history",
        "Undo or redo one transaction.",
        &[("direction", "string")],
        &["direction"],
    );
    add(
        "noctave_plugins",
        "List scanned VST3 descriptors by search and role instrument or effect. Use class_id to load.",
        &[
            ("role", "string"),
            ("search", "string"),
            ("offset", "integer"),
            ("limit", "integer"),
        ],
        &[],
    );
    add(
        "noctave_load",
        "Load scanned class_id as instrument on track UUID or effect on target (Master, {Track:uuid}, {Bus:uuid}). Optional index for effect insert.",
        &[
            ("class_id", "string"),
            ("track", "string"),
            ("target", "any"),
            ("index", "integer"),
        ],
        &["class_id"],
    );
    add(
        "noctave_parameters",
        "Query live VST parameters or set one normalized value by parameter ID. Instrument: track UUID. Insert: target plus effect UUID. Use search/offset/limit. Read again to verify.",
        &[
            ("track", "string"),
            ("target", "any"),
            ("effect", "string"),
            ("id", "integer"),
            ("value", "number"),
            ("search", "string"),
            ("offset", "integer"),
            ("limit", "integer"),
        ],
        &[],
    );
    add(
        "noctave_file",
        "Absolute path. operation: save, open, import_audio (track required), import_midi, export_midi, export_wav, export_flac, stems, parts. Optional selection {range:[start_beat,end_beat],include_tail}. Existing output needs overwrite. Check status for completion.",
        &[
            ("operation", "string"),
            ("path", "string"),
            ("track", "string"),
            ("beat", "number"),
            ("overwrite", "boolean"),
            ("selection", "object"),
        ],
        &["operation", "path"],
    );
    add(
        "noctave_view",
        "Set view fields including workspace (Arrange/Ideas/Mixing), bottom_tab, selected_track, selected_clip, zoom, grid, panel visibility or assistant_modal. See @ui.",
        &[("fields", "object")],
        &["fields"],
    );
    add(
        "noctave_midi",
        "Send MIDI channel events through the same live input route as the hardware controller, to armed MIDI tracks or selected instrument. Each event is {bytes:[status,data1,data2]}. Supports note on/off, CC, program and bend. Use paired releases. During recording events are captured.",
        &[("events", "array")],
        &["events"],
    );
    add(
        "noctave_editor",
        "Open or close a native plugin window. Instrument by track, effect by target and effect UUID.",
        &[
            ("track", "string"),
            ("target", "any"),
            ("effect", "string"),
            ("open", "boolean"),
        ],
        &["open"],
    );
    tools
}

fn call(name: &str, args: &V) -> Result<V, String> {
    let mut connections = vec![];
    let list = wire::directory().map_err(|e| e.to_string())?;
    if let Ok(entries) = std::fs::read_dir(list) {
        for entry in entries.flatten() {
            if entry.path().extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let Ok(bytes) = std::fs::read(entry.path()) else {
                continue;
            };
            let Ok(ep) = serde_json::from_slice::<Endpoint>(&bytes) else {
                continue;
            };
            if let Some(session) = args.get("session") {
                if *session != json!(ep.session) {
                    continue;
                }
            }
            if let Ok(stream) = ep.connect() {
                connections.push((ep, stream))
            }
        }
    }
    if name == "noctave_sessions" {
        return Ok(
            json!({"sessions":connections.iter().map(|(ep,_)|ep.session).collect::<Vec<_>>()}),
        );
    }
    if connections.len() != 1 {
        return Err(if connections.is_empty() {
            "No active session. Start Noctave Lab with MCP enabled."
        } else {
            "Choose session UUID via noctave_sessions"
        }
        .into());
    }
    let (ep, mut stream) = connections.pop().unwrap();
    send(
        &mut stream,
        &json!({"secret":ep.secret,"name":name,"args":args}),
    )
    .map_err(|e| e.to_string())?;
    let mut reply = receive(&mut BufReader::new(stream))
        .map_err(|e| format!("Connection lost ({e}). Check state before retrying."))?
        .ok_or("DAW disconnected")?;
    if let Some(err) = reply["error"].as_str() {
        return Err(err.into());
    }
    reply["session"] = json!(ep.session);
    Ok(reply)
}
fn dispatch(v: V, registry: &[V]) -> Option<V> {
    let id = v.get("id")?;
    let err =
        |code: i64, msg: &str| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":msg}});
    let params = &v["params"];
    let result = match v["method"].as_str() {
        Some("initialize") => {
            let requested = params["protocolVersion"].as_str().unwrap_or_default();
            let version = match requested {
                "2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25" => requested,
                _ => "2025-11-25",
            };
            json!({"protocolVersion":version,"serverInfo":{"name":"noctave-lab","version":env!("CARGO_PKG_VERSION")},"capabilities":{"tools":{"listChanged":false},"resources":{"listChanged":false,"subscribe":false}},"instructions":"Read status before edits. Use project_id and revision. Query noctave_catalog for action signatures and edit recipes. Check asynchronous jobs after dispatch."})
        }
        Some("resources/list") => json!({"resources":[
            {"uri":"noctave://guide/edits","name":"Noctave edit reference","mimeType":"text/plain"},
            {"uri":"noctave://live/status","name":"Active project and audio status","mimeType":"application/json"},
            {"uri":"noctave://live/tracks","name":"Active tracks and effect racks","mimeType":"application/json"}
        ]}),
        Some("resources/templates/list") => json!({"resourceTemplates":[]}),
        Some("resources/read") => {
            let uri = params["uri"].as_str().unwrap_or_default();
            let (mime, text) = match uri {
                "noctave://guide/edits" => {
                    ("text/plain", include_str!("../mcp_edits.txt").to_owned())
                }
                "noctave://live/status" | "noctave://live/tracks" => {
                    let name = if uri.ends_with("status") {
                        "noctave_status"
                    } else {
                        "noctave_read"
                    };
                    match call(name, &json!({})) {
                        Ok(v) => ("application/json", v.to_string()),
                        Err(message) => return Some(err(-32002, &message)),
                    }
                }
                _ => return Some(err(-32002, "Unknown Noctave resource")),
            };
            json!({"contents":[{"uri":uri,"mimeType":mime,"text":text}]})
        }
        Some("ping") => json!({}),
        Some("tools/list") => json!({"tools":registry}),
        Some("tools/call") => {
            let name = params["name"].as_str().unwrap_or_default();
            let Some(tool) = registry.iter().find(|t| t["name"] == name) else {
                return Some(err(-32602, "Unknown tool"));
            };
            let empty = json!({});
            let args = params.get("arguments").unwrap_or(&empty);
            let schema = &tool["inputSchema"];
            let Some(map) = args.as_object() else {
                return Some(err(-32602, "Expected object"));
            };
            if map.keys().any(|k| schema["properties"].get(k).is_none())
                || schema["required"]
                    .as_array()?
                    .iter()
                    .any(|k| args.get(k.as_str().unwrap_or_default()).is_none())
            {
                return Some(err(-32602, "Missing or unknown argument"));
            }
            match call(name, args) {
                Ok(output) => {
                    json!({"content":[{"type":"text","text":output.to_string()}],"isError":false})
                }
                Err(message) => json!({"content":[{"type":"text","text":message}],"isError":true}),
            }
        }
        _ => return Some(err(-32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
fn main() -> io::Result<()> {
    let registry = tools();
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    loop {
        let response = match receive(&mut input) {
            Ok(Some(v)) => dispatch(v, &registry),
            Ok(None) => break,
            Err(e) if e.kind() == io::ErrorKind::InvalidData => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
            Err(e) => return Err(e),
        };
        if let Some(data) = response {
            serde_json::to_writer(&mut output, &data)?;
            writeln!(output)?;
            output.flush()?
        }
    }
    Ok(())
}
