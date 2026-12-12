//! Settings, launch at login and the log file.
//!
//! Settings are plain files in ~/Library/Application Support/noquit/, loaded once
//! and cached; setters update the cache and the file.

use std::cell::Cell;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

const LAUNCH_AGENT_LABEL: &str = "com.local.noquit";
/// Passed by the login item so NoQuit starts quietly.
pub const LOGIN_ARG: &str = "--background";
const DEFAULT_HOLD_MS: u64 = 2000;

struct Cache {
    hold_ms: Cell<u64>,
    hud: Cell<bool>,
    beep: Cell<bool>,
}

thread_local! {
    static CACHE: Cache = Cache {
        hold_ms: Cell::new(read("hold_ms").trim().parse().ok().filter(|&ms| ms > 0).unwrap_or(DEFAULT_HOLD_MS)),
        hud: Cell::new(!path("hud_disabled").exists()),
        beep: Cell::new(!path("beep_disabled").exists()),
    };
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

fn path(name: &str) -> PathBuf {
    let dir = home().join("Library/Application Support/noquit");
    let _ = fs::create_dir_all(&dir);
    dir.join(name)
}

/// Contents of a settings file, or an empty string.
pub fn read(name: &str) -> String {
    fs::read_to_string(path(name)).unwrap_or_default()
}

pub fn write(name: &str, contents: &str) {
    let _ = fs::write(path(name), contents);
}

/// On/off settings default to on; a `<name>_disabled` file turns them off.
fn write_flag(name: &str, on: bool) {
    let file = path(&format!("{name}_disabled"));
    let _ = if on {
        fs::remove_file(file)
    } else {
        fs::write(file, "")
    };
}

/// Milliseconds for one full ring.
pub fn hold_ms() -> u64 {
    CACHE.with(|c| c.hold_ms.get())
}

pub fn set_hold_ms(ms: u64) {
    CACHE.with(|c| c.hold_ms.set(ms));
    write("hold_ms", &ms.to_string());
}

/// Show the ring animation.
pub fn hud() -> bool {
    CACHE.with(|c| c.hud.get())
}

pub fn set_hud(on: bool) {
    CACHE.with(|c| c.hud.set(on));
    write_flag("hud", on);
}

/// Beep when ⌘Q is released before the ring is full.
pub fn beep() -> bool {
    CACHE.with(|c| c.beep.get())
}

pub fn set_beep(on: bool) {
    CACHE.with(|c| c.beep.set(on));
    write_flag("beep", on);
}

// ---------- Launch at login (a LaunchAgent) ----------

fn launch_agent_path() -> PathBuf {
    home().join(format!("Library/LaunchAgents/{LAUNCH_AGENT_LABEL}.plist"))
}

pub fn launch_at_login() -> bool {
    launch_agent_path().exists()
}

pub fn set_launch_at_login(on: bool) -> Result<(), String> {
    let path = launch_agent_path();
    if !on {
        return fs::remove_file(path).map_err(|e| e.to_string());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LAUNCH_AGENT_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
        <string>{LOGIN_ARG}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#,
        exe.display()
    );
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, plist).map_err(|e| e.to_string())
}

// ---------- Log ----------

/// Appends a line to ~/Library/Logs/noquit.log; starts over once it exceeds 1 MB.
pub fn log(msg: &str) {
    let path = home().join("Library/Logs/noquit.log");
    let truncate = fs::metadata(&path).is_ok_and(|m| m.len() > 1 << 20);
    let file = fs::OpenOptions::new()
        .create(true)
        .append(!truncate)
        .write(true)
        .truncate(truncate)
        .open(path);
    if let Ok(mut f) = file {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let _ = writeln!(f, "[{secs}] {msg}");
    }
}
