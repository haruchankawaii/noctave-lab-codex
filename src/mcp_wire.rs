//! Private, local-only link between the stdio adapter and an open DAW.
// Each process publishes a fresh capability inside the user's profile.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    path::PathBuf,
};
use uuid::Uuid;

pub const LIMIT: u64 = 4 * 1024 * 1024;
pub fn directory() -> io::Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::other("User profile unavailable"))?;
    Ok(base.join("Noctave Lab").join("mcp"))
}
#[derive(Serialize, Deserialize)]
pub struct Endpoint {
    pub session: Uuid,
    pub port: u16,
    pub secret: Uuid,
}
pub fn receive(input: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut data = Vec::new();
    if input.take(LIMIT + 1).read_until(b'\n', &mut data)? == 0 {
        return Ok(None);
    }
    if data.len() as u64 > LIMIT || !data.ends_with(b"\n") {
        return Err(io::Error::other("Message too long or incomplete"));
    }
    Ok(Some(serde_json::from_slice(&data)?))
}
pub fn send(mut output: impl Write, data: &Value) -> io::Result<()> {
    let mut buf = serde_json::to_vec(data)?;
    if buf.len() as u64 >= LIMIT {
        buf = serde_json::to_vec(
            &json!({"error":"Response too large. Select a smaller page or subtree."}),
        )?
    }
    buf.push(b'\n');
    output.write_all(&buf)?;
    output.flush()
}
