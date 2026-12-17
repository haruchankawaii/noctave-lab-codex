use super::*;
use crate::mcp_wire as wire;
use crossbeam_channel::{Sender, bounded};
use noctave_lab::{
    automation,
    effects::{AudioEffect, EffectKind, EffectSettings},
    routing::{self, EffectTarget, MixerNode},
};
use serde::de::DeserializeOwned;
use serde_json::{Value as V, json};
use std::{
    fs,
    io::{self, BufReader},
    net::{Ipv4Addr, TcpListener},
};
type Reply = Result<V, String>;
struct Request {
    name: String,
    args: V,
    tx: Sender<Reply>,
    start: Instant,
}
struct Pending {
    request: Request,
    project: Uuid,
    track: Option<Uuid>,
    effect: Option<EffectTarget>,
    reference: model::PluginRef,
}
pub(super) struct Link {
    rx: crossbeam_channel::Receiver<Request>,
    stop: Arc<AtomicBool>,
    file: PathBuf,
    query: Option<Pending>,
}
impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = fs::remove_file(&self.file);
    }
}
impl Link {
    pub fn start(ctx: &egui::Context) -> Option<Self> {
        if !std::env::args_os().any(|s| s == "--mcp")
            && std::env::var_os("NOCTAVE_MCP").as_deref() != Some(std::ffi::OsStr::new("1"))
            && !wire::directory().ok()?.join("enabled").is_file()
        {
            return None;
        }
        Self::bind(ctx.clone())
            .map_err(|e| eprintln!("MCP: {e}"))
            .ok()
    }
    fn bind(ctx: egui::Context) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let ep = wire::Endpoint {
            session: Uuid::new_v4(),
            port: listener.local_addr()?.port(),
            secret: Uuid::new_v4(),
        };
        let dir = wire::directory()?;
        fs::create_dir_all(&dir)?;
        let file = dir.join(format!("{}.json", ep.session));
        let (tx, rx) = bounded(16);
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let token = json!(ep.secret);
        let link = Self {
            rx,
            stop,
            file,
            query: None,
        };
        fs::write(&link.file, serde_json::to_vec(&ep)?)?;
        std::thread::Builder::new()
            .name("noctave-local-control".into())
            .spawn(move || {
                while !done.load(Ordering::Acquire) {
                    let Ok((mut stream, _)) = listener.accept() else {
                        std::thread::sleep(Duration::from_millis(20));
                        continue;
                    };
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
                    let Ok(Some(mut packet)) = wire::receive(&mut BufReader::new(&stream)) else {
                        continue;
                    };
                    if packet["secret"] != token || !packet["args"].is_object() {
                        continue;
                    }
                    let (answer, result) = bounded(1);
                    let req = Request {
                        name: packet["name"].as_str().unwrap_or("").into(),
                        args: packet["args"].take(),
                        tx: answer,
                        start: Instant::now(),
                    };
                    if tx.try_send(req).is_err() {
                        continue;
                    }
                    ctx.request_repaint();
                    let output = match result.recv_timeout(Duration::from_secs(15)) {
                        Ok(Ok(data)) => data,
                        Ok(Err(e)) => json!({"error":e}),
                        Err(_) => json!({"error":"Timed out. Check DAW state before retrying."}),
                    };
                    let _ = wire::send(&mut stream, &output);
                }
            })?;
        Ok(link)
    }
}
fn decode<T: DeserializeOwned>(v: &V) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|e| e.to_string())
}
fn field<T: DeserializeOwned>(v: &V, key: &str) -> Result<T, String> {
    decode(v.get(key).ok_or_else(|| format!("Missing {key}"))?).map_err(|e| format!("{key}: {e}"))
}
fn page(data: &[V], a: &V) -> V {
    let start = a["offset"].as_u64().unwrap_or(0) as usize;
    let count = a["limit"].as_u64().unwrap_or(80).clamp(1, 500) as usize;
    json!({"total":data.len(),"offset":start,"items":data.iter().skip(start).take(count).collect::<Vec<_>>()})
}
fn matches_query(s: &str, a: &V) -> bool {
    s.to_lowercase()
        .contains(&a["search"].as_str().unwrap_or("").to_lowercase())
}
fn redact(value: &mut V) {
    match value {
        V::Object(m) => {
            for key in ["state", "peaks"] {
                if m.get(key).is_some_and(V::is_array) {
                    m.remove(key);
                }
            }
            for item in m.values_mut() {
                redact(item)
            }
        }
        V::Array(values) => values.iter_mut().for_each(redact),
        _ => (),
    }
}
fn catalog(a: &V) -> Reply {
    let topic = a["topic"].as_str().unwrap_or("actions");
    if topic == "edits" {
        return Ok(
            json!({"operations":include_str!("mcp_edits.txt"),"example":[{"op":"track","kind":"Midi","name":"Lead"},{"op":"midi","track":"$0","start":0,"length":4,"notes":[{"pitch":60,"velocity":0.8,"start_beat":0,"length_beats":1}]}]}),
        );
    }
    if topic == "tools" {
        return Ok(
            json!({"read":["@devices","@assistants","@ui","@effects","@jobs","/tracks/0","/master_effects","/routing"],"actions":"Use topic actions for native command payloads.","edits":"Use topic edits to create or modify project data."}),
        );
    }
    let mut items = vec![];
    let mut current = String::new();
    for line in include_str!("ui.rs")
        .split_once("pub enum UiAction {")
        .unwrap()
        .1
        .lines()
    {
        if line == "}" {
            break;
        }
        current.push_str(line.trim());
        if current.ends_with(',') && current.matches('{').count() == current.matches('}').count() {
            let sig = current.trim_end_matches(',');
            if matches_query(sig, a) {
                items.push(json!(sig))
            }
            current.clear()
        }
    }
    Ok(
        json!({"signatures":items,"usage":"Use exact case. Struct fields go in data, newtype takes its value directly. MixerNode = Master or {Track:uuid} or {Bus:uuid}. Use noctave_file instead of file dialogs, noctave_load instead of raw plugin references, noctave_parameters for parameter edits. Interactive dialogs need confirm. ProjectChanged is internal."}),
    )
}
impl App {
    fn envelope(&self, output: V) -> V {
        json!({"project_id":self.ui.project.id,"revision":self.ui.edit_revision,"data":output})
    }
    fn ensure_target(&self, a: &V) -> Result<(), String> {
        if let Some(id) = a.get("project_id")
            && *id != json!(self.ui.project.id)
        {
            return Err("Project changed".into());
        }
        if let Some(rev) = a.get("revision")
            && rev.as_u64() != Some(self.ui.edit_revision)
        {
            return Err("Stale revision. Read the project again".into());
        }
        if self.closing
            || self.close_request.is_some()
            || self.close_check_pending
            || self.close_prompt
        {
            return Err("Session closing".into());
        }
        Ok(())
    }
    fn recording_active(&self) -> bool {
        !self.takes.is_empty()
            || self.pending_recording.is_some()
            || self.audio_recording_batch.is_some()
            || self.engine.as_ref().is_some_and(|e| e.status().recording)
    }
    fn editable(&self) -> Result<(), String> {
        if self.recording_active()
            || self.cache_runtime.locked()
            || self.snapshot.is_some()
            || self.audio_restart.is_some()
            || self.export_running
            || self.idea_preview.is_some()
        {
            return Err("Busy recording, previewing, rendering, saving or reconfiguring".into());
        }
        Ok(())
    }
    pub(super) fn poll_mcp(&mut self) {
        let Some(link) = self.remote.as_mut() else {
            return;
        };
        if link
            .query
            .as_ref()
            .is_some_and(|q| q.request.start.elapsed() > Duration::from_secs(8))
        {
            let q = link.query.take().unwrap();
            let _ = q.request.tx.try_send(Err(
                "No parameter reply. Check the plugin is loaded and enabled.".into(),
            ));
        }
        let Ok(req) = link.rx.try_recv() else { return };
        if req.start.elapsed() > Duration::from_secs(10) {
            return;
        }
        let tx = req.tx.clone();
        let result = self.ensure_target(&req.args).and_then(|_| {
            if req.name == "noctave_parameters" {
                self.begin_parameters(req)?;
                return Ok(None);
            }
            self.remote_call(&req.name, &req.args)
                .map(|v| Some(self.envelope(v)))
        });
        if let Some(reply) = result.transpose() {
            let _ = tx.try_send(reply);
        }
    }
    fn remote_call(&mut self, name: &str, a: &V) -> Reply {
        match name {
            "noctave_catalog" => catalog(a),
            "noctave_midi" => {
                if self.engine.is_none()
                    || self.audio_restart.is_some()
                    || self.cache_runtime.locked()
                {
                    return Err("Audio unavailable or busy".into());
                }
                let items = a["events"].as_array().ok_or("Expected MIDI events")?;
                if !(1..=256).contains(&items.len()) {
                    return Err("Use 1..256 messages".into());
                }
                if !self.ui.project.tracks.iter().any(|t| {
                    t.kind == TrackKind::Midi && (t.armed || Some(t.id) == self.ui.selected_track)
                }) {
                    return Err("Select or arm a MIDI track".into());
                }
                let now = Instant::now();
                let mut events = Vec::new();
                for item in items {
                    let bytes: Vec<u8> = field(item, "bytes")?;
                    let message = midi_io::decode_message(&bytes)
                        .ok_or("Unsupported or invalid MIDI message")?;
                    if bytes.len() != if bytes[0] & 0xf0 == 0xc0 { 2 } else { 3 } {
                        return Err("Wrong message length".into());
                    }
                    events.push(midi_io::MidiEvent {
                        timestamp_micros: 0,
                        received_at: now,
                        message,
                    });
                }
                self.route_midi_events(events);
                Ok(json!({"dispatched":items.len()}))
            }
            "noctave_editor" => {
                let open: bool = field(a, "open")?;
                let engine = self.engine.as_ref().ok_or("Audio engine unavailable")?;
                if a.get("effect").is_some() {
                    let target = EffectTarget {
                        node: field(a, "target")?,
                        effect: field(a, "effect")?,
                    };
                    let plugin = effect_app::reference(&self.ui.project, target)
                        .ok_or("Unknown effect")?
                        .clone();
                    if open {
                        self.open_effect_editor(target)
                    } else {
                        self.effect_controls.pending_editors.remove(&target);
                        engine.close_effect_editor(target, plugin)
                    }
                } else {
                    let track = field(a, "track")?;
                    self.ui
                        .project
                        .find_track(track)
                        .and_then(|t| t.plugin.as_ref())
                        .ok_or("Missing instrument")?;
                    if open {
                        self.perform(UiAction::OpenPluginEditor { track })
                    } else {
                        self.pending_editors.remove(&track);
                        engine.close_editor(track)
                    }
                }
                Ok(json!({"requested_open":open}))
            }
            "noctave_status" => Ok(self.remote_status()),
            "noctave_read" => self.remote_read(a),
            "noctave_view" => self.remote_view(a),
            "noctave_plugins" => Ok(page(
                &self
                    .plugins
                    .iter()
                    .filter(|p| {
                        matches_query(&format!("{} {}", p.name, p.vendor), a)
                            && match a["role"].as_str() {
                                Some("instrument") => p.is_instrument(),
                                Some("effect") => p.is_effect(),
                                _ => true,
                            }
                    })
                    .map(|p| json!(p))
                    .collect::<Vec<_>>(),
                a,
            )),
            "noctave_load" => self.remote_load(a),
            "noctave_file" => self.remote_file(a),
            "noctave_action" => self.remote_action(a),
            "noctave_edit" => self.remote_edit(a),
            "noctave_history" => {
                self.editable()?;
                let changed = match a["direction"].as_str() {
                    Some("undo") => self.ui.undo(),
                    Some("redo") => self.ui.redo(),
                    _ => return Err("Use undo or redo".into()),
                };
                if changed {
                    self.perform(UiAction::ProjectChanged)
                }
                Ok(json!({"changed":changed}))
            }
            _ => Err("Unknown tool".into()),
        }
    }
    fn remote_status(&self) -> V {
        let u = &self.ui;
        let audio=self.engine.as_ref().map(|e|{
 let s=e.status(); json!({"playing":s.playing,"recording":s.recording,"position_beats":s.position_beats,"count_in":s.count_in_beats_remaining,"input_peak":s.input_peak,"output_peak":s.output_peak,"channels":s.channel_peaks,"underruns":s.underruns,"input_drops":s.input_drops,"monitor_latency_ms":s.estimated_monitor_latency_ms})
 });
        json!({"name":u.project.name,"path":u.project_path,"dirty":u.dirty,"tracks":u.project.tracks.len(),"bpm":u.project.bpm,"playback_start":self.playback_start,"metronome":self.metronome,"audio":audio,"audio_error":self.audio_error,"opening_audio":self.opening_audio.is_some(),"pending_sync":self.sync_needed,"recording_or_finalizing":self.recording_active(),"message":self.message,"undo":u.can_undo(),"redo":u.can_redo(),"track":u.selected_track,"clip":u.selected_clip,"jobs":self.remote_jobs()})
    }
    fn remote_jobs(&self) -> V {
        json!({"workers":self.jobs.len(),"export":self.export_running,"scan":self.scan_running,"snapshot":self.snapshot.is_some(),"snapshot_error":self.last_snapshot_error,"freezing":self.freezing,"cache_lock":self.cache_runtime.locked(),"harmony":self.harmony_jobs.pending(),"mix":self.mix_jobs.pending(),"auto_mix":self.auto_mix_jobs.pending(),"master":self.master_jobs.pending(),"analysis":self.analysis_jobs.pending(),"rhythm":self.rhythm_jobs.pending(),"bass":self.bass_jobs.pending(),"message":self.message})
    }
    fn remote_read(&self, a: &V) -> Reply {
        let u = &self.ui;
        let p = &u.project;
        let path = a["path"].as_str().unwrap_or("");
        match path{
 ""=>Ok(page(&p.tracks.iter().map(|t|json!({"id":t.id,"name":t.name,"kind":t.kind,"gain":t.gain,"pan":t.pan,"muted":t.muted,"solo":t.solo,"armed":t.armed,"clips":t.clips.len(),"instrument":t.plugin.as_ref().map(|v|&v.name),"effects":t.effects.iter().map(|v|json!({"kind":v.kind(),"id":v.id,"enabled":v.enabled})).collect::<Vec<_>>()})).collect::<Vec<_>>(),a)),
 "@jobs"=>Ok(self.remote_jobs()),
 "@tuner"=>Ok(json!({"settings":self.tuner_settings,"reading":self.engine.as_ref().and_then(|e|e.status().tuner_reading).map(|r|json!({"state":format!("{:?}",r.state),"hz":r.frequency_hz,"note":r.midi_note,"cents":r.cents,"confidence":r.confidence,"dbfs":r.level_dbfs}))})),
 "@candidates"=>Ok(json!({
 "harmony":u.harmony_preview_state.as_ref().map(|r|r.candidates.iter().map(|c|json!({"name":c.name,"score":c.score,"chords":c.chords,"reasons":c.explanations})).collect::<Vec<_>>()),
 "bass":u.bass_preview_state.as_ref().map(|r|r.candidates.iter().map(|c|json!({"name":c.name,"notes":c.notes,"reasons":c.explanations})).collect::<Vec<_>>()),
 "rhythm":u.rhythm_preview_state.as_ref().map(|r|r.candidates.iter().map(|c|json!({"name":c.name,"notes":c.notes,"reasons":c.explanations})).collect::<Vec<_>>())
 })),

 "@effects"=>Ok(json!(EffectKind::ALL.iter().map(|&k|json!({"kind":k,"defaults":EffectSettings::new(k),"presets":EffectSettings::presets(k).iter().map(|p|p.name).collect::<Vec<_>>() })).collect::<Vec<_>>())),
 "@devices"=>Ok(json!({"audio":self.settings,"inputs":self.inputs,"outputs":self.outputs,"midi":self.midi_ports.iter().map(|p|&p.name).collect::<Vec<_>>(),"midi_selected":self.midi_selected,"tuner":self.tuner_settings})),
 "@ui"=>Ok(json!({"workspace":format!("{:?}",u.workspace),"bottom_tab":format!("{:?}",u.bottom_tab),"kanal_tab":format!("{:?}",u.kanal_tab),"assistant_modal":format!("{:?}",u.assistant_modal),"selected_track":u.selected_track,"selected_clip":u.selected_clip,"show_library":u.show_library,"show_inspector":u.show_inspector,"show_bottom_dock":u.show_bottom_dock,"snap_enabled":u.snap_enabled,"snap_beats":u.snap_beats,"quantize_grid":u.quantize_grid,"pixels_per_beat":u.pixels_per_beat,"timeline_scroll_beats":u.timeline_scroll_beats,"monitor_mono":u.monitor_mono,"tuner_open":u.tuner_open,"audio_settings_open":u.audio_settings_open,"timeline_tool":format!("{:?}",u.timeline_tool),"piano_tool":format!("{:?}",u.piano_tool)})),
 "@assistants"=>Ok(json!({
 "mix":u.mix_message_text,"suggestions":u.mix_report_state.as_ref().map(|r|r.suggestions.iter().map(|s|json!({"id":s.id,"track":s.track,"title":s.title,"reason":s.reason})).collect::<Vec<_>>()),
 "auto_mix":u.auto_mix_message_text,"mix_candidates":u.auto_mix_preview_state.as_ref().map(|r|r.candidates.iter().map(|c|json!({"style":format!("{:?}",c.style),"changes":c.changes.iter().map(|s|&s.title).collect::<Vec<_>>()})).collect::<Vec<_>>()),
 "master":u.master_message_text,"master_candidates":u.master_preview_state.as_ref().map(|r|r.candidates.iter().map(|c|json!({"target":format!("{:?}",c.target),"score":c.score,"reasons":c.reasons,"changes":c.changes.len()})).collect::<Vec<_>>()),
 "harmony":u.harmony_message,"bass":u.bass_message,"rhythm":u.rhythm_message_text,"accompaniment":u.accompaniment_message,
 "harmony_count":u.harmony_preview_state.as_ref().map(|r|r.candidates.len()),"bass_count":u.bass_preview_state.as_ref().map(|r|r.candidates.len()),"rhythm_count":u.rhythm_preview_state.as_ref().map(|r|r.candidates.len()),"tones":u.saved_guitar_tones
 })),
 _=>{
 // Avoid expanding opaque plugin blobs into one JSON number per byte.
 let mut snapshot=p.clone();
 for track in &mut snapshot.tracks {
    for plugin in [&mut track.plugin,&mut track.external_drum_legacy_plugin].into_iter().flatten(){plugin.state.clear()}
    for clip in &mut track.clips {if let model::ClipContent::Audio{peaks,..}=&mut clip.content{peaks.clear()}}
 }
 for fx in snapshot.tracks.iter_mut().flat_map(|t|&mut t.effects).chain(snapshot.routing.buses.iter_mut().flat_map(|b|&mut b.effects)).chain(&mut snapshot.master_effects){
 if let EffectSettings::Vst3{plugin}=&mut fx.settings{plugin.state.clear()}
 }
 let mut data=serde_json::to_value(&snapshot).map_err(|e|e.to_string())?;
 redact(&mut data);
 let val=if path=="/"{&data}else{data.pointer(path).ok_or("Unknown project pointer")?};
 Ok(if let Some(arr)=val.as_array(){page(arr,a)}else{val.clone()})
 }
 }
    }
    fn remote_view(&mut self, a: &V) -> Reply {
        let u = &mut self.ui;
        let fields = a["fields"].as_object().ok_or("Expected view fields")?;
        type UiUpdate = Box<dyn FnOnce(&mut DawUi)>;
        let mut updates: Vec<UiUpdate> = vec![];
        for (k, v) in fields {
            macro_rules! update{($($key:ident),*)=>{match k.as_str(){$(stringify!($key)=>{let value=decode(v)?;updates.push(Box::new(move|u|u.$key=value));},)*_=>return Err(format!("Unknown view option {k}"))}}}
            match k.as_str() {
                "selected_track" => {
                    let id = decode(v)?;
                    u.project.find_track(id).ok_or("Missing track")?;
                    updates.push(Box::new(move |u| u.select_track(id)))
                }
                "selected_clip" => {
                    let id = decode(v)?;
                    u.project.find_clip(id).ok_or("Missing clip")?;
                    updates.push(Box::new(move |u| u.select_clip(id)))
                }
                "pixels_per_beat" | "timeline_scroll_beats" | "snap_beats" | "quantize_grid" => {
                    let x = v.as_f64().ok_or("Number required")?;
                    let range = match k.as_str() {
                        "pixels_per_beat" => 4.0..=1024.0,
                        "timeline_scroll_beats" => 0.0..=1e6,
                        _ => 0.001..=64.0,
                    };
                    if !range.contains(&x) {
                        return Err("View value outside range".into());
                    }
                    update!(
                        pixels_per_beat,
                        timeline_scroll_beats,
                        snap_beats,
                        quantize_grid
                    )
                }
                _ => update!(
                    workspace,
                    bottom_tab,
                    kanal_tab,
                    library_filter,
                    library_search,
                    assistant_modal,
                    show_library,
                    show_inspector,
                    show_bottom_dock,
                    monitor_mono,
                    snap_enabled,
                    tuner_open,
                    cache_open,
                    help_open,
                    show_tempo_lane,
                    show_all_vst_params,
                    audio_settings_open,
                    timeline_tool,
                    piano_tool,
                    export_quality_setting,
                    export_format_setting,
                    selection_export_tail
                ),
            }
        }
        for change in updates {
            change(u)
        }
        self.remote_read(&json!({"path":"@ui"}))
    }
    fn remote_file(&mut self, a: &V) -> Reply {
        self.editable()?;
        let path: PathBuf = field(a, "path")?;
        if !path.is_absolute() {
            return Err("Absolute path required".into());
        }
        let op = a["operation"].as_str().ok_or("Expected operation")?;
        let beat = a.get("beat").map(decode::<f64>).transpose()?.unwrap_or(0.);
        if !matches!(op, "open" | "import_audio" | "import_midi") {
            let ext = match op {
                "save" => "json",
                "export_midi" => "mid",
                "export_wav" => "wav",
                "export_flac" => "flac",
                "stems" | "parts" => "",
                _ => return Err("Unknown operation".into()),
            };
            if !ext.is_empty()
                && !path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case(ext))
            {
                return Err(format!("Expected .{ext} file"));
            }
            if path.exists() && (a["overwrite"] != true || ext.is_empty()) {
                return Err(
                    "Output already exists. Use a new destination or explicit overwrite for files"
                        .into(),
                );
            }
        }
        match op {
            "open" => {
                if self.ui.dirty {
                    return Err("Save unsaved edits before switching projects".into());
                }
                Project::load(&path)?;
                self.load_project_with_recovery_choice(&path, || RecoveryChoice::Cancel);
                if self.ui.project_path.as_ref() != Some(&path) {
                    return Err(self.message.clone());
                }
            }
            "import_midi" | "import_audio" => {
                let mut p = self.ui.project.clone();
                let ids = if op == "import_audio" {
                    let id = field(a, "track")?;
                    if p.find_track(id).is_none_or(|t| t.kind == TrackKind::Midi) {
                        return Err("Choose an audio or Idea track".into());
                    }
                    vec![p.import_audio(&path, id, beat, &self.directory)?]
                } else if a.get("track").is_some() {
                    p.import_midi_into(&path, field(a, "track")?, beat)?
                } else {
                    p.import_midi(&path, beat)?
                };
                p.validate()?;
                self.commit_remote(p);
                return Ok(json!({"ids":ids}));
            }
            "export_midi" => self.ui.project.export_midi(&path)?,
            "save" => {
                self.sync();
                if let Some(e) = &self.engine {
                    self.snapshot = Some(SnapshotAction::Save(path.clone()));
                    e.request_states()
                } else {
                    self.save_now(path.clone());
                    if self.ui.dirty {
                        return Err(self.message.clone());
                    }
                }
            }
            _ => {
                if self.mix_busy() || self.mix_jobs.pending() || self.master_jobs.pending() {
                    return Err("Finish active analysis first".into());
                }
                let kind = match op {
                    "stems" => export::ExportKind::Stems,
                    "parts" => export::ExportKind::GeneratedParts,
                    _ => export::ExportKind::Mix,
                };
                let format = if op == "export_flac" {
                    export::ExportFormat::Flac
                } else {
                    export::ExportFormat::Wav
                };
                let options = export::ExportOptions {
                    quality: self.ui.export_quality(),
                    sample_rate: self.settings.sample_rate,
                    format,
                    selection: decode(&a["selection"])?,
                };
                self.sync();
                if let Some(e) = &self.engine {
                    self.snapshot = Some(SnapshotAction::ExportBundle(path.clone(), kind, options));
                    e.request_states();
                } else {
                    self.export_with_options(path.clone(), kind, options)
                }
            }
        }
        Ok(json!({"path":path,"jobs":self.remote_jobs(),"message":self.message}))
    }
    fn remote_action(&mut self, a: &V) -> Reply {
        let name: String = field(a, "action")?;
        let confirmed = a["confirm"] == true;
        let data = &a["data"];
        let action: UiAction = decode(&if data.is_null() {
            json!(name)
        } else {
            json!({(name.clone()):data})
        })?;
        use UiAction::*;
        match &action {
            ProjectChanged
            | LoadPlugin { .. }
            | AddInstrumentTrack { .. }
            | AddIdeaPreviewInstrument { .. }
            | LoadEffectPlugin { .. }
            | SetParameter { .. }
            | SetEffectParameter { .. } => {
                return Err("Use noctave_load or noctave_parameters for plugin operations".into());
            }
            Save
            | SaveAs
            | Open
            | ImportAudio
            | ImportAudioAt { .. }
            | ImportMidi
            | ImportMidiAt { .. }
            | ExportMidi
            | ExportWav
            | ExportFlac
            | ExportSelection { .. }
            | ExportStems
            | ExportGeneratedParts => return Err("Use noctave_file with an explicit path".into()),
            StartRecording { .. }
            | ConfigureAudio { .. }
            | CleanCache
            | New
            | ScanPluginFolder
            | RunLoopbackTest
            | OpenAudioControlPanel
            | ImportDrumPreset { .. }
            | ImportSynthPreset { .. }
            | ExportSynthPreset { .. }
            | ExportDrumPreset { .. }
            | ChooseTranscriptionAudio
            | ChooseSeparationAudio
            | ImportSeparationResults
            | LoadReferenceTrack { .. }
            | GuitarTones(_)
            | SaveSignatureTone { .. }
                if !confirmed =>
            {
                return Err(
                    "This action requires confirm=true and may open a native dialog".into(),
                );
            }
            Seek(b) | SetPlaybackStart(b) if *b < 0. || self.recording_active() => {
                return Err("Invalid position or recording active".into());
            }
            Play
            | Pause
            | Seek(_)
            | StartRecording { .. }
            | AuditionNote { .. }
            | NoteOn { .. }
                if self.engine.is_none() =>
            {
                return Err("Audio engine unavailable".into());
            }
            Play | Pause | Stop if self.recording_active() && !confirmed => {
                return Err("This may end recording. Pass confirm=true".into());
            }
            New if self.ui.dirty => return Err("Save the current project first".into()),
            _ => (),
        }
        if let Some(note) = data.get("note")
            && note.as_u64().is_none_or(|n| n > 127)
        {
            return Err("Invalid MIDI note".into());
        }
        if let Some(v) = data.get("velocity")
            && v.as_f64().is_none_or(|v| !(0.0..=1.0).contains(&v))
        {
            return Err("Velocity must be normalized".into());
        }
        if let Some(track) = data.get("track").filter(|t| !t.is_null())
            && self.ui.project.find_track(decode(track)?).is_none()
        {
            return Err("Missing track".into());
        }
        if (self.cache_runtime.locked() || self.audio_restart.is_some())
            && !matches!(action, Stop | Panic | StopRecording | NoteOff { .. })
        {
            return Err("DAW busy".into());
        }
        if self.recording_active()
            && !matches!(
                action,
                Stop | StopRecording
                    | Pause
                    | NoteOn { .. }
                    | NoteOff { .. }
                    | Panic
                    | Metronome(_)
                    | AuditionNote { .. }
                    | CancelExport
            )
        {
            return Err("Finish the current recording before this action".into());
        }
        self.perform(action);
        Ok(json!({"dispatched":name,"status":self.remote_status()}))
    }
    fn remote_load(&mut self, a: &V) -> Reply {
        self.editable()?;
        let class: String = field(a, "class_id")?;
        let d = self
            .plugins
            .iter()
            .find(|d| d.class_id.eq_ignore_ascii_case(&class))
            .ok_or("Class not scanned")?;
        let plugin = model::PluginRef {
            class_id: d.class_id.clone(),
            name: d.name.clone(),
            path: d.path.to_string_lossy().into_owned(),
            state: vec![],
            parameters: Default::default(),
        };
        let before = self.ui.edit_revision;
        let instrument = d.is_instrument();
        if instrument {
            if a.get("target").is_some() {
                return Err("Use track for an instrument".into());
            }
            if let Some(id) = a.get("track") {
                let track = decode(id)?;
                let t = self.ui.project.find_track(track).ok_or("No such track")?;
                match t.kind {
                    TrackKind::Midi => self.perform(UiAction::LoadPlugin { track, plugin }),
                    TrackKind::Idea => self.perform(UiAction::AddIdeaPreviewInstrument {
                        idea: track,
                        plugin,
                    }),
                    _ => return Err("Instrument requires a MIDI or Idea track".into()),
                }
            } else {
                self.perform(UiAction::AddInstrumentTrack { plugin })
            }
        } else if d.is_effect() {
            let node = field(a, "target")?;
            let len = routing::effect_chain(&self.ui.project, node)
                .ok_or("No rack")?
                .len();
            self.load_effect_plugin(
                node,
                plugin,
                a.get("index").map(decode).transpose()?.unwrap_or(len),
            )
        } else {
            return Err("Unsupported class".into());
        }
        if before == self.ui.edit_revision {
            return Err(self.message.clone());
        }
        // Loading via automation should not summon the native editor.
        if instrument {
            if let Some(track) = self.ui.selected_track {
                self.pending_editors.remove(&track);
            }
        } else if let Some(target) = self.ui.selected_effect {
            self.effect_controls.pending_editors.remove(&target);
        }
        Ok(
            json!({"assigned":class,"track":self.ui.selected_track,"effect":self.ui.selected_effect,"loading":"Request parameters to check readiness"}),
        )
    }
    fn begin_parameters(&mut self, req: Request) -> Result<(), String> {
        let a = &req.args;
        if a.get("value").is_some() {
            self.editable()?;
            let _: u32 = field(a, "id")?;
            let value: f64 = field(a, "value")?;
            if !(0.0..=1.).contains(&value) {
                return Err("Value must be normalized 0..1".into());
            }
        }
        if self.sync_needed {
            self.sync()
        }
        let engine = self.engine.as_ref().ok_or("Audio engine unavailable")?;
        let p = &self.ui.project;
        let (track, effect, reference) = if a.get("effect").is_some() {
            let target = EffectTarget {
                node: field(a, "target")?,
                effect: field(a, "effect")?,
            };
            let plugin = effect_app::reference(p, target)
                .ok_or("Unknown VST3 insert")?
                .clone();
            engine.request_effect_parameters(target, plugin.clone());
            (None, Some(target), plugin)
        } else {
            let track = field(a, "track")?;
            let plugin = p
                .find_track(track)
                .and_then(|t| t.plugin.clone())
                .ok_or("Track has no VST instrument")?;
            engine.request_parameters(track);
            (Some(track), None, plugin)
        };
        self.remote.as_mut().ok_or("MCP disabled")?.query = Some(Pending {
            request: req,
            project: p.id,
            track,
            effect,
            reference,
        });
        Ok(())
    }
    pub(super) fn mcp_params(
        &mut self,
        track: Option<Uuid>,
        effect: Option<EffectTarget>,
        values: &[plugins::PluginParameter],
    ) {
        let Some(link) = self.remote.as_mut() else {
            return;
        };
        if !link
            .query
            .as_ref()
            .is_some_and(|q| q.track == track && q.effect == effect)
        {
            return;
        }
        let q = link.query.take().unwrap();
        let result = self.finish_params(&q, values).map(|v| self.envelope(v));
        let _ = q.request.tx.try_send(result);
    }
    fn finish_params(&mut self, q: &Pending, values: &[plugins::PluginParameter]) -> Reply {
        let a = &q.request.args;
        self.ensure_target(a)?;
        let p = &self.ui.project;
        let current = if let Some(t) = q.effect {
            effect_app::reference(p, t)
        } else {
            p.find_track(q.track.unwrap())
                .and_then(|t| t.plugin.as_ref())
        };
        if p.id != q.project
            || current != Some(&q.reference)
            || q.request.start.elapsed() > Duration::from_secs(9)
        {
            return Err("Target changed or query expired".into());
        }
        let id = a.get("id").map(decode::<u32>).transpose()?;
        if let Some(v) = a.get("value") {
            self.editable()?;
            let value: f64 = decode(v)?;
            let param = values
                .iter()
                .find(|p| Some(p.id) == id && !p.read_only)
                .ok_or("Missing or read-only parameter")?;
            let id = param.id;
            let value = if param.step_count > 0 {
                let n = param.step_count as f64;
                (value * n).round() / n
            } else {
                value
            };
            self.ui.checkpoint();
            if let Some(t) = q.effect {
                effect_app::reference_mut(&mut self.ui.project, t)
                    .unwrap()
                    .parameters
                    .insert(id, value);
                if let Some(e) = &self.engine {
                    e.set_effect_parameter(t, q.reference.clone(), id, value)
                }
            } else {
                let t = self.ui.project.find_track_mut(q.track.unwrap()).unwrap();
                let pl = t.plugin.as_mut().unwrap();
                if param.step_count > 0
                    && matches!(
                        param.name.as_str(),
                        "Factory Preset" | "Legacy Factory Preset"
                    )
                    && plugins::is_bundled_instrument(&pl.name)
                {
                    pl.parameters.clear()
                }
                pl.parameters.insert(id, value);
                t.render_cache = None;
                if self.parameter_track == q.track
                    && let Some(p) = self.parameters.iter_mut().find(|p| p.id == id)
                {
                    p.value = value;
                    p.pending = true
                }
            }
            self.ui.project_changed();
            self.perform(UiAction::ProjectChanged);
            return Ok(
                json!({"id":id,"name":param.name,"previous":param.value,"requested":value,"pending":true}),
            );
        }
        Ok(page(
            &values
                .iter()
                .filter(|p| id.is_none_or(|id| p.id == id) && matches_query(&p.name, a))
                .map(|p| json!(p))
                .collect::<Vec<_>>(),
            a,
        ))
    }
    fn commit_remote(&mut self, p: Project) {
        self.ui.checkpoint();
        self.ui.project = p;
        if self
            .ui
            .selected_track
            .is_some_and(|id| self.ui.project.find_track(id).is_none())
        {
            self.ui.selected_track = None
        }
        if self
            .ui
            .selected_clip
            .is_some_and(|id| self.ui.project.find_clip(id).is_none())
        {
            self.ui.selected_clip = None
        }
        self.ui.selected_note_indices.clear();
        self.ui.project_changed();
        self.perform(UiAction::ProjectChanged);
    }
    fn remote_edit(&mut self, a: &V) -> Reply {
        self.editable()?;
        if a.get("dry_run").is_some_and(|v| !v.is_boolean()) {
            return Err("dry_run must be boolean".into());
        }
        let ops = a["ops"].as_array().ok_or("Expected ops")?;
        if ops.is_empty() || ops.len() > 256 {
            return Err("Use 1..256 operations".into());
        }
        let mut p = self.ui.project.clone();
        let mut results = vec![];
        for (i, op) in ops.iter().enumerate() {
            let mut op = op.clone();
            resolve_ids(&mut op, &results);
            results.push(edit(&mut p, &op).map_err(|e| format!("Operation {i}: {e}"))?);
        }
        p.validate()?;
        if a["dry_run"] != true {
            self.commit_remote(p)
        }
        Ok(json!({"results":results,"dry_run":a["dry_run"]==true}))
    }
}
fn resolve_ids(v: &mut V, results: &[V]) {
    match v {
        V::String(s) => {
            if let Some(i) = s.strip_prefix('$').and_then(|s| s.parse::<usize>().ok())
                && let Some(id) = results.get(i).and_then(|v| v.get("id"))
            {
                *v = id.clone()
            }
        }
        V::Array(arr) => arr.iter_mut().for_each(|v| resolve_ids(v, results)),
        V::Object(m) => m.values_mut().for_each(|v| resolve_ids(v, results)),
        _ => {}
    }
}

fn merge(dst: &mut V, changes: &V) -> Result<(), String> {
    if let (Some(obj), Some(fields)) = (dst.as_object_mut(), changes.as_object()) {
        for (k, v) in fields {
            let key = obj
                .get_mut(k)
                .ok_or_else(|| format!("Unknown setting {k}"))?;
            merge(key, v)?
        }
    } else {
        *dst = changes.clone()
    }
    Ok(())
}
fn patch<T: serde::Serialize + DeserializeOwned>(
    obj: &mut T,
    fields: &V,
    allowed: &str,
) -> Result<(), String> {
    let mut data = serde_json::to_value(&*obj).map_err(|e| e.to_string())?;
    for (key, value) in fields.as_object().ok_or("Expected fields object")? {
        if !allowed.split_whitespace().any(|k| k == key) {
            return Err(format!("Unsupported field {key}"));
        }
        merge(&mut data[key], value)?;
    }
    *obj = decode(&data)?;
    Ok(())
}
fn lanes(p: &mut Project, node: MixerNode) -> Result<&mut Vec<automation::AutomationLane>, String> {
    Ok(match node {
        MixerNode::Track(id) => &mut p.find_track_mut(id).ok_or("Missing track")?.automation,
        MixerNode::Bus(id) => &mut p.routing.find_bus_mut(id).ok_or("Missing bus")?.automation,
        MixerNode::Master => &mut p.master_automation,
    })
}
fn edit(p: &mut Project, a: &V) -> Reply {
    let op = a["op"].as_str().ok_or("Expected op")?;
    let fields = &a["fields"];
    if fields.get("host_release").is_some() {
        p.version = p.version.max(model::HOST_INSTRUMENT_PROJECT_VERSION)
    }
    if fields.get("midi_input_note").is_some() {
        p.version = p.version.max(model::EXTERNAL_DRUM_PROJECT_VERSION)
    }
    if matches!(op, "routing" | "bus" | "send" | "route" | "sidechain") {
        p.version = p.version.max(model::MIXER_ROUTING_PROJECT_VERSION)
    }
    let track = || field::<Uuid>(a, "track");
    let clip = || field::<Uuid>(a, "clip");
    let target = || field::<MixerNode>(a, "target");
    let id = match op {
        "track" => {
            let id = p.add_track(field(a, "kind")?);
            if let Some(n) = a.get("name") {
                p.find_track_mut(id).unwrap().name = decode(n)?
            }
            id
        }
        "track_set" => {
            let id = track()?;
            patch(
                p.find_track_mut(id).ok_or("Missing track")?,
                fields,
                "name role gain pan muted solo armed monitor audio_input automation mix_locks host_release string_layout midi_input_note auto_freeze_allowed",
            )?;
            id
        }
        "move_track" | "delete_track" => {
            let id = track()?;
            let i = p
                .tracks
                .iter()
                .position(|t| t.id == id)
                .ok_or("Missing track")?;
            let t = p.tracks.remove(i);
            if op == "move_track" {
                let index: usize = field(a, "index")?;
                if index > p.tracks.len() {
                    return Err("Track index out of bounds".into());
                }
                p.tracks.insert(index, t)
            } else {
                if t.clips.iter().any(|c| c.locked) {
                    return Err("Locked material".into());
                }
                p.routing.disconnect_instrument_outputs(id);
                p.prune_raw_ideas();
            }
            id
        }
        "project" => {
            patch(
                p,
                fields,
                "name bpm tempo_map time_signature loop_region sections harmony harmony_generation bass_generation rhythm_settings cache_settings mix_settings auto_mix_settings master_settings master_gain master_automation master_mix_locks",
            )?;
            p.id
        }
        "section" => {
            let s = model::SongSection::new(
                field::<String>(a, "name")?,
                field(a, "start")?,
                field(a, "length")?,
            );
            let id = s.id;
            p.sections.push(s);
            id
        }
        "midi" => {
            let t = p.find_track_mut(track()?).ok_or("Missing track")?;
            if t.kind != TrackKind::Midi {
                return Err("Choose MIDI track".into());
            }
            let c = Clip::midi(
                a["name"].as_str().unwrap_or("MIDI Clip"),
                field(a, "start")?,
                field(a, "length")?,
                field(a, "notes")?,
            );
            let id = c.id;
            t.clips.push(c);
            id
        }
        "notes" | "clip_set" => {
            let c = p.find_clip_mut(clip()?).ok_or("Missing clip")?;
            if c.locked && !(op == "clip_set" && *fields == json!({"locked":false})) {
                return Err("Clip locked".into());
            }
            if op == "clip_set" {
                patch(c, fields, "name locked midi_controls audio_edit")?
            } else {
                let model::ClipContent::Midi { notes } = &mut c.content else {
                    return Err("Not a MIDI clip".into());
                };
                let mut new: Vec<model::Note> = field(a, "notes")?;
                if a["append"] != true {
                    notes.clear()
                }
                notes.append(&mut new);
                notes.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
            }
            c.id
        }
        "move_clip" => {
            p.move_clip(clip()?, track()?, field(a, "start")?)?;
            clip()?
        }
        "trim" => {
            p.trim_clip(clip()?, field(a, "start")?, field(a, "length")?)?;
            clip()?
        }
        "split" => p.split_clip(clip()?, field(a, "beat")?)?,
        "duplicate" => p.duplicate_clip(clip()?)?,
        "crossfade" => {
            p.crossfade_audio_clip(clip()?)?;
            clip()?
        }
        "delete_clip" => {
            if p.find_clip(clip()?).is_some_and(|c| c.locked) {
                return Err("Locked clip".into());
            }
            p.remove_clip(clip()?)?.id
        }
        "bus" => routing::add_bus(p, field::<String>(a, "name")?)?,
        "bus_set" => {
            let id = field(a, "bus")?;
            patch(
                p.routing.find_bus_mut(id).ok_or("Missing bus")?,
                fields,
                "name gain pan muted solo automation sends",
            )?;
            id
        }
        "delete_bus" => {
            let id = field(a, "bus")?;
            routing::remove_bus(p, id)?;
            id
        }
        "route" => {
            let output = field(a, "output")?;
            match target()? {
                MixerNode::Track(id) => routing::set_track_output(p, id, output)?,
                MixerNode::Bus(id) => routing::set_bus_output(p, id, output)?,
                _ => return Err("Cannot reroute master".into()),
            };
            p.id
        }
        "send" => routing::add_send(p, target()?, field(a, "bus")?)?,
        "delete_send" => {
            let id = field(a, "send")?;
            routing::remove_send(p, target()?, id)?;
            id
        }
        "sidechain" => {
            let route: routing::SidechainRoute = field(a, "route")?;
            let id = route.id;
            routing::set_sidechain(p, route)?;
            id
        }
        "routing" => {
            patch(&mut p.routing, fields, "track_routes sidechains")?;
            p.id
        }
        "automation" => {
            let lane = field(a, "lane")?;
            let beat = field::<f64>(a, "beat")?;
            let value = field(a, "value")?;
            let curve = a.get("curve").map(decode).transpose()?.unwrap_or_default();
            automation::ensure_lane_mut(lanes(p, target()?)?, lane)
                .insert_or_update_point(beat, value, curve, None)
        }
        "effect" | "effect_set" | "move_effect" | "delete_effect" => {
            let node = target()?;
            let rack = effect_app::chain_mut(p, node).ok_or("Missing rack")?;
            let index = a.get("index").map(decode::<usize>).transpose()?;
            let i = if op == "effect" {
                let kind: EffectKind = field(a, "kind")?;
                if kind == EffectKind::Vst3 {
                    return Err("Use noctave_load".into());
                }
                let mut fx = AudioEffect::new(kind);
                if let Some(name) = a["preset"].as_str() {
                    fx.settings = EffectSettings::presets(kind)
                        .into_iter()
                        .find(|p| p.name == name)
                        .ok_or("Unknown preset")?
                        .settings
                }
                let i = index.unwrap_or(rack.len());
                if i > rack.len() {
                    return Err("Out of bounds".into());
                }
                rack.insert(i, fx);
                i
            } else {
                let id: Uuid = field(a, "effect")?;
                rack.iter()
                    .position(|f| f.id == id)
                    .ok_or("Missing effect")?
            };
            let id = rack[i].id;
            if op == "delete_effect" {
                rack.remove(i);
                lanes(p, node)?.retain(|l| l.target.effect() != Some(id));
            } else if op == "move_effect" {
                let to = index.ok_or("Missing index")?;
                if to >= rack.len() {
                    return Err("Index outside rack".into());
                }
                let fx = rack.remove(i);
                rack.insert(to, fx);
            } else {
                if let Some(v) = a.get("enabled") {
                    rack[i].enabled = decode(v)?
                }
                if let Some(changes) = a.get("settings") {
                    if !changes.is_object()
                        || changes.get("type").is_some()
                        || rack[i].kind() == EffectKind::Vst3
                    {
                        return Err("Use native settings or noctave_parameters for VST3".into());
                    }
                    let mut settings = json!(rack[i].settings);
                    merge(&mut settings, changes)?;
                    rack[i].settings = decode(&settings)?;
                }
            }
            id
        }
        "native" | "native_set" => {
            use noctave_lab::synth::NativeInstrument;
            let id = track()?;
            let t = p.find_track_mut(id).ok_or("Missing track")?;
            if t.kind != TrackKind::Midi {
                return Err("Use a MIDI track".into());
            }
            if op == "native" {
                t.plugin = None;
                t.native_instrument = Some(match a["kind"].as_str() {
                    Some("Synth") => NativeInstrument::Synth(Default::default()),
                    Some("Drums") => NativeInstrument::Drums(Default::default()),
                    _ => return Err("Use Synth or Drums".into()),
                });
            }
            if let Some(v) = a.get("settings") {
                if !v.is_object() {
                    return Err("Settings must be an object".into());
                }
                macro_rules! change {
                    ($s:ident) => {{
                        let mut val = json!($s);
                        merge(&mut val, v)?;
                        *$s = decode(&val)?
                    }};
                }
                match t.native_instrument.as_mut().ok_or("No native instrument")? {
                    NativeInstrument::Synth(s) => change!(s),
                    NativeInstrument::Drums(s) => change!(s),
                }
            }
            t.render_cache = None;
            p.routing.disconnect_instrument_outputs(id);
            id
        }
        _ => return Err("Unknown edit operation".into()),
    };
    Ok(json!({"id":id}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn batch() -> V {
        json!({"ops":[
        {"op":"track","kind":"Midi","name":"Keys"},
        {"op":"midi","track":"$0","start":0,"length":4,"notes":[{"pitch":60,"velocity":0.75,"start_beat":0,"length_beats":1}]},
        {"op":"track_set","track":"$0","fields":{"gain":0.5,"pan":-0.4}},
        {"op":"effect","target":{"Track":"$0"},"kind":"Gain","settings":{"gain_db":-3.0}},
        {"op":"bus","name":"Return"},
        {"op":"send","target":{"Track":"$0"},"bus":"$4"},
        {"op":"automation","target":{"Track":"$0"},"lane":{"type":"pan"},"beat":1,"value":0.2}
        ]})
    }
    #[test]
    fn transaction_undo_and_stale_revision() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::tests::offline_app(dir.path());
        let rev = app.ui.edit_revision;
        let result = app.remote_edit(&batch()).unwrap();
        let t = &app.ui.project.tracks[0];
        assert_eq!(t.pan, -0.4);
        assert_eq!(t.gain, 0.5);
        assert_eq!(t.effects.len(), 1);
        assert_eq!(t.automation.len(), 1);
        assert_eq!(json!(t.clips[0].id), result["results"][1]["id"]);
        assert!(app.ensure_target(&json!({"revision":rev})).is_err());
        assert_eq!(app.ui.undo_stack.len(), 1);
        app.remote_call("noctave_history", &json!({"direction":"undo"}))
            .unwrap();
        assert!(app.ui.project.tracks.is_empty());
        app.remote_call("noctave_history", &json!({"direction":"redo"}))
            .unwrap();
        assert_eq!(app.ui.project.tracks.len(), 1);
    }
    #[test]
    fn rejected_and_dry_run_leave_session_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::tests::offline_app(dir.path());
        let mut b = batch();
        b["dry_run"] = json!(true);
        app.remote_edit(&b).unwrap();
        b["dry_run"] = json!(false);
        b["ops"][2]["fields"]["pan"] = json!(2);
        assert!(app.remote_edit(&b).is_err());
        assert!(app.ui.project.tracks.is_empty());
        assert!(app.ui.undo_stack.is_empty());
        assert!(!app.ui.dirty);
        assert!(
            app.remote_action(&json!({"action":"StartRecording","data":{"track":Uuid::new_v4()}}))
                .is_err()
        );
        assert!(app.remote_action(&json!({"action":"CleanCache"})).is_err());
    }
    #[test]
    fn params_without_editor_reject_read_only_and_mismatched_instance() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::tests::offline_app(dir.path());
        let id = app.ui.project.add_track(TrackKind::Midi);
        let pl = model::PluginRef {
            class_id: "a".repeat(32),
            path: "fixture.vst3".into(),
            name: "Test".into(),
            state: vec![42],
            parameters: Default::default(),
        };
        app.ui.project.find_track_mut(id).unwrap().plugin = Some(pl.clone());
        let q = Pending {
            track: Some(id),
            effect: None,
            project: app.ui.project.id,
            reference: pl,
            request: Request {
                args: json!({"id":9,"value":0.5}),
                name: String::new(),
                tx: bounded(1).0,
                start: Instant::now(),
            },
        };
        let mut value = plugins::PluginParameter {
            id: 9,
            name: "Gain".into(),
            unit: "".into(),
            value: 0.,
            min: 0.,
            max: 1.,
            default: 0.,
            step_count: 0,
            read_only: true,
            can_automate: true,
            display: "0".into(),
        };
        assert!(app.finish_params(&q, &[value.clone()]).is_err());
        value.read_only = false;
        app.finish_params(&q, &[value.clone()]).unwrap();
        assert!(app.finish_params(&q, &[value]).is_err());
        assert_eq!(
            app.ui.project.tracks[0].plugin.as_ref().unwrap().parameters[&9],
            0.5
        );
        assert_eq!(app.ui.selected_track, None);
        assert!(
            app.remote_read(&json!({"path":"/tracks/0/plugin/state"}))
                .is_err()
        );
    }
    #[test]
    fn action_catalog_and_transport() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::tests::offline_app(dir.path());
        assert!(
            catalog(&json!({})).unwrap()["signatures"]
                .as_array()
                .unwrap()
                .len()
                >= 150
        );
        app.remote_action(&json!({"action":"SetPlaybackStart","data":8}))
            .unwrap();
        assert_eq!(app.playback_start, 8.);
        assert!(app.remote_action(&json!({"action":"Play"})).is_err());
        assert!(
            app.remote_action(&json!({"action":"SetPlaybackStart","data":-1}))
                .is_err()
        );
    }
}
