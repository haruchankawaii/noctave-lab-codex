//! Run with NOCTAVE_TEST_DIR pointing to an isolated session directory.
//! Never attach this test to the user's profile.
use serde_json::{Value as V, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdout, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
fn test_adapter() -> PathBuf {
    std::env::var_os("NOCTAVE_TEST_ADAPTER")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::current_dir()
                .unwrap()
                .join("target/release/noctave-mcp.exe")
        })
}
struct Client {
    child: Child,
    out: BufReader<ChildStdout>,
    id: u64,
}
impl Drop for Client {
    fn drop(&mut self) {
        self.child.stdin.take();
        let _ = self.child.wait();
    }
}
impl Client {
    fn rpc(&mut self, method: &str, params: V) -> V {
        self.id += 1;
        let message = json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params});
        writeln!(self.child.stdin.as_mut().unwrap(), "{message}").unwrap();
        let mut response = String::new();
        self.out.read_line(&mut response).unwrap();
        let value: V = serde_json::from_str(&response).expect("valid MCP JSON-RPC response");
        assert_eq!(value["id"], self.id);
        assert!(value.get("error").is_none(), "{value}");
        value["result"].clone()
    }
    fn call(&mut self, name: &str, args: V) -> Result<V, String> {
        let v = self.rpc(
            "tools/call",
            json!({"name":format!("noctave_{name}"),"arguments":args}),
        );
        let text = v["content"][0]["text"].as_str().unwrap();
        if v["isError"] == true {
            return Err(text.into());
        }
        Ok(serde_json::from_str(text).unwrap())
    }
    fn data(&mut self, name: &str, args: V) -> V {
        self.call(name, args)
            .unwrap_or_else(|e| panic!("{name}: {e}"))["data"]
            .clone()
    }
    fn wait(&mut self, predicate: impl Fn(&V) -> bool) -> V {
        let start = Instant::now();
        loop {
            let v = self.data("status", json!({}));
            if predicate(&v) {
                return v;
            }
            assert!(start.elapsed() < Duration::from_secs(60), "Timeout {v}");
            sleep(Duration::from_millis(250))
        }
    }
    fn params(&mut self, target: V) -> V {
        for i in 0..3 {
            match self.call("parameters", target.clone()) {
                Ok(v) if v["data"]["total"].as_u64().unwrap_or(0) > 0 => return v["data"].clone(),
                v => println!("parameter query {i}: {v:?}"),
            }
            sleep(Duration::from_millis(600))
        }
        panic!(
            "No parameters for {target}. {}",
            self.data("status", json!({}))
        )
    }
}
#[test]
#[ignore = "Needs isolated running release with test plugin cache"]
fn live_stdio() {
    let dir = PathBuf::from(std::env::var_os("NOCTAVE_TEST_DIR").unwrap())
        .canonicalize()
        .unwrap();
    assert!(dir.join("isolated-test").is_file());
    let bin = test_adapter();
    let mut child = Command::new(bin)
        .env("LOCALAPPDATA", &dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let out = BufReader::new(child.stdout.take().unwrap());
    let mut c = Client { child, out, id: 0 };
    let init=c.rpc("initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}));
    assert_eq!(init["protocolVersion"], "2025-11-25");
    writeln!(
        c.child.stdin.as_mut().unwrap(),
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .unwrap();
    let resources = c.rpc("resources/list", json!({}));
    assert_eq!(resources["resources"].as_array().unwrap().len(), 3);
    let read = c.rpc("resources/read", json!({"uri":"noctave://guide/edits"}));
    assert!(
        read["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("automation")
    );
    let tools = c.rpc("tools/list", json!({}));
    assert!(tools["tools"].as_array().unwrap().len() >= 12);
    assert_eq!(
        c.call("sessions", json!({})).unwrap()["sessions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let start = c.wait(|v| v["opening_audio"] == false);
    println!("connection + handshake OK: {start}");
    assert_eq!(start["tracks"], 0);
    let catalog = c.data("catalog", json!({}));
    println!(
        "{} signatures",
        catalog["signatures"].as_array().unwrap().len()
    );
    let fx = c.data("read", json!({"path":"@effects"}));
    assert_eq!(fx.as_array().unwrap().len(), 17);
    for k in fx.as_array().unwrap() {
        let ops = json!([{"op":"effect","target":"Master","kind":k["kind"]}]);
        c.data("edit", json!({"ops":ops,"dry_run":true}));
    }
    println!("All 17 native effect types validated");
    let edit=c.call("edit",json!({"ops":[
 {"op":"track","kind":"Midi","name":"Test Keys"},
 {"op":"midi","track":"$0","start":0,"length":4,"notes":[{"pitch":60,"velocity":0.6,"start_beat":0,"length_beats":1}]},
 {"op":"native","track":"$0","kind":"Synth"},
 {"op":"track_set","track":"$0","fields":{"gain":0.1,"pan":-0.4}},
 {"op":"effect","target":{"Track":"$0"},"kind":"Gain","settings":{"gain_db":-3.0}},
 {"op":"bus","name":"Ambient"},
 {"op":"send","target":{"Track":"$0"},"bus":"$5"},
 {"op":"automation","target":{"Track":"$0"},"lane":{"type":"pan"},"beat":2,"value":0.2}
 ]})).unwrap();
    let track = &edit["data"]["results"][0]["id"];
    assert!(track.is_string());
    c.data("view", json!({"fields":{"selected_track":track}}));
    c.data("midi",json!({"events":[{"bytes":[176,1,10]},{"bytes":[224,0,70]},{"bytes":[224,0,64]},{"bytes":[176,1,0]}]}));
    assert!(
        c.call("midi", json!({"events":[{"bytes":[144,128,0]}]}))
            .is_err()
    );
    println!("Live MIDI bend, modulation, invalid input rejection OK");
    assert!(
        c.call(
            "edit",
            json!({"revision":0,"ops":[{"op":"track","kind":"Idea"}]})
        )
        .is_err()
    );
    c.data("history", json!({"direction":"undo"}));
    assert_eq!(c.data("status", json!({}))["tracks"], 0);
    c.data("history", json!({"direction":"redo"}));
    let state = c.data("read", json!({"path":"/tracks/0"}));
    assert_eq!(state["id"], *track);
    assert_eq!(state["effects"][0]["settings"]["gain_db"], -3.);
    println!(
        "batch, stale revision rejection, track, synth, MIDI, mixer, insert, automation, bus, undo/redo OK"
    );
    c.data(
        "view",
        json!({"fields":{"workspace":"Mixing","show_bottom_dock":false}}),
    );
    c.data("action", json!({"action":"SetPlaybackStart","data":0}));
    if !start["audio"].is_null() {
        c.data("action", json!({"action":"Play"}));
        c.wait(|v| v["audio"]["position_beats"].as_f64().unwrap_or(0.) > 0.1);
        c.data("action", json!({"action":"Stop"}));
        c.wait(|v| v["audio"]["playing"] == false);
        println!("Audio clock advanced and stopped");
    }
    for (operation, file) in [("export_midi", "song.mid"), ("export_wav", "render.wav")] {
        let path = dir.join(file);
        c.data("file", json!({"operation":operation,"path":path}));
        let done = c.wait(|v| v["jobs"]["export"] == false && v["jobs"]["snapshot"] == false);
        println!("{operation}: {}", done["message"]);
        assert!(path.metadata().unwrap().len() > 32);
    }
    let bytes = std::fs::read(dir.join("render.wav")).unwrap();
    assert_eq!(&bytes[..4], b"RIFF");
    assert!(bytes.len() > 48000 && bytes[1024..].iter().any(|&b| b != 0));
    println!("WAV {} bytes", bytes.len());
    let gain_id = &edit["data"]["results"][4]["id"];
    c.data("edit",json!({"ops":[{"op":"effect_set","target":{"Track":track},"effect":gain_id,"settings":{"gain_db":-9.0206}}]}));
    let quieter = dir.join("quieter.wav");
    c.data("file", json!({"operation":"export_wav","path":quieter}));
    c.wait(|s| s["jobs"]["snapshot"] == false && s["jobs"]["export"] == false);
    let half = std::fs::read(quieter).unwrap();
    let energy = |wav: &[u8]| {
        let header = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
        let width = u16::from_le_bytes([wav[34], wav[35]]) as usize / 8;
        let format = u16::from_le_bytes([wav[20], wav[21]]);
        // WAVE_FORMAT_EXTENSIBLE stores the actual encoding in SubFormat.
        let format = if format == 0xfffe {
            u16::from_le_bytes([wav[44], wav[45]])
        } else {
            format
        };
        wav[header..]
            .chunks_exact(width)
            .map(|bytes| {
                let sample = match (format, width) {
                    (3, 4) => f32::from_le_bytes(bytes.try_into().unwrap()) as f64,
                    (1, 2) => i16::from_le_bytes(bytes.try_into().unwrap()) as f64,
                    (1, 3) => i32::from_le_bytes([0, bytes[0], bytes[1], bytes[2]]) as f64,
                    (1, 4) => i32::from_le_bytes(bytes.try_into().unwrap()) as f64,
                    _ => panic!("Unsupported test WAV {format} {width}"),
                };
                sample * sample
            })
            .sum::<f64>()
    };
    let ratio = (energy(&half) / energy(&bytes)).sqrt();
    println!("Gain change -6.0206 dB. Render amplitude ratio {ratio}");
    assert!((ratio - 0.5).abs() < 0.01);
    if std::env::var_os("NOCTAVE_ALL_PLUGINS").is_some() {
        let all = c.data("plugins", json!({"role":"instrument","search":"Noctave "}));
        let mut tested = 0;
        for pl in all["items"].as_array().unwrap() {
            c.data("load", json!({"track":track,"class_id":pl["class_id"]}));
            sleep(Duration::from_millis(1600));
            let params = c.params(json!({"track":track,"limit":1}));
            println!(
                "Loaded {} with {} exposed parameters",
                pl["name"], params["total"]
            );
            tested += 1;
        }
        assert!(tested >= 12);
    }
    let mut verify = Vec::new();
    if let Ok(name) = std::env::var("NOCTAVE_TEST_PLUGIN") {
        for (name, target) in [
            (name, json!({"track":track})),
            ("Denoiser".to_string(), json!({"target":"Master"})),
        ] {
            let items = c.data("plugins", json!({"search":name}));
            let class = &items["items"][0]["class_id"];
            assert!(class.is_string(), "{name} plugin missing");
            let mut load = target.clone();
            load["class_id"] = class.clone();
            let loaded = c.data("load", load);
            println!("{name} assigned: {loaded}");
            sleep(Duration::from_secs(2));
            let mut target = target;
            if target.get("target").is_some() {
                target["effect"] = c.data("read", json!({"path":"/master_effects/0/id"}))
            }
            if std::env::var_os("NOCTAVE_TEST_EDITORS").is_some() {
                for open in [true, false] {
                    let mut args = target.clone();
                    args["open"] = json!(open);
                    assert_eq!(c.data("editor", args)["requested_open"], open);
                    sleep(Duration::from_millis(1200));
                    println!(
                        "{name} editor request open={open}: {}",
                        c.data("status", json!({}))["message"]
                    );
                }
            }
            c.data("view", json!({"fields":{"show_bottom_dock":false}}));
            let params = c.params(target.clone());
            let param = params["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["read_only"] == false && p["step_count"] == 0)
                .expect("writable continuous parameter");
            println!("{name}: {} params. Selected {param}", params["total"]);
            target["id"] = param["id"].clone();
            target["value"] = json!(0.375);
            let changed = c.data("parameters", target.clone());
            println!("change: {changed}");
            target.as_object_mut().unwrap().remove("value");
            sleep(Duration::from_millis(800));
            let after = c.params(target.clone());
            verify.push(target);
            println!("readback {after}");
            assert!((after["items"][0]["value"].as_f64().unwrap() - 0.375).abs() < 0.002);
        }
    }
    let path = dir.join("test.noctave.json");
    c.data("file", json!({"operation":"save","path":path}));
    c.wait(|v| v["dirty"] == false && v["jobs"]["snapshot"] == false);
    assert!(path.is_file());
    c.data("file", json!({"operation":"open","path":path}));
    assert_eq!(c.data("read", json!({"path":"/tracks/0/id"})), *track);
    sleep(Duration::from_millis(1600));
    for query in verify {
        let restored = c.params(query);
        assert!(
            (restored["items"][0]["value"].as_f64().unwrap() - 0.375).abs() < 0.002,
            "State mismatch after reload {restored}"
        );
    }
    println!("save and reload including VST3 state OK");
    let wav = dir.join("processed.wav");
    c.data("file", json!({"operation":"export_wav","path":wav}));
    let done = c.wait(|s| s["jobs"]["snapshot"] == false && s["jobs"]["export"] == false);
    println!("VST export {}", done["message"]);
    let output = std::fs::read(&wav).unwrap();
    assert!(output.len() > 48000 && output[1024..].iter().any(|&b| b != 0));
    let imported = c.data("edit", json!({"ops":[{"op":"track","kind":"Audio"}]}));
    c.data(
        "file",
        json!({"operation":"import_audio","path":wav,"track":imported["results"][0]["id"]}),
    );
    c.data(
        "file",
        json!({"operation":"import_midi","path":dir.join("song.mid")}),
    );
    assert!(c.data("status", json!({}))["tracks"].as_u64().unwrap() >= 3);
    println!("Reimported rendered WAV and MIDI");
    for (action, job, result) in [
        ("AnalyzeMix", "mix", "suggestions"),
        ("GenerateAutoMix", "auto_mix", "mix_candidates"),
        ("AnalyzeMaster", "master", "master_candidates"),
    ] {
        c.data("action", json!({"action":action}));
        let done = c.wait(|s| s["jobs"]["snapshot"] == false && s["jobs"][job] == false);
        let report = c.data("read", json!({"path":"@assistants"}));
        let entries = report[result]
            .as_array()
            .unwrap_or_else(|| panic!("{action}: {} / {}", done["message"], report[job]));
        assert!(job == "mix" || !entries.is_empty());
        println!("{action}: {} entries, {}", entries.len(), report[job]);
    }
    c.data(
        "file",
        json!({"operation":"save","path":dir.join("imported.noctave.json")}),
    );
    c.wait(|v| v["dirty"] == false && v["jobs"]["snapshot"] == false);
}

// Exercise Codex's real MCP client without sending a user prompt or calling a model.
#[test]
#[ignore = "Requires Codex CLI and a running isolated DAW"]
fn codex_client() {
    let dir = PathBuf::from(std::env::var_os("NOCTAVE_TEST_DIR").unwrap())
        .canonicalize()
        .unwrap();
    assert!(dir.join("isolated-test").is_file());
    let home = dir.join("codex");
    std::fs::create_dir_all(&home).unwrap();
    let bin = test_adapter();
    let config = format!(
        "[mcp_servers.noctave]\ncommand = {}\n[mcp_servers.noctave.env]\nLOCALAPPDATA = {}\n",
        json!(bin),
        json!(dir)
    );
    std::fs::write(home.join("config.toml"), config).unwrap();
    let mut child = Command::new("codex")
        .arg("app-server")
        .current_dir(&dir)
        .env("CODEX_HOME", &home)
        .env("LOCALAPPDATA", &dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(
            std::fs::File::create(dir.join("codex.log")).unwrap(),
        ))
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut input = child.stdin.take().unwrap();
    let mut request = |id: u32, method: &str, params: V| {
        writeln!(
            input,
            "{}",
            json!({"id":id,"method":method,"params":params})
        )
        .unwrap();
        loop {
            let mut line = String::new();
            assert!(out.read_line(&mut line).unwrap() > 0, "Codex exited");
            let r: V = serde_json::from_str(&line).unwrap();
            if r["id"] != id {
                continue;
            }
            assert!(r.get("error").is_none(), "{method}: {}", r["error"]);
            if id == 1 {
                writeln!(input, "{}", json!({"method":"initialized"})).unwrap()
            }
            return r["result"].clone();
        }
    };
    let init = request(
        1,
        "initialize",
        json!({"clientInfo":{"name":"noctave_qa","version":"1.0.0"},"capabilities":{"experimentalApi":true}}),
    );
    println!("Codex initialize OK {}", init["userAgent"]);
    let thread = request(
        2,
        "thread/start",
        json!({"ephemeral":true,"cwd":dir,"approvalPolicy":"never","sandbox":"read-only"}),
    );
    let id = thread["thread"]["id"].as_str().unwrap();
    let list = request(
        3,
        "mcpServerStatus/list",
        json!({"serverName":"noctave","threadId":id}),
    );
    let tools = list["data"][0]["tools"].as_object().expect("missing tools");
    println!("Codex discovered {} tools", tools.len());
    assert!(tools.contains_key("noctave_edit"));
    let mut call = |num, name: &str, args: V| {
        let result = request(
            num,
            "mcpServer/tool/call",
            json!({"server":"noctave","threadId":id,"tool":name,"arguments":args}),
        );
        assert_ne!(result["isError"], true, "{result}");
        serde_json::from_str::<V>(result["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    let before = call(4, "noctave_status", json!({}));
    assert_eq!(before["data"]["tracks"], 0);
    let session = before["session"].as_str().unwrap();
    let changed = call(
        5,
        "noctave_edit",
        json!({"session":session,"revision":before["revision"],"ops":[{"op":"track","kind":"Audio","name":"Codex Test"}]}),
    );
    let tracks = call(6, "noctave_read", json!({"session":session}));
    assert_eq!(tracks["data"]["items"][0]["name"], "Codex Test");
    assert_eq!(
        tracks["data"]["items"][0]["id"],
        changed["data"]["results"][0]["id"]
    );
    call(
        7,
        "noctave_history",
        json!({"session":session,"direction":"undo"}),
    );
    assert_eq!(
        call(8, "noctave_status", json!({"session":session}))["data"]["tracks"],
        0
    );
    println!("Codex app-server to Noctave Lab read, edit, verify and undo OK");
    drop(input);
    let _ = child.kill();
    let _ = child.wait();
}
