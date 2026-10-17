//! The wire format between the `chase` CLI and the in-app probe: one JSON object per line each way.

use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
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
        }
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
