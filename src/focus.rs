use std::path::Path;
use std::process::Command;

// OpenCode rewrites its terminal title to "OC | <session title>", so title matching
// alone misses it — hence the process-based lookup below.
const MATCHES: [&str; 3] = ["opencode", "open code", "oc |"];

fn hyprctl_json(command: &str) -> Vec<serde_json::Value> {
    let output = Command::new("hyprctl")
        .args(["-j", command])
        .output()
        .ok();
    let output = match output {
        Some(o) if o.status.success() => o,
        _ => return Vec::new(),
    };
    match serde_json::from_slice::<serde_json::Value>(&output.stdout) {
        Ok(serde_json::Value::Array(items)) => items,
        _ => Vec::new(),
    }
}

fn ppid(pid: i32) -> i32 {
    let stat = match std::fs::read_to_string(format!("/proc/{}/stat", pid)) {
        Ok(stat) => stat,
        Err(_) => return 0,
    };
    let after = match stat.rsplit(')').next() {
        Some(after) => after,
        None => return 0,
    };
    let parts: Vec<&str> = after.split_whitespace().collect();
    // After the ')' the fields are: state ppid ...
    parts.get(1).and_then(|s| s.parse().ok()).unwrap_or(0)
}

fn opencode_pids() -> Vec<i32> {
    let mut pids = Vec::new();
    let entries = match std::fs::read_dir("/proc") {
        Ok(entries) => entries,
        Err(_) => return pids,
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if let Ok(comm) = std::fs::read_to_string(entry.path().join("comm")) {
            if comm.trim() == "opencode" {
                if let Ok(pid) = name.parse::<i32>() {
                    pids.push(pid);
                }
            }
        }
    }
    pids
}

/// PIDs of the terminal windows that (transitively) contain an opencode process.
fn window_hosts() -> Vec<i32> {
    let mut hosts: Vec<i32> = Vec::new();
    for pid in opencode_pids() {
        let mut cur = pid;
        for _ in 0..64 {
            let parent = ppid(cur);
            if parent <= 1 {
                break;
            }
            if !hosts.contains(&parent) {
                hosts.push(parent);
            }
            cur = parent;
        }
    }
    hosts
}

/// Python `line.split(None, 4)`: whitespace runs collapse, last field keeps
/// the remainder of the line.
fn split_max5(line: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = Vec::new();
    let mut rest = line.trim_start();
    for _ in 0..4 {
        if rest.is_empty() {
            break;
        }
        match rest.find(char::is_whitespace) {
            Some(idx) => {
                parts.push(&rest[..idx]);
                rest = rest[idx..].trim_start();
            }
            None => {
                parts.push(rest);
                rest = "";
            }
        }
    }
    if !rest.is_empty() {
        parts.push(rest);
    }
    parts
}

fn focus_with_wmctrl() -> bool {
    if which("wmctrl").is_none() {
        return false;
    }
    let output = match Command::new("wmctrl").arg("-lx").output() {
        Ok(o) if o.status.success() => o,
        _ => return false,
    };
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let parts = split_max5(line);
        if parts.len() < 5 {
            continue;
        }
        let window_id = parts[0];
        let klass = parts[3];
        let title = parts[4];
        let haystack = format!("{} {}", klass, title).to_lowercase();
        if !MATCHES.iter().any(|token| haystack.contains(token)) {
            continue;
        }
        let ok = Command::new("wmctrl")
            .args(["-ia", window_id])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            return true;
        }
    }
    false
}

fn focus_existing_window() -> bool {
    if which("hyprctl").is_some() {
        let hosts = window_hosts();
        for client in hyprctl_json("clients") {
            let title = client
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            let klass = client
                .get("class")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            let pid = client
                .get("pid")
                .and_then(|v| v.as_i64())
                .unwrap_or(0) as i32;
            let token_match = MATCHES
                .iter()
                .any(|token| title.contains(token) || klass.contains(token));
            if !hosts.contains(&pid) && !token_match {
                continue;
            }
            let address = match client.get("address").and_then(|v| v.as_str()) {
                Some(a) => a,
                None => continue,
            };
            // Hyprland ≥0.57 wants a Lua dispatch expression; older builds
            // still take the classic `focuswindow` dispatcher.
            let expr = format!("hl.dsp.focus({{ window = \"address:{}\" }})", address);
            let ok = Command::new("hyprctl")
                .args(["dispatch", &expr])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
                || Command::new("hyprctl")
                    .args(["dispatch", "focuswindow", &format!("address:{}", address)])
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false);
            if ok {
                return true;
            }
        }
        return focus_with_wmctrl();
    }
    focus_with_wmctrl()
}

fn terminal_command() -> Option<Vec<String>> {
    if which("uwsm-app").is_some() && which("alacritty").is_some() {
        return Some(vec![
            "uwsm-app".into(),
            "--".into(),
            "alacritty".into(),
            "-T".into(),
            "OpenCode".into(),
            "-e".into(),
            "opencode".into(),
            "--continue".into(),
        ]);
    }
    let candidates: [(&str, fn() -> Vec<String>); 9] = [
        (
            "alacritty",
            || vec!["alacritty", "-T", "OpenCode", "-e", "opencode", "--continue"]
                .into_iter()
                .map(String::from)
                .collect(),
        ),
        (
            "kitty",
            || vec!["kitty", "--title", "OpenCode", "opencode", "--continue"]
                .into_iter()
                .map(String::from)
                .collect(),
        ),
        (
            "foot",
            || vec!["foot", "-T", "OpenCode", "opencode", "--continue"]
                .into_iter()
                .map(String::from)
                .collect(),
        ),
        (
            "ghostty",
            || vec!["ghostty", "--title=OpenCode", "-e", "opencode", "--continue"]
                .into_iter()
                .map(String::from)
                .collect(),
        ),
        (
            "wezterm",
            || vec!["wezterm", "start", "--", "opencode", "--continue"]
                .into_iter()
                .map(String::from)
                .collect(),
        ),
        (
            "gnome-terminal",
            || vec!["gnome-terminal", "--title=OpenCode", "--", "opencode", "--continue"]
                .into_iter()
                .map(String::from)
                .collect(),
        ),
        (
            "konsole",
            || vec!["konsole", "-p", "tabtitle=OpenCode", "-e", "opencode", "--continue"]
                .into_iter()
                .map(String::from)
                .collect(),
        ),
        (
            "xterm",
            || vec!["xterm", "-T", "OpenCode", "-e", "opencode", "--continue"]
                .into_iter()
                .map(String::from)
                .collect(),
        ),
        (
            "xdg-terminal-exec",
            || vec!["xdg-terminal-exec", "opencode", "--continue"]
                .into_iter()
                .map(String::from)
                .collect(),
        ),
    ];
    for (binary, build) in candidates {
        if which(binary).is_some() {
            return Some(build());
        }
    }
    None
}

fn which(binary: &str) -> Option<std::path::PathBuf> {
    if let Ok(paths) = std::env::var("PATH") {
        for dir in paths.split(':') {
            let candidate = Path::new(dir).join(binary);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn main() -> i32 {
    if focus_existing_window() {
        return 0;
    }
    match terminal_command() {
        None => 1,
        // Fire-and-forget: the bar click handler shouldn't block until the
        // terminal (and its opencode session) exits.
        Some(command) => match Command::new(&command[0]).args(&command[1..]).spawn() {
            Ok(_) => 0,
            Err(_) => 1,
        },
    }
}
