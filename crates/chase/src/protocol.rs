//! The wire format between the `chase` CLI and the in-app probe: one JSON object per line each way.

use serde::{Deserialize, Serialize};

/// How an answer about a selector with no match starts. Nothing was done, so it can be asked again.
pub const NO_TARGET: &str = "nothing matches";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "verb", rename_all = "snake_case")]
pub enum Request {
    /// The semantic tree: every observed element.
    Tree,
    /// Render the window (or one element) to a PNG at `out`.
    Shot {
        selector: Option<String>,
        out: String,
    },
    Click {
        selector: String,
        /// A right click (context menus).
        #[serde(default)]
        right: bool,
    },
    /// Move the pointer to the element's centre without pressing (hover states, menu bars).
    Hover {
        selector: String,
    },
    /// Press at `from` (an element's centre, or `x,y` in window pixels), move by `by` in steps, release.
    Drag {
        from: String,
        by: [f32; 2],
    },
    /// A keystroke in GPUI syntax, e.g. `ctrl-b`, `escape`.
    Key {
        keys: String,
    },
    /// Typed text, one keystroke per character.
    Type {
        text: String,
    },
    /// Host-defined settings, e.g. `theme slate`, `story button/kinds`.
    Set {
        key: String,
        value: String,
    },
    /// Returns after the next frame has been drawn.
    Wait,
    /// Every element matching `selector`, as a JSON array of `Node`s (hidden ones included; check `visible`).
    Query {
        selector: String,
    },
    /// Where the pointer is and the innermost element under it.
    Pointer,
    /// Closes the app (its quit hooks run, as for a normal close).
    Quit,
    /// Scrolls `steps` times by `delta` px over `selector` (or the window centre) and times each frame on the UI
    /// thread: input dispatch, then layout and paint (`Window::draw`), then present.
    /// Scroll `selector` `steps` times by `delta`, or with `keys`, press them in turn; time each dispatch and draw.
    Perf { selector: Option<String>, steps: u32, delta: f32, #[serde(default)] keys: Option<String> },
    /// One measured gate iteration (`gate` blocks in scenarios, `chase perf run`): applies `action` (a key, text,
    /// click, hover, scroll or set), then draws frames until the app is idle again (and, with `until`, until that
    /// selector is visible). The reply is a JSON [`Timing`].
    /// `settle_ms`: keep drawing frames for at least this long after the input (work a timer or a thread delivers later).
    Timed { action: Box<Request>, #[serde(default)] until: Option<String>, #[serde(default)] settle_ms: Option<u64> },
    /// One wheel scroll of `delta` px (positive scrolls down) over `selector` or the window centre.
    Scroll { selector: Option<String>, delta: f32 },
    /// A click with more than `Click` can say: any button (`left`, `right`, `middle`, `back`, `forward`), modifiers held
    /// (`ctrl+shift`), and `clicks` presses in a row (2 is a double-click: down and up with click count 1, then 2).
    /// `selector` is an element or `x,y` in window pixels.
    Mouse {
        selector: String,
        #[serde(default)]
        button: String,
        #[serde(default)]
        mods: String,
        #[serde(default = "one")]
        clicks: u32,
    },
    /// `Drag` with modifiers held through the gesture, and a key pressed at the end of the moves, before the release
    /// (`drag … then key escape`). `button` is as for `Mouse`.
    DragWith {
        from: String,
        by: [f32; 2],
        #[serde(default)]
        mods: String,
        #[serde(default)]
        then_key: Option<String>,
        #[serde(default)]
        button: String,
    },
    /// Presses the left button at `at` (an element or `x,y`) and keeps it down, for a gesture that needs steps of its
    /// own: `MouseMove`s, keys, then `MouseUp`.
    MouseDown {
        at: String,
        #[serde(default)]
        mods: String,
    },
    /// With the button held by `MouseDown`: moves the pointer by `by` from where it is, a frame per step.
    MouseMove {
        by: [f32; 2],
        #[serde(default)]
        mods: String,
    },
    /// Releases the button `MouseDown` holds, where the pointer is.
    MouseUp {
        #[serde(default)]
        mods: String,
    },
    /// Holds `keys` (a keystroke, `space`, `shift-w`) down for `ms`, drawing frames meanwhile, then releases it. After
    /// 500 ms the key repeats as the OS repeats a held key.
    HoldKey { keys: String, ms: u64 },
    /// Presses `keys` and leaves them down (a `KeyUp` ends it).
    KeyDown { keys: String },
    /// Releases `keys`.
    KeyUp { keys: String },
    /// The text of the tooltip that is up, or an error when none is.
    Tooltip,
}

fn one() -> u32 {
    1
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    Ok { text: String },
    Err { message: String },
}

/// What a [`Request::Timed`] measured. `cpu_ms` is the UI thread's own CPU time for the input and everything it set
/// off (wall time when `thread_cpu` is false); `wall_ms` is the clock time from the input to the last of the work,
/// which includes waiting for vsync, for timers and for other processes. `frames` counts the 8 ms ticks that had work.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Timing {
    pub cpu_ms: f64,
    pub wall_ms: f64,
    pub frames: u32,
    pub thread_cpu: bool,
    /// The ticks that had work: milliseconds since the input, and the CPU the tick used. For finding out why.
    #[serde(default)]
    pub trace: Vec<[f32; 2]>,
    /// The most CPU the thread used in any 16 ms (two ticks) from the input on, the input counted in the first: what one
    /// frame of the response cost, which is what a one-frame budget is about when a transition runs on after it.
    #[serde(default)]
    pub peak_ms: f64,
    /// False when the app was still busy when the input went in (it never idled for 60 ms in 5 s before it).
    #[serde(default = "yes")]
    pub rested: bool,
    /// False when the thread was still busy after 5 s (a sample of the first 5 s of it, so something runs on and on).
    #[serde(default = "yes")]
    pub settled: bool,
    /// Why `until` never held, when the wait ran out: how many elements there were and how many matched.
    #[serde(default)]
    pub note: String,
}

fn yes() -> bool {
    true
}

/// One node of the semantic tree.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    /// Element ids from the root, joined with `/`.
    pub path: String,
    pub role: Option<String>,
    pub label: Option<String>,
    pub value: Option<String>,
    pub states: Vec<String>,
    pub bounds: [f32; 4],
    pub visible: bool,
    /// The tooltip that is up, on the element under the pointer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// Modifier keys as scenarios name them: `ctrl`, `shift`, `alt`, `cmd`/`win`/`meta`, joined with `+`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub platform: bool,
}

impl Mods {
    pub fn parse(text: &str) -> Result<Mods, String> {
        let mut mods = Mods::default();
        for part in text.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => mods.ctrl = true,
                "shift" => mods.shift = true,
                "alt" | "option" => mods.alt = true,
                "cmd" | "win" | "windows" | "meta" | "super" => mods.platform = true,
                other => return Err(format!("unknown modifier `{other}` (ctrl, shift, alt, cmd)")),
            }
        }
        Ok(mods)
    }

    pub fn any(self) -> bool {
        self.ctrl || self.shift || self.alt || self.platform
    }
}

/// A mouse button by name: `left` (also empty), `right`, `middle`, `back`, `forward`.
pub fn check_button(name: &str) -> Result<&str, String> {
    match name {
        "" | "left" | "right" | "middle" | "back" | "forward" => Ok(name),
        other => Err(format!("unknown mouse button `{other}` (left, right, middle, back, forward)")),
    }
}

/// A key as a scenario may write it (`Space`, `Esc`, `Shift-Tab`, `ctrl+b`) in GPUI's keystroke syntax (`space`,
/// `escape`, `shift-tab`, `ctrl-b`).
pub fn normalize_key(text: &str) -> String {
    let lower = text.trim().to_ascii_lowercase();
    let separator = if lower.len() > 1 && lower.contains('+') && !lower.ends_with('+') { '+' } else { '-' };
    // A `-` key itself (`-`, `ctrl--`) is not a separator.
    let (modifiers, key) = match lower.rfind(separator) {
        Some(at) if at + 1 < lower.len() => (&lower[..at], &lower[at + 1..]),
        Some(at) if at > 0 && lower[..at].ends_with(separator) => (&lower[..at - 1], &lower[at..]),
        Some(at) if at > 0 => (&lower[..at], &lower[at..]),
        _ => ("", lower.as_str()),
    };
    let key = match key {
        "esc" => "escape",
        "del" => "delete",
        "return" => "enter",
        "pgup" => "pageup",
        "pgdn" => "pagedown",
        "spacebar" => "space",
        other => other,
    };
    let modifiers: Vec<&str> = modifiers.split(separator).filter(|m| !m.is_empty()).collect();
    if modifiers.is_empty() { key.to_string() } else { format!("{}-{key}", modifiers.join("-")) }
}

/// `500ms`, `1.5s`, or a bare number of milliseconds.
pub fn parse_duration_ms(text: &str) -> Result<u64, String> {
    let text = text.trim();
    let (number, scale) = match text.strip_suffix("ms") {
        Some(n) => (n, 1.0),
        None => match text.strip_suffix('s') {
            Some(n) => (n, 1000.0),
            None => (text, 1.0),
        },
    };
    let value: f64 = number.trim().parse().map_err(|_| format!("`{text}` is not a duration (500ms, 1.5s)"))?;
    if !(0.0..=600_000.0).contains(&value) {
        return Err(format!("`{text}` is out of range"));
    }
    Ok((value * scale).round() as u64)
}

impl Node {
    /// `#id` matches the last path segment, `#log/scrollbar` the last segments; `"text"` matches the label;
    /// `role:button "Build"` both.
    pub fn matches(&self, selector: &str) -> bool {
        let selector = selector.trim();
        if let Some(id) = selector.strip_prefix('#') {
            return self.path == id || self.path.ends_with(&format!("/{id}"));
        }
        let (role, label) = match selector.strip_prefix("role:") {
            Some(rest) => {
                let mut parts = rest.splitn(2, ' ');
                (parts.next(), parts.next())
            }
            None => (None, Some(selector)),
        };
        let role_ok = role.is_none_or(|r| self.role.as_deref().is_some_and(|mine| mine.eq_ignore_ascii_case(r)));
        let label_ok = label.map(|l| l.trim().trim_matches('"')).is_none_or(|l| self.label.as_deref() == Some(l));
        role_ok && label_ok
    }

    /// One line per node, sized for agent context.
    pub fn line(&self) -> String {
        let mut s = self.path.clone();
        if let Some(role) = &self.role {
            s = format!("{role} {s}");
        }
        if let Some(label) = &self.label {
            s.push_str(&format!(" \"{label}\""));
        }
        if let Some(value) = &self.value {
            s.push_str(&format!(" = {value:?}"));
        }
        if !self.states.is_empty() {
            s.push_str(&format!(" [{}]", self.states.join(", ")));
        }
        let [x, y, w, h] = self.bounds;
        s.push_str(&format!(" ({x:.0},{y:.0} {w:.0}×{h:.0})"));
        if !self.visible {
            s.push_str(" hidden");
        }
        s
    }
}

/// How a running probe is reached; it announces itself in `sessions_dir()/<pid>.json`.
#[derive(Debug, Serialize, Deserialize)]
pub struct Session {
    pub pid: u32,
    pub port: u16,
    pub target: String,
    /// What `chase` put in [`LAUNCH_ENV`] when it started the app. `None` for an app started by hand.
    pub launch: Option<String>,
}

/// Tells an app that Chase started it, and which launch it is.
pub const LAUNCH_ENV: &str = "CHASE_LAUNCH";

impl Session {
    /// Puts the session where `chase` looks, all of it at once: a reader never finds half a file.
    pub fn announce(&self) -> std::io::Result<()> {
        let file = session_file(self.pid);
        let writing = file.with_extension("tmp");
        std::fs::create_dir_all(sessions_dir())?;
        std::fs::write(&writing, serde_json::to_vec(self)?)?;
        std::fs::rename(&writing, &file)
    }

    /// The session in `bytes` if it is the one launched with `token`. Windows reuses process ids, so the file may
    /// still be an earlier app's.
    pub fn launched_with(bytes: &[u8], token: &str) -> Option<Session> {
        serde_json::from_slice::<Session>(bytes).ok().filter(|s| s.launch.as_deref() == Some(token))
    }
}

pub fn session_file(pid: u32) -> std::path::PathBuf {
    sessions_dir().join(format!("{pid}.json"))
}

/// What a UI-thread panic in the app `pid` said, written by its probe. `chase` reads it when the app stops answering:
/// an app that shows a message box as it dies is still a running process.
pub fn crash_file(pid: u32) -> std::path::PathBuf {
    sessions_dir().join(format!("{pid}.crash"))
}

/// Where probes announce themselves: `chase-sessions` beside the running exe. The app, the story host and the
/// `chase` CLI of one build share a folder (`target/debug`, `target/perf/release`), so a build only ever talks to
/// its own apps, and two worktrees or two agents never pick up each other's session. `CHASE_SESSIONS` overrides it.
pub fn sessions_dir() -> std::path::PathBuf {
    if let Some(dir) = std::env::var_os("CHASE_SESSIONS") {
        return dir.into();
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("chase-sessions")))
        .unwrap_or_else(|| std::env::temp_dir().join("chase"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node() -> Node {
        Node {
            path: "root/toolbar/build".into(),
            role: Some("Button".into()),
            label: Some("Build".into()),
            value: None,
            states: vec![],
            bounds: [0., 0., 10., 10.],
            visible: true,
            tooltip: None,
        }
    }

    #[test]
    fn modifiers_buttons_keys_and_durations() {
        assert_eq!(Mods::parse("ctrl+shift").unwrap(), Mods { ctrl: true, shift: true, ..Mods::default() });
        assert!(!Mods::parse("").unwrap().any());
        assert!(Mods::parse("Cmd").unwrap().platform);
        assert!(Mods::parse("hyper").is_err());
        assert_eq!(check_button("middle"), Ok("middle"));
        assert!(check_button("side").is_err());
        assert_eq!(normalize_key("Esc"), "escape");
        assert_eq!(normalize_key("Space"), "space");
        assert_eq!(normalize_key("Shift-Tab"), "shift-tab");
        assert_eq!(normalize_key("ctrl+b"), "ctrl-b");
        assert_eq!(normalize_key("ctrl-p"), "ctrl-p");
        assert_eq!(normalize_key("ctrl+Del"), "ctrl-delete");
        assert_eq!(normalize_key("-"), "-");
        assert_eq!(normalize_key("ctrl--"), "ctrl--");
        assert_eq!(parse_duration_ms("500ms"), Ok(500));
        assert_eq!(parse_duration_ms("1.5s"), Ok(1500));
        assert_eq!(parse_duration_ms("250"), Ok(250));
        assert!(parse_duration_ms("soon").is_err());
    }

    #[test]
    fn new_requests_round_trip_and_old_lines_still_read() {
        let json = serde_json::to_string(&Request::Mouse { selector: "#a".into(), button: "middle".into(), mods: "ctrl".into(), clicks: 2 }).unwrap();
        assert!(json.contains(r#""verb":"mouse""#));
        // A line from a client that predates the new fields.
        let old: Request = serde_json::from_str(r##"{"verb":"mouse","selector":"#a"}"##).unwrap();
        assert!(matches!(old, Request::Mouse { clicks: 1, .. }));
        let drag: Request = serde_json::from_str(r##"{"verb":"drag_with","from":"#a","by":[1.0,2.0]}"##).unwrap();
        assert!(matches!(drag, Request::DragWith { then_key: None, .. }));
        let node: Node =
            serde_json::from_str(r#"{"path":"a","role":null,"label":null,"value":null,"states":[],"bounds":[0,0,1,1],"visible":true}"#).unwrap();
        assert_eq!(node.tooltip, None);
    }

    #[test]
    fn only_a_whole_announcement_of_this_launch_is_taken() {
        let session = Session { pid: 7, port: 1, target: "app".into(), launch: Some("a".into()) };
        let bytes = serde_json::to_vec(&session).unwrap();
        assert_eq!(Session::launched_with(&bytes, "a").map(|s| s.pid), Some(7));
        assert!(Session::launched_with(&bytes, "b").is_none(), "an earlier app with the same process id");
        assert!(Session::launched_with(&bytes[..bytes.len() / 2], "a").is_none());
        assert!(Session::launched_with(b"", "a").is_none());
    }

    #[test]
    fn selectors_match_by_id_label_and_role() {
        let n = node();
        assert!(n.matches("#build"));
        assert!(n.matches("\"Build\""));
        assert!(n.matches("Build"));
        assert!(n.matches("role:button \"Build\""));
        assert!(n.matches("role:button"));
        assert!(!n.matches("role:checkbox \"Build\""));
        assert!(!n.matches("#run"));
        assert!(n.matches("#toolbar/build"));
        assert!(!n.matches("#bar/build"));
    }
}
