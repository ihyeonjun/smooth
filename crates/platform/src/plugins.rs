//! Loading and running `plugin.toml` mini-widgets from `%LOCALAPPDATA%\Smooth\plugins`.
use crate::{util, web};
use serde_json::Value;
use smooth_core::plugin::{self, PluginDef, PluginState, EXAMPLE_TOML};
use std::collections::BTreeMap;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const HTTP_LIMIT: usize = 1 << 20;
const CMD_LIMIT: usize = 256 << 10;
const CMD_TIMEOUT: Duration = Duration::from_secs(15);

/// Folder where users place `<name>/plugin.toml` or `<name>.toml` files.
pub fn dir() -> PathBuf {
    util::data_dir().join("plugins")
}

/// A discovered plugin file, parsed or carrying its parse error.
#[derive(Clone, Debug)]
pub enum Discovered {
    Ok { def: PluginDef, cwd: PathBuf },
    Err { id: String, error: String },
}

/// Scan the plugins folder for `<folder>/plugin.toml` and `<name>.toml`.
pub fn discover() -> Vec<Discovered> {
    let root = dir();
    let Ok(entries) = std::fs::read_dir(&root) else {
        return vec![];
    };
    let mut found: Vec<(String, PathBuf, PathBuf)> = vec![];
    for e in entries.flatten() {
        let path = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            let file = path.join("plugin.toml");
            if file.is_file() {
                let id = e.file_name().to_string_lossy().into_owned();
                found.push((id, file, path));
            }
        } else if ft.is_file() && path.extension().is_some_and(|x| x.eq_ignore_ascii_case("toml")) {
            let id = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if !id.is_empty() {
                found.push((id, path, root.clone()));
            }
        }
    }
    found.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    found
        .into_iter()
        .map(|(id, file, cwd)| match std::fs::read_to_string(&file) {
            Ok(text) => match plugin::parse(&id, &text) {
                Ok(def) => Discovered::Ok { def, cwd },
                Err(error) => Discovered::Err { id, error },
            },
            Err(e) => Discovered::Err { id, error: e.to_string() },
        })
        .collect()
}

/// Create the plugins folder if missing and write a working Bitcoin spot-price example plugin.
pub fn create_example() -> std::io::Result<PathBuf> {
    let folder = dir().join("bitcoin");
    std::fs::create_dir_all(&folder)?;
    let path = folder.join("plugin.toml");
    if !path.exists() {
        std::fs::write(&path, EXAMPLE_TOML)?;
    }
    Ok(path)
}

/// Execute one plugin's HTTP requests or local command and evaluate its bar and card templates.
pub fn run(def: &PluginDef, cwd: &Path, now: i64) -> PluginState {
    let mut data: BTreeMap<String, Value> = BTreeMap::new();
    if !def.command.is_empty() {
        match run_command(&def.command, cwd) {
            Ok(val) => {
                data.insert("data".into(), val);
            }
            Err(e) => return PluginState::failed(def.id.clone(), def.name.clone(), def.description.clone(), def.icon.clone(), def.interval, e, now),
        }
    }
    for req in &def.requests {
        let url = plugin::eval_template(&req.url, &data, now);
        if !plugin::allowed_request_url(&url) {
            return PluginState::failed(def.id.clone(), def.name.clone(), def.description.clone(), def.icon.clone(), def.interval, format!("URL not allowed: {url}"), now);
        }
        let method = req.method.to_ascii_uppercase();
        let headers: Vec<(String, String)> = req.headers.iter().map(|(k, v)| (k.clone(), plugin::eval_template(v, &data, now))).collect();
        let body = req.body.as_ref().map(|b| plugin::eval_template(b, &data, now));
        match web::request(&method, &url, &headers, body.as_deref(), HTTP_LIMIT) {
            Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
                Ok(val) => {
                    data.insert(req.name.clone(), val);
                }
                Err(e) => return PluginState::failed(def.id.clone(), def.name.clone(), def.description.clone(), def.icon.clone(), def.interval, format!("Invalid JSON: {e}"), now),
            },
            Err(e) => return PluginState::failed(def.id.clone(), def.name.clone(), def.description.clone(), def.icon.clone(), def.interval, e.message(), now),
        }
    }
    def.render(&data, now)
}

fn run_command(args: &[String], cwd: &Path) -> Result<Value, String> {
    let (program, rest) = args.split_first().ok_or_else(|| "empty command".to_string())?;
    let mut child = Command::new(program)
        .args(rest)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().ok_or_else(|| "no stdout".to_string())?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(CMD_LIMIT as u64 + 1).read_to_end(&mut buf);
        buf
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let bytes = reader.join().unwrap_or_default();
                if bytes.len() > CMD_LIMIT {
                    return Err("command output too large".into());
                }
                if !status.success() {
                    return Err(format!("exit status {}", status.code().unwrap_or(-1)));
                }
                return serde_json::from_slice::<Value>(&bytes).map_err(|e| format!("Invalid JSON: {e}"));
            }
            Ok(None) if start.elapsed() >= CMD_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("command timed out".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(e) => return Err(e.to_string()),
        }
    }
}
