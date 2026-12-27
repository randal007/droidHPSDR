//! The status port's `/api/…` endpoints: the commands the web interface calls, each under the
//! name the apps' command has, with the same arguments (a JSON object, the interface's names)
//! and result. The config endpoints work on the engine's own config file (the `path` an app
//! passes is ignored: a browser edits the file the engine runs on). The device checks never key
//! the transmitter here; keying goes through the engine's own PTT test (a WebSocket command).
//!
//! Recordings (`log.record`, `crate::record`):
//! * `recordings`: `{"enabled":true,"dir":"..","prefix":"verityrf","format":"flac|wav",
//!   "mode":"session|run","rate":12000,"writing":"NAME"|null,"stopped":bool,"total_bytes":N,
//!   "writing_note":"..","files":[{"name":"..","kind":"audio|sidecar","type":"audio/flac|audio/wav|application/json",
//!   "size":N,"modified":t,"start_utc":".."|null,"duration_s":S|null,"caller":..|null,
//!   "listener":..|null,"writing":bool,"json":"NAME.json"|null,"json_size":N|null},..]}`
//!   newest first; each audio file carries its sidecar's name, a sidecar without its audio is
//!   listed on its own. With recording off: `{"enabled":false,"files":[]}`.
//! * `recording_rotate`: closes the file being written (its sidecar written) and opens the next
//!   one at once; the answer is the closed file's name (an error when none is open: session
//!   mode between links, recording stopped).
//! * `GET /recordings/NAME` (`crate::web`): the file, by a plain name from the list (no `/`,
//!   `\`, `..`): `audio/flac`, `audio/wav` or `application/json`. The file being written is
//!   sent as written so far with `X-VerityRF-Writing: 1` (FLAC: its header gives no length yet
//!   and the last frame may be cut).
//!
//! Log files (`log.*`, `crate::logfiles`):
//! * `logs`: `{"logs":[{"kind":"main|activity|host","path":".."},..],"total_bytes":N,
//!   "files":[{"name":"..","kind":"main|activity|host","path":"..","size":N,"modified":t,
//!   "rotation":0|n,"current":bool},..]}`: the activity log, the host log and standard error
//!   when it is a regular file (`main`), each followed by its rotated copies `NAME.1` … that
//!   exist; files that do not exist are left out. With none: also a `note`.
//! * `GET /logs/NAME` (`crate::web`): the file, by a name from the list (no `/`, `\`, `..`),
//!   as `text/plain; charset=utf-8`; the file being written (`current`) is sent as written so
//!   far with `X-VerityRF-Writing: 1`.
//!
//! Every one of them passes the same guard as the rest of the port (`verityrf_web::guard`: the
//! token from other machines, none from this machine with a local Host).

use std::sync::Arc;

use serde_json::{json, Value};

use crate::config::Config;
use crate::logfiles::LogFiles;
use crate::record::{self, Live};
use crate::tools;
use crate::web::{Api, FileBody};

/// The engine's endpoints (the drift test checks the interface's commands against this list).
pub const ENDPOINTS: &[&str] = &[
    "ui_hints", "engine_state", "engine_restart",
    "config_get", "config_put", "config_check", "config_parse", "config_export",
    "list_devices", "list_trusdx", "list_hid", "usb_devices",
    "test_rigctld", "test_trusdx", "test_cm108", "list_rigs", "rig_info", "test_rig", "rig_apply",
    "input_volume", "set_input_volume",
    "recordings", "recording_rotate", "logs",
];

/// The engine's `/api`.
#[derive(Default)]
pub struct EngineApi {
    /// The config file the engine runs on ("": none; saving then writes the default file).
    pub config_path: String,
    pub status_port: u16,
    pub restart: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The running recorder (None: recording off).
    pub recording: Option<Arc<Live>>,
    /// The log files the engine writes (the `logs` endpoint, `/logs/NAME`).
    pub logs: Arc<LogFiles>,
}

fn s<'a>(a: &'a Value, k: &str) -> &'a str {
    a[k].as_str().unwrap_or("")
}

/// The `config` argument: keys this version does not know are left out (a warning in the
/// log); a known key with a value of the wrong type is an error.
fn config_of(a: &Value) -> Result<Config, String> {
    tools::config_json(&a["config"]).map(|(c, _)| c)
}

fn ok<T: serde::Serialize>(v: T) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

/// What an interface served by `mode` ("engine", "demo", "observer") starts with.
pub fn hints(mode: &str, default_config: &str, endpoints: &[&str]) -> Value {
    json!({
        "addr": "",
        "demo": mode == "demo",
        "view": null,
        "theme": null,
        "default_config": default_config,
        "tray": false,
        "platform": "web",
        "os": std::env::consts::OS,
        "mode": if mode == "observer" { "observer" } else { "engine" },
        "endpoints": endpoints,
        "ui_build": verityrf_web::BUILD_ID,
    })
}

impl EngineApi {
    /// The file the config endpoints read and write.
    pub fn path(&self) -> String {
        if !self.config_path.is_empty() {
            return self.config_path.clone();
        }
        tools::default_config_path()
    }
}

impl Api for EngineApi {
    fn endpoints(&self) -> Vec<&'static str> {
        ENDPOINTS.iter().copied().filter(|e| *e != "engine_restart" || self.restart.is_some()).collect()
    }

    fn call(&self, name: &str, a: &Value) -> Result<Value, String> {
        match name {
            "ui_hints" => Ok(hints("engine", &self.path(), &self.endpoints())),
            "engine_state" => {
                let mut v = json!({"running": true, "pid": std::process::id(), "binary": "",
                                   "status_port": self.status_port, "restart": self.restart.is_some()});
                crate::build_info::add_to(&mut v);
                Ok(v)
            }
            "engine_restart" => match &self.restart {
                Some(r) => {
                    let r = r.clone();
                    // after this answer has gone out
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        r();
                    });
                    Ok(json!("restarting"))
                }
                None => Err("this engine is not restarted from here (its app starts and stops it)".into()),
            },
            "config_get" => {
                let path = self.path();
                let (c, exists, notes) = tools::load(&path)?;
                Ok(json!({"config": c, "exists": exists, "toml": c.to_toml(), "path": path, "notes": notes}))
            }
            "config_put" => {
                let path = self.path();
                if path.is_empty() {
                    return Err("this engine has no config file to write".into());
                }
                let (c, unknown) = tools::config_json(&a["config"])?;
                tools::save(&path, &c, &unknown).map(Value::String)
            }
            "config_check" => {
                let c = config_of(a)?;
                c.check().map(|_| Value::String(c.to_toml()))
            }
            "config_parse" => ok(Config::parse(s(a, "text"))?),
            "config_export" => tools::export_text(&config_of(a)?).map(Value::String),
            "list_devices" => ok(tools::devices(s(a, "backend"))),
            "list_trusdx" => ok(tools::trusdx_ports()),
            "list_hid" => ok(tools::hid_devices()),
            "usb_devices" => ok(tools::usb_devices()),
            _ if name.starts_with("test_") && a["key"].as_bool() == Some(true) => {
                Err("keying goes through the engine's PTT test (Settings › PTT › Test PTT)".into())
            }
            "test_rigctld" => tools::test_rigctld(s(a, "addr"), false).map(Value::String),
            "list_rigs" => ok(tools::list_rigs()),
            "rig_info" => ok(tools::rig_info(a["model"].as_u64().unwrap_or(0) as u32)?),
            "test_rig" => tools::test_rig(&config_of(a)?).map(Value::String),
            "rig_apply" => tools::rig_apply(&config_of(a)?, s(a, "what"), a["fm"].as_bool()).map(Value::String),
            "test_trusdx" => tools::test_trusdx(s(a, "port"), false).map(Value::String),
            "test_cm108" => {
                let gpio = a["gpio"].as_u64().unwrap_or(3).clamp(1, 8) as u8;
                tools::test_cm108(s(a, "device"), gpio, false).map(Value::String)
            }
            "input_volume" => tools::input_volume(s(a, "backend"), s(a, "device")).map(|v| json!(v)),
            "set_input_volume" => {
                let pct = a["pct"].as_u64().unwrap_or(100).min(150) as u32;
                tools::set_input_volume(s(a, "backend"), s(a, "device"), pct).map(|v| json!(v))
            }
            "recordings" => Ok(match &self.recording {
                Some(l) => record::list(l),
                None => json!({"enabled": false, "files": [],
                               "note": "recording is off (Settings › Logging › Record audio, log.record)"}),
            }),
            "recording_rotate" => match &self.recording {
                Some(l) => l.rotate().map(Value::String),
                None => Err("recording is off (log.record)".into()),
            },
            "logs" => Ok(self.logs.json()),
            _ => Err(format!("no endpoint {name}")),
        }
    }

    fn recording(&self, name: &str) -> Result<FileBody, (u16, String)> {
        let l = self.recording.as_ref().ok_or((404, "recording is off (log.record)".to_string()))?;
        let o = record::open_recording(l, name)?;
        let headers = if o.writing {
            vec![("X-VerityRF-Writing".to_string(), "1".to_string())]
        } else {
            Vec::new()
        };
        Ok(FileBody { file: o.file, len: o.len, ctype: o.ctype, name: name.to_string(), headers })
    }

    fn log_file(&self, name: &str) -> Result<FileBody, (u16, String)> {
        self.logs.open(name)
    }
}
