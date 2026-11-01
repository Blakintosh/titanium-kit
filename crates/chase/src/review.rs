//! `chase review <sweep> [<old-sweep>] [--port 8791]`: a local page for looking at a sweep (`chase sweep`) and
//! pointing at what's wrong with it, instead of reading screenshots one by one.
//!
//! - With an old sweep, each shot shows old | new | the changed pixels (`chase diff`'s threshold), changed ones first.
//! - Hovering a new shot outlines the element under the pointer, from the tree saved beside the shot. Clicking takes
//!   a note on it. Notes go to `<sweep>/notes.json` with the story, the theme, the element's chase selector, role,
//!   label and bounds, so whoever fixes them can find the element and replay it (`chase launch story:<story>`).
//!
//! The page and the notes are local: the server binds 127.0.0.1 and serves only the two sweep folders.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, bail};
use serde_json::{Value, json};

use crate::diff::{Compared, compare, marked};

const PAGE: &str = include_str!("review.html");
/// Where the changed-pixel images go, inside the new sweep.
const DIFF_DIR: &str = "review-diff";

pub fn run(new: &Path, old: Option<&Path>, port: u16) -> anyhow::Result<String> {
    let manifest = |dir: &Path| -> anyhow::Result<Value> {
        let path = dir.join("sweep.json");
        let bytes = std::fs::read(&path).with_context(|| format!("reading {} (make one with `chase sweep`)", path.display()))?;
        Ok(serde_json::from_slice(&bytes)?)
    };
    let new_manifest = manifest(new)?;
    let old_manifest = old.map(manifest).transpose()?;
    let shots = compare_sweeps(new, &new_manifest, old.zip(old_manifest.as_ref()))?;
    let changed = shots.iter().filter(|s| s["status"] != "same").count();
    let api = json!({
        "new": new.display().to_string(),
        "old": old.map(|o| o.display().to_string()),
        "shots": shots,
    });

    let listener = TcpListener::bind(("127.0.0.1", port)).with_context(|| format!("port {port} is taken; pass --port"))?;
    writeln!(
        std::io::stdout(),
        "review: http://127.0.0.1:{port}/ · {} shots{} · notes → {}",
        api["shots"].as_array().map_or(0, Vec::len),
        if old.is_some() { format!(", {changed} changed") } else { String::new() },
        new.join("notes.json").display()
    )?;
    std::io::stdout().flush()?;
    let api = api.to_string();
    for stream in listener.incoming().flatten() {
        if let Err(error) = serve(stream, &api, new, old) {
            writeln!(std::io::stderr(), "review: {error:#}").ok();
        }
    }
    Ok("review stopped".into())
}

/// Every shot of the new sweep (and the old sweep's shots it no longer has), with how it compares, changed first.
fn compare_sweeps(new: &Path, manifest: &Value, old: Option<(&Path, &Value)>) -> anyhow::Result<Vec<Value>> {
    let list = |m: &Value| m["shots"].as_array().cloned().unwrap_or_default();
    let mut shots = Vec::new();
    for shot in list(manifest) {
        let rel = shot["png"].as_str().context("a shot without png in sweep.json")?.to_string();
        let mut entry = json!({ "story": shot["story"], "theme": shot["theme"], "png": rel, "status": "only" });
        if let Some((old_dir, _)) = old {
            let before = old_dir.join(&rel);
            entry["status"] = "new".into();
            if before.exists() {
                let a = image::open(&before).with_context(|| format!("reading {}", before.display()))?.to_rgba8();
                let b = image::open(new.join(&rel)).with_context(|| format!("reading {rel}"))?.to_rgba8();
                match compare(&a, &b) {
                    Compared::Same(noise) => {
                        entry["status"] = "same".into();
                        entry["pixels"] = noise.into();
                    }
                    Compared::Size => entry["status"] = "size".into(),
                    Compared::Changed { pixels, bounds, mask } => {
                        let out = new.join(DIFF_DIR).join(&rel);
                        if let Some(parent) = out.parent() {
                            std::fs::create_dir_all(parent)?;
                        }
                        marked(&b, &mask).save(&out).with_context(|| format!("writing {}", out.display()))?;
                        entry["status"] = "changed".into();
                        entry["pixels"] = pixels.into();
                        entry["bounds"] = json!(bounds);
                    }
                }
            }
        }
        shots.push(entry);
    }
    if let Some((_, old_manifest)) = old {
        for shot in list(old_manifest) {
            if !shots.iter().any(|s| s["png"] == shot["png"]) {
                shots.push(json!({ "story": shot["story"], "theme": shot["theme"], "png": shot["png"], "status": "gone" }));
            }
        }
    }
    let rank = |s: &Value| match s["status"].as_str() {
        Some("changed") => 0,
        Some("size" | "new" | "gone") => 1,
        _ => 2,
    };
    shots.sort_by_key(|s| (rank(s), std::cmp::Reverse(s["pixels"].as_u64().unwrap_or(0))));
    Ok(shots)
}

fn serve(stream: TcpStream, api: &str, new: &Path, old: Option<&Path>) -> anyhow::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let mut length = 0usize;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 || header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut parts = request_line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or("/"));
    let path = target.split('?').next().unwrap_or("/");
    let notes = new.join("notes.json");
    let (status, kind, body): (&str, &str, Vec<u8>) = match (method, path) {
        ("GET", "/") => ("200 OK", "text/html; charset=utf-8", PAGE.as_bytes().to_vec()),
        ("GET", "/api/shots") => ("200 OK", "application/json", api.as_bytes().to_vec()),
        ("GET", "/api/notes") => ("200 OK", "application/json", std::fs::read(&notes).unwrap_or_else(|_| b"[]".to_vec())),
        ("POST", "/api/notes") => {
            if length > 4 << 20 {
                bail!("notes over 4 MB");
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body)?;
            // Only a JSON list is written, pretty, so the file reads well in a diff.
            let list: Vec<Value> = serde_json::from_slice(&body).context("notes must be a JSON list")?;
            std::fs::write(&notes, serde_json::to_vec_pretty(&list)?)?;
            ("200 OK", "application/json", b"{\"saved\":true}".to_vec())
        }
        ("GET", p) => match file_for(p, new, old) {
            Some(file) => match std::fs::read(&file) {
                Ok(bytes) => ("200 OK", content_type(&file), bytes),
                Err(_) => ("404 Not Found", "text/plain", b"not found".to_vec()),
            },
            None => ("404 Not Found", "text/plain", b"not found".to_vec()),
        },
        _ => ("405 Method Not Allowed", "text/plain", b"GET or POST".to_vec()),
    };
    let mut stream = stream;
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(&body)?;
    Ok(())
}

/// `/new/<rel>`, `/old/<rel>` and `/diff/<rel>`, inside their folders only.
fn file_for(path: &str, new: &Path, old: Option<&Path>) -> Option<PathBuf> {
    let (root, rel) = path.trim_start_matches('/').split_once('/')?;
    let base = match root {
        "new" => new.to_path_buf(),
        "old" => old?.to_path_buf(),
        "diff" => new.join(DIFF_DIR),
        _ => return None,
    };
    let rel = Path::new(rel);
    if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    Some(base.join(rel))
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("png") => "image/png",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_stay_inside_the_sweeps() {
        let (new, old) = (Path::new("n"), Path::new("o"));
        assert_eq!(file_for("/new/graphite/button/kinds.png", new, Some(old)), Some(PathBuf::from("n/graphite/button/kinds.png")));
        assert_eq!(file_for("/old/light/a.json", new, Some(old)), Some(PathBuf::from("o/light/a.json")));
        assert_eq!(file_for("/diff/light/a.png", new, None), Some(PathBuf::from("n").join(DIFF_DIR).join("light/a.png")));
        assert_eq!(file_for("/old/light/a.png", new, None), None, "no old sweep, no old files");
        assert_eq!(file_for("/new/../secret.png", new, None), None);
        assert_eq!(file_for("/etc/passwd", new, None), None);
    }
}
