//! Optional process boundary for native VST3 DSP. Only render/control workers
//! exchange frames. The device callback never opens a socket or waits here.
use super::{
    InstrumentOutputPort as Port, PluginDescriptor as Descriptor, PluginEffect as Effect,
    PluginInstrument as Instrument, PluginNoteEvent as Event, PluginParameter as Parameter,
};
use crate::{
    automation::AutomationLane, instrument_controls::HostReleaseSettings as Hold,
    midi_expression::MidiControl,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use uuid::Uuid;
type R<T> = Result<T, String>;
type Response<T> = crossbeam_channel::Receiver<R<T>>;
fn err(e: impl std::fmt::Display) -> String {
    format!("VST3 worker: {e}")
}
const MAX: usize = 128 * 1024 * 1024;
static ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn enable() {
    ENABLED.store(true, std::sync::atomic::Ordering::Release);
}
fn enabled() -> bool {
    ENABLED.load(std::sync::atomic::Ordering::Acquire)
}
#[derive(Serialize, Deserialize)]
enum Request {
    Init(Descriptor, f64, usize, bool),

    Poll,
    Editor(bool),
    Off,
    Reset,
    Flush,
    Snapshot,
    Restore,
    Params,
    Set(u32, f64),
    Signature(i32, i32),
    Offline,
    Release(HashSet<i32>),
    Hold(Hold),
    Cc(u8, u8),
    Bend(u16),
    Controls(Vec<(usize, MidiControl)>),
    Notes(usize, Vec<(Event, i32)>, f64, i64, f64, bool),
    Bus(usize, usize),
    Insert(
        usize,
        bool,
        f64,
        i64,
        f64,
        bool,
        Option<(Uuid, Vec<AutomationLane>, Vec<f64>)>,
        bool,
    ),
    PauseAutomation,
    Refresh,
}
#[derive(Default, Serialize, Deserialize)]
struct Info {
    latency: u32,
    tail: u32,
    open: bool,
}
#[derive(Serialize, Deserialize)]
struct Caps {
    editor: bool,
    key: bool,
    count: usize,
    ports: Vec<Port>,
}
fn send(stream: &mut TcpStream, header: &impl Serialize, data: &[u8], buf: &mut Vec<u8>) -> R<()> {
    buf.clear();
    buf.resize(8, 0);
    serde_json::to_writer(&mut *buf, header).map_err(err)?;
    let n = buf.len() - 8;
    if n > MAX || data.len() > MAX {
        return Err(err("frame too large"));
    }
    buf[..4].copy_from_slice(&(n as u32).to_le_bytes());
    buf[4..8].copy_from_slice(&(data.len() as u32).to_le_bytes());
    buf.extend_from_slice(data);
    stream.write_all(buf).map_err(err)
}
fn recv<T: serde::de::DeserializeOwned>(
    stream: &mut TcpStream,
    buf: &mut Vec<u8>,
    data: &mut Vec<u8>,
) -> R<T> {
    let mut size = [0; 8];
    stream.read_exact(&mut size).map_err(err)?;
    let n = u32::from_le_bytes(size[..4].try_into().unwrap()) as usize;
    let m = u32::from_le_bytes(size[4..].try_into().unwrap()) as usize;
    if n > MAX || m > MAX {
        return Err(err("invalid frame length"));
    }
    buf.resize(n, 0);
    data.resize(m, 0);
    stream.read_exact(buf).map_err(err)?;
    stream.read_exact(data).map_err(err)?;
    serde_json::from_slice(buf).map_err(err)
}
fn encode<'a>(data: &mut Vec<u8>, samples: impl Iterator<Item = &'a f32>) {
    data.extend(samples.flat_map(|v| v.to_le_bytes()))
}
fn decode<'a>(data: &[u8], samples: impl Iterator<Item = &'a mut f32>) -> R<()> {
    let (words, remainder) = data.as_chunks::<4>();
    let mut chunks = words.iter();
    for sample in samples {
        *sample = f32::from_le_bytes(*chunks.next().ok_or_else(|| err("missing audio"))?);
    }
    if chunks.len() != 0 || !remainder.is_empty() {
        return Err(err("extra audio"));
    }
    Ok(())
}
type Reply = (Info, R<()>);
struct Link {
    socket: TcpStream,
    timeout: u64,
    child: Child,
    buf: Vec<u8>,
    data: Vec<u8>,
    info: Info,
    failed: Option<String>,
    reported: bool,
    offline: bool,
}
impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.socket.shutdown(std::net::Shutdown::Both);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Link {
    fn call(&mut self, req: Request) -> R<()> {
        if let Some(e) = &self.failed {
            return Err(e.clone());
        }
        let result = (|| -> R<Reply> {
            let timeout = if self.offline
                || matches!(
                    req,
                    Request::Init(..)
                        | Request::Snapshot
                        | Request::Restore
                        | Request::Offline
                        | Request::Params
                ) {
                60_000
            } else {
                1500
            };
            if self.timeout != timeout {
                self.socket
                    .set_read_timeout(Some(Duration::from_millis(timeout)))
                    .map_err(err)?;
                self.timeout = timeout;
            }
            send(&mut self.socket, &req, &self.data, &mut self.buf)?;
            recv(&mut self.socket, &mut self.buf, &mut self.data)
        })();
        match result {
            Ok((info, result)) => {
                self.info = info;
                result
            }
            Err(e) => {
                let _ = self.child.kill();
                self.failed = Some(e.clone());
                Err(e)
            }
        }
    }
    fn empty(&mut self, req: Request) -> R<()> {
        self.data.clear();
        self.call(req)
    }
}
struct Remote {
    link: Arc<Mutex<Link>>,
    desc: Descriptor,
    caps: Caps,
    id: Uuid,
    hold: Hold,
    snapshot: Weak<()>,
}
impl Remote {
    fn start(d: &Descriptor, rate: f64, block: usize, fx: bool) -> R<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(err)?;
        listener.set_nonblocking(true).map_err(err)?;
        let key = Uuid::new_v4();
        let mut cmd = Command::new(std::env::current_exe().map_err(err)?);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd
            .arg("--vst-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .map_err(err)?;
        let handshake = (|| -> R<TcpStream> {
            writeln!(
                child.stdin.take().unwrap(),
                "{} {}",
                listener.local_addr().map_err(err)?.port(),
                key
            )
            .map_err(err)?;
            let start = Instant::now();
            loop {
                if start.elapsed() > Duration::from_secs(10)
                    || child.try_wait().map_err(err)?.is_some()
                {
                    return Err(err("startup failed"));
                }
                match listener.accept() {
                    Ok((mut s, _)) => {
                        s.set_nonblocking(false).map_err(err)?;
                        s.set_read_timeout(Some(Duration::from_secs(2)))
                            .map_err(err)?;
                        let mut bytes = [0; 16];
                        s.read_exact(&mut bytes).map_err(err)?;
                        if &bytes != key.as_bytes() {
                            return Err(err("worker mismatch"));
                        }
                        s.set_nodelay(true).map_err(err)?;
                        s.set_write_timeout(Some(Duration::from_secs(5)))
                            .map_err(err)?;
                        return Ok(s);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => return Err(err(e)),
                }
            }
        })();
        let socket = match handshake {
            Ok(s) => s,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        };
        let mut link = Link {
            socket,
            timeout: 0,
            child,
            buf: vec![],
            data: vec![],
            info: Info::default(),
            failed: None,
            reported: false,
            offline: false,
        };
        link.empty(Request::Init(d.clone(), rate, block, fx))?;
        let caps = serde_json::from_slice(&link.data).map_err(err)?;
        Ok(Self {
            link: Arc::new(Mutex::new(link)),
            caps,
            id: Uuid::new_v4(),
            desc: d.clone(),
            hold: Hold::default(),
            snapshot: Weak::new(),
        })
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Link> {
        self.link.lock().unwrap_or_else(|p| p.into_inner())
    }
    fn control(&self, req: Request) -> R<()> {
        let mut l = self.lock();
        let live = matches!(
            req,
            Request::Controls(_)
                | Request::Cc(..)
                | Request::Bend(_)
                | Request::Off
                | Request::Release(_)
                | Request::Hold(_)
                | Request::Signature(..)
                | Request::Reset
        );
        let answer = l.empty(req);
        if live && !l.offline && l.failed.is_some() {
            return Ok(());
        }
        answer
    }
    fn query<T: Send + 'static>(&self, req: Request, convert: fn(&[u8]) -> R<T>) -> R<Response<T>> {
        let link = self.link.clone();
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::Builder::new()
            .name("vst-query".into())
            .spawn(move || {
                let mut l = link.lock().unwrap_or_else(|p| p.into_inner());
                let res = l.empty(req).and_then(|_| convert(&l.data));
                let _ = tx.send(res);
            })
            .map_err(err)?;
        Ok(rx)
    }
}
enum Native {
    Synth(Box<Instrument>),
    Fx(Box<Effect>),
}
macro_rules! both{($p:expr,$f:ident $(,$arg:expr)*)=>{match $p{Native::Synth(x)=>x.$f($($arg),*),Native::Fx(x)=>x.$f($($arg),*)}}}
pub fn worker() -> R<()> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).map_err(err)?;
    let (port, token) = line
        .trim()
        .split_once(' ')
        .ok_or_else(|| err("missing handshake"))?;
    let mut s =
        TcpStream::connect(("127.0.0.1", port.parse::<u16>().map_err(err)?)).map_err(err)?;
    s.set_nodelay(true).map_err(err)?;
    s.write_all(Uuid::parse_str(token).map_err(err)?.as_bytes())
        .map_err(err)?;
    let (mut buf, mut data) = (vec![], vec![]);
    let Request::Init(d, rate, block, fx) = recv(&mut s, &mut buf, &mut data)? else {
        return Err(err("missing init"));
    };
    let loaded = if fx {
        Effect::load(&d, rate, block).map(Box::new).map(Native::Fx)
    } else {
        Instrument::load(&d, rate, block).map(Box::new).map(Native::Synth)
    };
    let mut p = match loaded {
        Ok(p) => p,
        Err(e) => return send(&mut s, &(Info::default(), Err::<(), _>(e)), &[], &mut buf),
    };
    let caps = match &p {
        Native::Synth(x) => Caps {
            editor: x.has_native_editor(),
            key: false,
            count: x.output_bus_count(),
            ports: x.output_ports(),
        },
        Native::Fx(x) => Caps {
            editor: x.has_native_editor(),
            key: x.has_sidechain(),
            count: 0,
            ports: vec![],
        },
    };
    let info = |p: &Native| Info {
        open: both!(p, editor_is_open),
        latency: both!(p, latency_samples),
        tail: both!(p, tail_samples),
    };
    send(
        &mut s,
        &(info(&p), Ok::<_, String>(())),
        &serde_json::to_vec(&caps).map_err(err)?,
        &mut buf,
    )?;
    let (mut left, mut right, mut audio, mut aux) = (
        vec![0.; block],
        vec![0.; block],
        vec![[0.; 2]; block],
        vec![[0.; 2]; block],
    );
    let mut guard = None;
    while let Ok(req) = recv::<Request>(&mut s, &mut buf, &mut data) {
        let mut output = false;
        let result = (|| -> R<()> {
            match req {
                Request::Poll => both!(&mut p, service_editor),
                Request::Editor(open) => {
                    if open {
                        both!(&mut p, open_editor)
                    } else {
                        both!(&mut p, close_editor);
                        Ok(())
                    }
                }
                Request::Flush => both!(&mut p, flush_pending_parameters),
                Request::Snapshot => {
                    data = both!(&p, save_state)?;
                    output = true;
                    Ok(())
                }
                Request::Restore => both!(&mut p, load_state, &data),
                Request::Params => {
                    data = serde_json::to_vec(&both!(&p, parameters)?).map_err(err)?;
                    output = true;
                    Ok(())
                }
                Request::Set(id, v) => both!(&mut p, set_parameter, id, v),
                Request::Signature(n, d) => both!(&mut p, set_time_signature, n, d),
                Request::Offline => both!(&mut p, prepare_offline_render),
                _ => match (&mut p, req) {
                    (Native::Synth(x), Request::Off) => x.panic(),
                    (Native::Synth(x), Request::Release(ids)) => x.release_voices(&ids),
                    (Native::Synth(x), Request::Controls(c)) => x.queue_midi_controls(&c),
                    (Native::Synth(x), Request::Hold(h)) => x.configure_host_release(h),
                    (Native::Synth(x), Request::Cc(k, v)) => x.control_change(k, v),
                    (Native::Synth(x), Request::Bend(v)) => x.pitch_bend(v),
                    (Native::Synth(x), r @ (Request::Notes(..) | Request::Bus(..))) => {
                        let n = match r {
                            Request::Notes(n, e, bpm, pos, beat, on) if n <= block => {
                                x.process_identified_at_beat(
                                    &mut left[..n],
                                    &mut right[..n],
                                    &e,
                                    bpm,
                                    pos,
                                    beat,
                                    on,
                                )?;
                                n
                            }
                            Request::Bus(bus, n) if n <= block => {
                                x.copy_output_bus(bus, &mut left[..n], &mut right[..n])?;
                                n
                            }
                            _ => return Err(err("bad frame count")),
                        };
                        data.clear();
                        encode(&mut data, left[..n].iter().chain(&right[..n]));
                        output = true;
                        Ok(())
                    }
                    (Native::Fx(x), Request::Reset) => x.reset(),
                    (Native::Fx(x), Request::Refresh) => {
                        x.refresh_automation_parameters();
                        Ok(())
                    }
                    (Native::Fx(x), Request::PauseAutomation) => {
                        guard = Some(x.suspend_automation_for_snapshot()?);
                        Ok(())
                    }
                    (Native::Fx(x), Request::Insert(n, key, bpm, pos, beat, on, a, paused))
                        if n <= block =>
                    {
                        if !paused {
                            guard = None
                        }
                        let count = if key { n } else { 0 };
                        decode(
                            &data,
                            audio[..n]
                                .as_flattened_mut()
                                .iter_mut()
                                .chain(aux[..count].as_flattened_mut()),
                        )?;
                        x.process_automated(
                            &mut audio[..n],
                            key.then_some(&aux[..n]),
                            bpm,
                            pos,
                            beat,
                            on,
                            a.as_ref()
                                .map(|(id, lanes, b)| (*id, lanes.as_slice(), b.as_slice())),
                        )?;
                        data.clear();
                        encode(&mut data, audio[..n].as_flattened().iter());
                        output = true;
                        Ok(())
                    }
                    _ => Err(err("unexpected request")),
                },
            }
        })();
        if !output {
            data.clear()
        }
        send(&mut s, &(info(&p), result), &data, &mut buf)?;
    }
    drop(guard);
    Ok(())
}
impl Remote {
    fn read_audio(&self, req: Request, l: &mut [f32], r: &mut [f32]) -> R<()> {
        let mut link = self.lock();
        if let Err(e) = link.empty(req) {
            if link.offline || link.failed.is_none() {
                return Err(e);
            }
            l.fill(0.);
            r.fill(0.);
            return Ok(());
        }
        decode(&link.data, l.iter_mut().chain(r))
    }
}
macro_rules! proxy {
    ($name:ident,$native:ty,$fx:literal) => {
        pub(crate) struct $name(Host<$native>);
        #[allow(dead_code)]
        impl $name {
            pub(crate) fn load(d: &Descriptor, rate: f64, n: usize) -> R<Self> {
                if enabled() {
                    Ok(Self(Host::Worker(Box::new(Remote::start(d, rate, n, $fx)?))))
                } else {
                    Ok(Self(Host::Direct(Box::new(<$native>::load(d, rate, n)?))))
                }
            }
            fn inner(&self) -> &Host<$native> {
                &self.0
            }
            pub fn unavailable(&self)->bool{
                matches!(self.inner(),Host::Worker(p) if p.lock().failed.is_some())
            }
            pub fn instance_id(&self) -> Uuid {
                match self.inner() {
                    Host::Direct(p) => p.instance_id(),
                    Host::Worker(p) => p.id,
                }
            }
            pub fn descriptor(&self) -> &Descriptor {
                match self.inner() {
                    Host::Direct(p) => p.descriptor(),
                    Host::Worker(p) => &p.desc,
                }
            }
            pub fn has_native_editor(&self) -> bool {
                match self.inner() {
                    Host::Direct(p) => p.has_native_editor(),
                    Host::Worker(p) => p.caps.editor,
                }
            }
            pub fn editor_is_open(&self) -> bool {
                match self.inner() {
                    Host::Direct(p) => p.editor_is_open(),
                    Host::Worker(p) => p.lock().info.open,
                }
            }
            pub fn latency_samples(&self) -> u32 {
                match self.inner() {
                    Host::Direct(p) => p.latency_samples(),
                    Host::Worker(p) => p.lock().info.latency,
                }
            }
            pub fn tail_samples(&self) -> u32 {
                match self.inner() {
                    Host::Direct(p) => p.tail_samples(),
                    Host::Worker(p) => p.lock().info.tail,
                }
            }
            pub fn request_editor(&self, open: bool) -> R<()> {
                match self.inner() {
                    Host::Direct(p) => p.request_editor(open),
                    Host::Worker(p) => p.control(Request::Editor(open)),
                }
            }
            pub fn service_editor(&mut self) -> R<()> {
                match &mut self.0 {
                    Host::Direct(p) => p.service_editor(),
                    Host::Worker(p) => {
                        let Ok(mut l) = p.link.try_lock() else {
                            return Ok(());
                        };
                        if let Some(e) = &l.failed {
                            if !l.reported {
                                let msg =
                                    format!("{} offline: {e}. Reload the plug-in.", p.desc.name);
                                l.reported = true;
                                return Err(msg);
                            }
                            return Ok(());
                        }
                        if l.info.open || l.child.try_wait().map_err(err)?.is_some() {
                            l.empty(Request::Poll)?
                        }
                        Ok(())
                    }
                }
            }
            pub fn request_parameters(&self) -> R<Response<Vec<Parameter>>> {
                match self.inner() {
                    Host::Direct(p) => p.request_parameters(),
                    Host::Worker(p) => {
                        p.query(Request::Params, |v| serde_json::from_slice(v).map_err(err))
                    }
                }
            }
            pub fn parameters(&self) -> R<Vec<Parameter>> {
                match self.inner() {
                    Host::Direct(p) => p.parameters(),
                    Host::Worker(p) => {
                        let mut l = p.lock();
                        l.empty(Request::Params)?;
                        serde_json::from_slice(&l.data).map_err(err)
                    }
                }
            }
            pub fn request_state(&self) -> R<Response<Vec<u8>>> {
                match self.inner() {
                    Host::Direct(p) => p.request_state(),
                    Host::Worker(p) => p.query(Request::Snapshot, |v| Ok(v.to_vec())),
                }
            }
            pub fn save_state(&self) -> R<Vec<u8>> {
                match self.inner() {
                    Host::Direct(p) => p.save_state(),
                    Host::Worker(p) => {
                        let mut l = p.lock();
                        l.empty(Request::Snapshot)?;
                        Ok(std::mem::take(&mut l.data))
                    }
                }
            }
            pub fn load_state(&mut self, v: &[u8]) -> R<()> {
                match &mut self.0 {
                    Host::Direct(p) => p.load_state(v),
                    Host::Worker(p) => {
                        let mut l = p.lock();
                        l.data.clear();
                        l.data.extend_from_slice(v);
                        l.call(Request::Restore)
                    }
                }
            }
            pub fn set_parameter(&mut self, id: u32, v: f64) -> R<()> {
                match &mut self.0 {
                    Host::Direct(p) => p.set_parameter(id, v),
                    Host::Worker(p) => p.control(Request::Set(id, v)),
                }
            }
            pub fn flush_pending_parameters(&mut self) -> R<()> {
                match &mut self.0 {
                    Host::Direct(p) => p.flush_pending_parameters(),
                    Host::Worker(p) => p.control(Request::Flush),
                }
            }
            pub fn set_time_signature(&mut self, a: i32, b: i32) -> R<()> {
                match &mut self.0 {
                    Host::Direct(p) => p.set_time_signature(a, b),
                    Host::Worker(p) => p.control(Request::Signature(a, b)),
                }
            }
            pub fn prepare_offline_render(&mut self) -> R<()> {
                match &mut self.0 {
                    Host::Direct(p) => p.prepare_offline_render(),
                    Host::Worker(p) => {
                        let mut l = p.lock();
                        l.offline = true;
                        l.empty(Request::Offline)
                    }
                }
            }
        }
    };
}
enum Host<T> {
    Direct(Box<T>),
    Worker(Box<Remote>),
}
proxy!(HostedInstrument, Instrument, false);
proxy!(HostedEffect, Effect, true);
impl HostedInstrument {
    pub(crate) fn isolated(d: &Descriptor, rate: f64, n: usize) -> R<Self> {
        Ok(Self(Host::Worker(Box::new(Remote::start(d, rate, n, false)?))))
    }
    #[cfg(all(test, windows))]
    pub fn close_editor(&mut self) {
        let _ = self.request_editor(false);
    }
    pub fn output_bus_count(&self) -> usize {
        match self.inner() {
            Host::Direct(p) => p.output_bus_count(),
            Host::Worker(p) => p.caps.count,
        }
    }
    pub fn output_ports(&self) -> Vec<Port> {
        match self.inner() {
            Host::Direct(p) => p.output_ports(),
            Host::Worker(p) => p.caps.ports.clone(),
        }
    }
    pub fn copy_output_bus(&self, b: usize, l: &mut [f32], r: &mut [f32]) -> R<()> {
        match self.inner() {
            Host::Direct(p) => p.copy_output_bus(b, l, r),
            Host::Worker(p) => p.read_audio(Request::Bus(b, l.len()), l, r),
        }
    }
    pub fn configure_host_release(&mut self, h: Hold) -> R<()> {
        match &mut self.0 {
            Host::Direct(p) => p.configure_host_release(h),
            Host::Worker(p) => {
                if h != p.hold {
                    p.control(Request::Hold(h))?;
                    p.hold = h
                }
                Ok(())
            }
        }
    }
    pub fn queue_midi_controls(&self, v: &[(usize, MidiControl)]) -> R<()> {
        if v.is_empty() {
            return Ok(());
        }
        match self.inner() {
            Host::Direct(p) => p.queue_midi_controls(v),
            Host::Worker(p) => p.control(Request::Controls(v.to_vec())),
        }
    }
    pub fn release_voices(&mut self, v: &HashSet<i32>) -> R<()> {
        match &mut self.0 {
            Host::Direct(p) => p.release_voices(v),
            Host::Worker(p) => p.control(Request::Release(v.clone())),
        }
    }
    pub fn panic(&mut self) -> R<()> {
        match &mut self.0 {
            Host::Direct(p) => p.panic(),
            Host::Worker(p) => p.control(Request::Off),
        }
    }
    pub fn pitch_bend(&mut self, v: u16) -> R<()> {
        match &mut self.0 {
            Host::Direct(p) => p.pitch_bend(v),
            Host::Worker(p) => p.control(Request::Bend(v)),
        }
    }
    pub fn control_change(&mut self, k: u8, v: u8) -> R<()> {
        match &mut self.0 {
            Host::Direct(p) => p.control_change(k, v),
            Host::Worker(p) => p.control(Request::Cc(k, v)),
        }
    }
    #[cfg(all(test, windows))]
    pub fn open_hidden_editor(&self) -> R<()> {
        match self.inner() {
            Host::Direct(p) => p.open_hidden_editor(),
            Host::Worker(_) => Err(err("hidden editor unavailable")),
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn process_identified_at_beat(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        e: &[(Event, i32)],
        bpm: f64,
        pos: i64,
        beat: f64,
        on: bool,
    ) -> R<()> {
        match &mut self.0 {
            Host::Direct(p) => p.process_identified_at_beat(l, r, e, bpm, pos, beat, on),
            Host::Worker(p) => p.read_audio(
                Request::Notes(l.len(), e.to_vec(), bpm, pos, beat, on),
                l,
                r,
            ),
        }
    }
}
impl HostedEffect {
    pub fn has_sidechain(&self) -> bool {
        match self.inner() {
            Host::Direct(p) => p.has_sidechain(),
            Host::Worker(p) => p.caps.key,
        }
    }
    pub fn reset(&mut self) -> R<()> {
        match &mut self.0 {
            Host::Direct(p) => p.reset(),
            Host::Worker(p) => p.control(Request::Reset),
        }
    }
    pub fn refresh_automation_parameters(&mut self) {
        match &mut self.0 {
            Host::Direct(p) => p.refresh_automation_parameters(),
            Host::Worker(p) => {
                let _ = p.control(Request::Refresh);
            }
        }
    }
    pub fn suspend_automation_for_snapshot(&mut self) -> R<Arc<()>> {
        match &mut self.0 {
            Host::Direct(p) => p.suspend_automation_for_snapshot(),
            Host::Worker(p) => {
                p.control(Request::PauseAutomation)?;
                let g = Arc::new(());
                p.snapshot = Arc::downgrade(&g);
                Ok(g)
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn process_automated(
        &mut self,
        f: &mut [[f32; 2]],
        key: Option<&[[f32; 2]]>,
        bpm: f64,
        pos: i64,
        beat: f64,
        on: bool,
        a: Option<(Uuid, &[AutomationLane], &[f64])>,
    ) -> R<()> {
        match &mut self.0 {
            Host::Direct(p) => p.process_automated(f, key, bpm, pos, beat, on, a),
            Host::Worker(p) => {
                let mut l = p.lock();
                l.data.clear();
                encode(
                    &mut l.data,
                    f.as_flattened()
                        .iter()
                        .chain(key.unwrap_or_default().as_flattened()),
                );
                let a = a
                    .filter(|(_, lanes, _)| !lanes.is_empty())
                    .map(|(id, lanes, beats)| (id, lanes.to_vec(), beats.to_vec()));
                if let Err(e) = l.call(Request::Insert(
                    f.len(),
                    key.is_some(),
                    bpm,
                    pos,
                    beat,
                    on,
                    a,
                    p.snapshot.strong_count() > 0,
                )) {
                    if !l.offline && l.failed.is_some() {
                        return Ok(());
                    }
                    return Err(e);
                }
                decode(&l.data, f.as_flattened_mut().iter_mut())
            }
        }
    }
}

/// Offline diagnostic. Terminate only our own disposable worker after a real
/// state roundtrip, then verify that the failed instrument renders silence.
pub fn check(path: &std::path::Path) -> R<()> {
    let d = super::probe_descriptors(path)?
        .into_iter()
        .find(|d| d.is_instrument() || d.is_effect())
        .ok_or("No VST3 class")?;
    enable();
    if d.is_effect() {
        let mut p = HostedEffect::load(&d, 48000., 256)?;
        let state = p.save_state()?;
        p.load_state(&state)?;
        let mut f = [[0.1, -0.1]; 256];
        p.process_automated(&mut f, None, 120., 0, 0., true, None)?;
        if let Host::Worker(w) = &p.0 {
            w.lock().child.kill().map_err(err)?;
        }
        f.fill([0.1, -0.1]);
        p.process_automated(&mut f, None, 120., 256, 0.01, true, None)?;
        if f != [[0.1, -0.1]; 256] {
            return Err(err("effect did not bypass"));
        }
    } else {
        let mut p = HostedInstrument::load(&d, 48000., 256)?;
        let state = p.save_state()?;
        p.load_state(&state)?;
        let (mut l, mut r) = ([0.; 256], [0.; 256]);
        let mut peak = 0f32;
        for i in 0..64 {
            let events = [(
                Event {
                    note: 60,
                    velocity: 0.9,
                    on: true,
                    offset: 0,
                },
                1,
            )];
            p.process_identified_at_beat(
                &mut l,
                &mut r,
                if i == 0 { &events } else { &[] },
                120.,
                i * 256,
                i as f64 * 256. / 24000.,
                true,
            )?;
            for x in l.iter().chain(&r) {
                peak = peak.max(x.abs())
            }
        }
        if peak < 1e-6 {
            return Err(err("instrument silent before test"));
        }
        if let Host::Worker(w) = &p.0 {
            w.lock().child.kill().map_err(err)?;
        }
        p.process_identified_at_beat(&mut l, &mut r, &[], 120., 16384, 0.7, true)?;
        if l != [0.; 256] || r != [0.; 256] || p.service_editor().is_ok() {
            return Err(err("missing failure containment"));
        }
        println!("Peak {peak}, state {} bytes", state.len());
    }
    println!("{}: worker loss contained", d.name);
    Ok(())
}
pub fn catalog(path: &std::path::Path) -> R<()> {
    let d = super::probe_descriptors(path)?
        .into_iter()
        .find(|d| d.is_instrument())
        .ok_or("No instrument")?;
    let p = Instrument::load(&d, 48000., 256)?;
    let params = p.parameters()?;
    let programs = p
        .control
        .call(|p, _| p.lock().map_err(err)?.get_units().map_err(err))?
        .into_iter()
        .map(|u| u.programs)
        .max_by_key(Vec::len)
        .unwrap_or_default();
    let choices = params
        .iter()
        .filter(|a| a.step_count > 0 && a.step_count as usize + 1 == programs.len())
        .map(|a| (a.id, &a.name))
        .collect::<Vec<_>>();
    println!(
        "{}",
        serde_json::json!({"source":d.name,"class":d.class_id,"choices":choices,"names":programs})
    );
    Ok(())
}
