//! `chase run`: scenario files, so a check made once stays as a regression test. One step per line:
//!
//! ```text
//! # Opening a menu, then pointing at its neighbour, opens the neighbour.
//! click role:button "File"
//! expect "New map or mod…"
//! hover role:button "Edit"
//! expect "Copy log"
//! expect no "New map or mod…"
//! key escape
//! expect no "Copy log"
//! mark role:log
//! drag 0 60 #split-reach-above
//! expect role:log | moved 0 60
//! expect #scrollbar | value ~ of
//! ```
//!
//! `gate` blocks time an interaction against a budgets file (gate.rs, `chase perf run`).
//!
//! Actions: `click`, `right`, `hover`, `key`, `type`, `scroll <px> [sel]`, `drag <dx> <dy> <sel|x,y>`,
//! `set <key> <value>`, `wait [ms]`, `mark <sel>` (remembers bounds for `moved`), `timeout <ms>`, and
//! `shot <name>` (the window, into `--shots <dir>`, for `chase diff`).
//! Richer input (see `parse_input`): `double-click`, `middle`, `mouse-back`/`-forward`, modifiers in front (`ctrl+click`,
//! `shift+drag`), `drag … then key Esc`, `mouse-down`/`mouse-move`/`mouse-up`, `hold <key> <duration>`, `key-down`/`key-up`.
//! Checks: `expect <sel>` (a visible match), `expect no <sel>`, `expect named <sel>` (every visible match has an
//! accessible name), `expect tooltip ["text" | ~ text]`, `expect no tooltip`, and `expect <sel> | <clause>` where the clause is
//! a state (`focused`, `selected`, `checked`, `expanded`, `disabled`), `value ~ <text>` (contains),
//! `value ^= <text>` (starts with), `value = <text>`, `value >= <n>` (also `<=`, `>`, `<`), `tooltip ~ <text>`, or `moved <dx> <dy>` since its `mark` (within 1.5 px).
//! `not` before any clause inverts it: `expect #log/scrollbar | not value = fits`. Checks retry until they
//! hold or the timeout (20 s by default) runs out, so a scenario never sleeps for animations.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow, bail};
use chase::protocol::{Mods, NO_TARGET, Node, Request, check_button, normalize_key, parse_duration_ms};

use crate::gate::{Budgets, Gate, Verdict};

/// Runs every file in order against the current session. Stops a file at its first failing step.
pub fn run(files: &[String], shots: Option<&Path>, send: &dyn Fn(Request) -> anyhow::Result<String>) -> anyhow::Result<String> {
    run_with(files, shots, None, send)
}

/// Like [`run`], and `gate` blocks run against `budgets`. A gate over budget fails its file after the file's other
/// gates have run; without `budgets` a gate is an error.
pub fn run_with(
    files: &[String],
    shots: Option<&Path>,
    budgets: Option<&Budgets>,
    send: &dyn Fn(Request) -> anyhow::Result<String>,
) -> anyhow::Result<String> {
    if files.is_empty() {
        bail!("usage: chase run <scenario.chase>…");
    }
    let mut report = Vec::new();
    let mut failed = 0;
    for file in files {
        let text = std::fs::read_to_string(file).with_context(|| format!("reading {file}"))?;
        let mut gates = Vec::new();
        let outcome = run_one(&text, shots, budgets, &mut gates, send);
        let over = gates.iter().filter(|g| !g.pass).count();
        match outcome {
            Ok(steps) if over == 0 => report.push(format!("PASS {file} ({steps} steps)")),
            Ok(steps) => {
                failed += 1;
                report.push(format!("FAIL {file} ({steps} steps): {over} gate(s) over budget"));
            }
            Err(error) => {
                failed += 1;
                report.push(format!("FAIL {file}:{error:#}"));
            }
        }
        report.extend(gates.iter().map(|g| format!("    {}", g.line)));
    }
    let summary = format!("{} passed, {failed} failed", files.len() - failed);
    report.push(summary);
    if failed > 0 {
        bail!("{}", report.join("\n"));
    }
    Ok(report.join("\n"))
}

fn run_one(
    text: &str,
    shots: Option<&Path>,
    budgets: Option<&Budgets>,
    gates: &mut Vec<Verdict>,
    send: &dyn Fn(Request) -> anyhow::Result<String>,
) -> anyhow::Result<usize> {
    let mut marks: HashMap<String, [f32; 4]> = HashMap::new();
    let mut timeout = Duration::from_secs(20);
    let mut steps = 0;
    let lines: Vec<(usize, &str)> =
        text.lines().enumerate().map(|(n, raw)| (n + 1, raw.trim())).filter(|(_, l)| !l.is_empty() && !l.starts_with('#')).collect();
    let mut at = 0;
    while at < lines.len() {
        let (n, line) = lines[at];
        at += 1;
        steps += 1;
        if line == "gate" || line.starts_with("gate ") {
            let end = lines[at..].iter().position(|(_, l)| *l == "end").ok_or_else(|| anyhow!("{n}: {line}\n    no `end`"))?;
            let body: Vec<&str> = lines[at..at + end].iter().map(|(_, l)| *l).collect();
            at += end + 1;
            let mut run = || -> anyhow::Result<Verdict> {
                let budgets = budgets.context("a gate needs a budgets file: run it with `chase perf run`")?;
                let gate = Gate::parse(line.strip_prefix("gate").unwrap_or("").trim(), &body)?;
                gate.run(budgets, &mut |s| step(s, &mut marks, &mut timeout, shots, send), send)
            };
            gates.push(run().map_err(|e| anyhow!("{n}: {line}\n    {e:#}"))?);
            continue;
        }
        step(line, &mut marks, &mut timeout, shots, send).map_err(|e| anyhow!("{n}: {line}\n    {e:#}"))?;
    }
    Ok(steps)
}

fn step(
    line: &str,
    marks: &mut HashMap<String, [f32; 4]>,
    timeout: &mut Duration,
    shots: Option<&Path>,
    send: &dyn Fn(Request) -> anyhow::Result<String>,
) -> anyhow::Result<()> {
    let (verb, rest) = line.split_once(' ').map_or((line, ""), |(v, r)| (v, r.trim()));
    // The app may still be drawing what a step is about: a step whose target isn't there has done nothing, so it waits.
    let action = |request: Request| -> anyhow::Result<()> {
        until(*timeout, |error| error.to_string().contains(NO_TARGET), || send(request.clone()))?;
        send(Request::Wait)?;
        Ok(())
    };
    if let Some(request) = parse_input(verb, rest)? {
        return action(request);
    }
    match verb {
        "click" => action(Request::Click { selector: rest.into(), right: false }),
        "right" => action(Request::Click { selector: rest.into(), right: true }),
        "hover" => action(Request::Hover { selector: rest.into() }),
        "key" => action(Request::Key { keys: rest.into() }),
        "type" => action(Request::Type { text: rest.into() }),
        "scroll" => {
            let (delta, selector) = rest.split_once(' ').map_or((rest, None), |(d, s)| (d, Some(s.to_string())));
            action(Request::Scroll { selector, delta: delta.parse().context("scroll <px> [selector]")? })
        }
        "drag" => {
            let mut parts = rest.splitn(3, ' ');
            let (dx, dy, from) = (parts.next(), parts.next(), parts.next());
            let (Some(dx), Some(dy), Some(from)) = (dx, dy, from) else { bail!("drag <dx> <dy> <selector|x,y>") };
            action(Request::Drag { from: from.into(), by: [dx.parse().context("dx")?, dy.parse().context("dy")?] })
        }
        "set" => {
            let (key, value) = rest.split_once(' ').context("set <key> <value>")?;
            action(Request::Set { key: key.into(), value: value.into() })
        }
        "wait" => {
            send(Request::Wait)?;
            if !rest.is_empty() {
                std::thread::sleep(Duration::from_millis(rest.parse().context("wait [ms]")?));
            }
            Ok(())
        }
        "timeout" => {
            *timeout = Duration::from_millis(rest.parse().context("timeout <ms>")?);
            Ok(())
        }
        "mark" => {
            let bounds = until(*timeout, |_| true, || Ok(the_one(&visible(rest, send)?, rest)?.bounds))?;
            marks.insert(rest.to_string(), bounds);
            Ok(())
        }
        "expect" => until(*timeout, |_| true, || check(rest, marks, send)),
        "shot" => {
            if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                bail!("shot <name>, letters, digits, - and _");
            }
            let dir = shots.map_or_else(chase::shots_dir, Path::to_path_buf);
            let out = dir.join(format!("{rest}.png"));
            send(Request::Shot { selector: None, out: out.to_string_lossy().into_owned() })?;
            Ok(())
        }
        "capture" => {
            if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                bail!("capture <name>, letters, digits, - and _");
            }
            let dir = shots.map_or_else(chase::shots_dir, Path::to_path_buf);
            // Let the viewport's latest frame reach the compositor first.
            send(Request::Wait)?;
            crate::runner::capture_to(&dir.join(format!("{rest}.png")))?;
            Ok(())
        }
        _ => bail!("unknown step `{verb}`"),
    }
}

/// The input verbs that go beyond a plain `click`, `right`, `hover` and `drag`, as one probe request. `None` for any
/// other verb (and for the plain ones, which keep their original requests).
///
/// - `double-click` (`dblclick`), `triple-click`, `middle`, `mouse-back`, `mouse-forward`, each `<selector|x,y>`;
/// - any of those, `click` and `right` with modifiers in front: `ctrl+click`, `shift+click`, `ctrl+shift+right`;
/// - `drag <dx> <dy> <selector|x,y>` with modifiers (`shift+drag`) and/or `then key <key>` after the target, which
///   presses the key at the end of the moves and before the release;
/// - `mouse-down <selector|x,y>`, `mouse-move <dx> <dy>`, `mouse-up` (modifiers allowed): a gesture in your own steps;
/// - `hold <key> <duration>` (`hold space 500ms`), and `key-down <key>` / `key-up <key>`.
pub fn parse_input(verb: &str, rest: &str) -> anyhow::Result<Option<Request>> {
    let (mods, base) = match verb.rsplit_once('+') {
        Some((mods, base)) => (mods, base),
        None => ("", verb),
    };
    Mods::parse(mods).map_err(|e| anyhow!(e))?;
    let click = |button: &str, clicks: u32| -> anyhow::Result<Option<Request>> {
        if rest.is_empty() {
            bail!("{verb} what? a selector or x,y");
        }
        Ok(Some(Request::Mouse { selector: rest.into(), button: check_button(button).map_err(|e| anyhow!(e))?.into(), mods: mods.into(), clicks }))
    };
    match base {
        "click" if !mods.is_empty() => click("left", 1),
        "right" if !mods.is_empty() => click("right", 1),
        "double-click" | "dblclick" => click("left", 2),
        "triple-click" => click("left", 3),
        "middle" => click("middle", 1),
        "mouse-back" => click("back", 1),
        "mouse-forward" => click("forward", 1),
        "drag" if !mods.is_empty() || rest.contains(" then key ") => {
            let (target, then_key) = match rest.rsplit_once(" then key ") {
                Some((target, key)) => (target.trim(), Some(normalize_key(key))),
                None => (rest, None),
            };
            let mut parts = target.splitn(3, ' ');
            let (dx, dy, from) = (parts.next(), parts.next(), parts.next());
            let (Some(dx), Some(dy), Some(from)) = (dx, dy, from) else { bail!("drag <dx> <dy> <selector|x,y> [then key <key>]") };
            Ok(Some(Request::DragWith {
                from: from.into(),
                by: [dx.parse().context("dx")?, dy.parse().context("dy")?],
                mods: mods.into(),
                then_key,
                button: String::new(),
            }))
        }
        "mouse-down" => {
            if rest.is_empty() {
                bail!("mouse-down <selector|x,y>");
            }
            Ok(Some(Request::MouseDown { at: rest.into(), mods: mods.into() }))
        }
        "mouse-move" => {
            let mut parts = rest.split_whitespace().map(str::parse::<f32>);
            let (Some(Ok(dx)), Some(Ok(dy))) = (parts.next(), parts.next()) else { bail!("mouse-move <dx> <dy>") };
            Ok(Some(Request::MouseMove { by: [dx, dy], mods: mods.into() }))
        }
        "mouse-up" => Ok(Some(Request::MouseUp { mods: mods.into() })),
        "hold" => {
            let (key, time) = rest.rsplit_once(' ').context("hold <key> <duration>, e.g. hold space 500ms")?;
            Ok(Some(Request::HoldKey { keys: normalize_key(key), ms: parse_duration_ms(time).map_err(|e| anyhow!(e))? }))
        }
        "key-down" if !rest.is_empty() => Ok(Some(Request::KeyDown { keys: normalize_key(rest) })),
        "key-up" if !rest.is_empty() => Ok(Some(Request::KeyUp { keys: normalize_key(rest) })),
        _ if !mods.is_empty() => bail!("`{verb}`: modifiers go before click, right, double-click, middle, drag or mouse-down"),
        _ => Ok(None),
    }
}

/// Tries until it works, `timeout` runs out, or it fails in a way that isn't worth trying `again`. The error is the last
/// reason it didn't work.
fn until<T>(
    timeout: Duration,
    again: impl Fn(&anyhow::Error) -> bool,
    mut attempt: impl FnMut() -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let started = Instant::now();
    loop {
        match attempt() {
            Err(error) if again(&error) && started.elapsed() < timeout => std::thread::sleep(Duration::from_millis(80)),
            outcome => return outcome,
        }
    }
}

fn check(rest: &str, marks: &HashMap<String, [f32; 4]>, send: &dyn Fn(Request) -> anyhow::Result<String>) -> anyhow::Result<()> {
    if let Some(selector) = rest.strip_prefix("named ") {
        let found = visible(selector, send)?;
        let unnamed: Vec<String> = found.iter().filter(|n| n.label.as_deref().is_none_or(str::is_empty)).map(Node::line).collect();
        return if unnamed.is_empty() {
            Ok(())
        } else {
            Err(anyhow!("{} without an accessible name:
      {}", unnamed.len(), unnamed.join("
      ")))
        };
    }
    if rest == "tooltip" || rest.starts_with("tooltip ") {
        return tooltip_check(rest["tooltip".len()..].trim(), false, send);
    }
    if rest == "no tooltip" {
        return tooltip_check("", true, send);
    }
    if let Some(selector) = rest.strip_prefix("no ") {
        let found = visible(selector, send)?;
        return match found.first() {
            None => Ok(()),
            Some(node) => Err(anyhow!("still showing: {}", node.line())),
        };
    }
    let (selector, clause) = match rest.split_once(" | ") {
        Some((s, c)) => (s.trim(), Some(c.trim())),
        None => (rest, None),
    };
    let found = visible(selector, send)?;
    let Some(clause) = clause else {
        return if found.is_empty() { Err(anyhow!("nothing visible matches {selector}")) } else { Ok(()) };
    };
    let node = the_one(&found, selector)?;
    let (negated, clause) = match clause.strip_prefix("not ") {
        Some(inner) => (true, inner.trim()),
        None => (false, clause),
    };
    let (holds, seen) = clause_holds(node, clause, marks.get(selector), selector)?;
    match (holds, negated) {
        (true, false) | (false, true) => Ok(()),
        _ => Err(anyhow!("wanted {}{clause}, but {seen}", if negated { "not " } else { "" })),
    }
}

/// `expect tooltip`, `expect tooltip "text"` (exactly), `expect tooltip ~ text` (contains), `expect no tooltip`.
fn tooltip_check(wanted: &str, none: bool, send: &dyn Fn(Request) -> anyhow::Result<String>) -> anyhow::Result<()> {
    let shown = send(Request::Tooltip).ok();
    if none {
        return match shown {
            None => Ok(()),
            Some(text) => Err(anyhow!("a tooltip is showing: {text:?}")),
        };
    }
    let Some(text) = shown else { return Err(anyhow!("no tooltip is showing (hover first; one takes a moment to appear)")) };
    if wanted.is_empty() {
        return Ok(());
    }
    let (contains, wanted) = match wanted.strip_prefix('~') {
        Some(rest) => (true, rest.trim()),
        None => (false, wanted),
    };
    let wanted = wanted.trim_matches('"');
    if (contains && text.contains(wanted)) || text == wanted {
        Ok(())
    } else {
        Err(anyhow!("wanted tooltip {wanted:?}, but it says {text:?}"))
    }
}

/// Whether `clause` holds for `node`, and what was actually there (for the failure message).
fn clause_holds(node: &Node, clause: &str, mark: Option<&[f32; 4]>, selector: &str) -> anyhow::Result<(bool, String)> {
    let value = node.value.clone().unwrap_or_default();
    let seen_value = format!("the value is {:?}", node.value);
    if let Some(text) = clause.strip_prefix("value ~ ") {
        return Ok((value.contains(text), seen_value));
    }
    if let Some(text) = clause.strip_prefix("value ^= ") {
        return Ok((value.starts_with(text), seen_value));
    }
    if let Some(text) = clause.strip_prefix("value = ") {
        return Ok((value == text, seen_value));
    }
    let label = node.label.clone().unwrap_or_default();
    let seen_label = format!("the label is {:?}", node.label);
    if let Some(text) = clause.strip_prefix("label ~ ") {
        return Ok((label.contains(text), seen_label));
    }
    if let Some(text) = clause.strip_prefix("label ^= ") {
        return Ok((label.starts_with(text), seen_label));
    }
    if clause == "value =" {
        return Ok((value.is_empty(), seen_value));
    }
    for op in ["value >= ", "value <= ", "value > ", "value < "] {
        if let Some(limit) = clause.strip_prefix(op) {
            let limit: f64 = limit.trim().parse().with_context(|| format!("{op}<number>"))?;
            let Some(number) = value.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()) else {
                return Ok((false, format!("the value {:?} is not a number", node.value)));
            };
            let holds = match op {
                "value >= " => number >= limit,
                "value <= " => number <= limit,
                "value > " => number > limit,
                _ => number < limit,
            };
            return Ok((holds, seen_value));
        }
    }
    if let Some(text) = clause.strip_prefix("tooltip ~ ") {
        return Ok((node.tooltip.as_deref().is_some_and(|t| t.contains(text)), format!("its tooltip is {:?}", node.tooltip)));
    }
    if let Some(text) = clause.strip_prefix("tooltip = ") {
        return Ok((node.tooltip.as_deref() == Some(text), format!("its tooltip is {:?}", node.tooltip)));
    }
    if let Some(by) = clause.strip_prefix("moved ") {
        let mut parts = by.split_whitespace().map(str::parse::<f32>);
        let (Some(Ok(dx)), Some(Ok(dy))) = (parts.next(), parts.next()) else { bail!("moved <dx> <dy>") };
        let before = mark.with_context(|| format!("no `mark {selector}` before this"))?;
        let (mx, my) = (node.bounds[0] - before[0], node.bounds[1] - before[1]);
        return Ok(((mx - dx).abs() <= 1.5 && (my - dy).abs() <= 1.5, format!("it moved {mx:.1} {my:.1}")));
    }
    if ["focused", "selected", "checked", "expanded", "disabled"].contains(&clause) {
        let has = node.states.iter().any(|s| s == clause);
        return Ok((has, format!("its states are [{}]", node.states.join(", "))));
    }
    bail!("unknown check `{clause}`")
}

fn visible(selector: &str, send: &dyn Fn(Request) -> anyhow::Result<String>) -> anyhow::Result<Vec<Node>> {
    let json = send(Request::Query { selector: selector.into() })?;
    let nodes: Vec<Node> = serde_json::from_str(&json).context("reading the probe's nodes")?;
    Ok(nodes.into_iter().filter(|n| n.visible).collect())
}

fn the_one<'a>(found: &'a [Node], selector: &str) -> anyhow::Result<&'a Node> {
    match found {
        [node] => Ok(node),
        [] => Err(anyhow!("nothing visible matches {selector}")),
        many => Err(anyhow!(
            "{selector} matches {} visible elements; narrow it:\n{}",
            many.len(),
            many.iter().map(|n| format!("      {}", n.line())).collect::<Vec<_>>().join("\n")
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn json(request: Option<Request>) -> String {
        serde_json::to_string(&request.expect("an input verb")).unwrap()
    }

    #[test]
    fn input_verbs_become_requests() {
        let mouse = |verb, rest| json(parse_input(verb, rest).unwrap());
        assert_eq!(mouse("double-click", "#grip"), r##"{"verb":"mouse","selector":"#grip","button":"left","mods":"","clicks":2}"##);
        assert_eq!(mouse("dblclick", "10,20"), r#"{"verb":"mouse","selector":"10,20","button":"left","mods":"","clicks":2}"#);
        assert_eq!(
            mouse("ctrl+click", "role:row \"a\""),
            r#"{"verb":"mouse","selector":"role:row \"a\"","button":"left","mods":"ctrl","clicks":1}"#
        );
        assert!(mouse("ctrl+shift+right", "#r").contains(r#""button":"right","mods":"ctrl+shift""#));
        assert!(mouse("middle", "#r").contains(r#""button":"middle""#));
        assert!(mouse("mouse-back", "#r").contains(r#""button":"back""#));
        assert!(mouse("mouse-forward", "#r").contains(r#""button":"forward""#));
        assert!(mouse("ctrl+double-click", "#r").contains(r#""mods":"ctrl","clicks":2"#));
        assert!(parse_input("click", "#plain").unwrap().is_none(), "a plain click keeps its original request");
        assert!(parse_input("right", "#plain").unwrap().is_none());
        assert!(parse_input("drag", "0 60 #plain").unwrap().is_none());
        assert!(parse_input("key", "ctrl-p").unwrap().is_none());
        assert!(parse_input("hyper+click", "#x").is_err());
        assert!(parse_input("shift+key", "a").is_err(), "modifiers only go before mouse verbs");
        assert!(parse_input("double-click", "").is_err());
    }

    #[test]
    fn drags_carry_modifiers_and_a_key_before_the_release() {
        let drag = |verb, rest| json(parse_input(verb, rest).unwrap());
        assert_eq!(
            drag("shift+drag", "0 60 #seam"),
            r##"{"verb":"drag_with","from":"#seam","by":[0.0,60.0],"mods":"shift","then_key":null,"button":""}"##
        );
        let esc = drag("drag", "-40 10 role:splitter \"Resize\" then key Esc");
        assert!(esc.contains(r#""from":"role:splitter \"Resize\"""#) && esc.contains(r#""then_key":"escape""#), "{esc}");
        assert!(drag("ctrl+drag", "5 5 10,10 then key shift-a").contains(r#""then_key":"shift-a""#));
        assert!(parse_input("drag", "0 60 then key escape").is_err(), "the target is missing");
    }

    #[test]
    fn held_keys_and_buttons() {
        let one = |verb, rest| json(parse_input(verb, rest).unwrap());
        assert_eq!(one("hold", "Space 500ms"), r#"{"verb":"hold_key","keys":"space","ms":500}"#);
        assert_eq!(one("hold", "shift-w 1.5s"), r#"{"verb":"hold_key","keys":"shift-w","ms":1500}"#);
        assert!(parse_input("hold", "space").is_err());
        assert!(parse_input("hold", "space soon").is_err());
        assert_eq!(one("key-down", "Ctrl+Space"), r#"{"verb":"key_down","keys":"ctrl-space"}"#);
        assert_eq!(one("key-up", "Space"), r#"{"verb":"key_up","keys":"space"}"#);
        assert_eq!(one("mouse-down", "#seam"), r##"{"verb":"mouse_down","at":"#seam","mods":""}"##);
        assert_eq!(one("shift+mouse-down", "#seam"), r##"{"verb":"mouse_down","at":"#seam","mods":"shift"}"##);
        assert_eq!(one("mouse-move", "0 -30"), r#"{"verb":"mouse_move","by":[0.0,-30.0],"mods":""}"#);
        assert_eq!(one("mouse-up", ""), r#"{"verb":"mouse_up","mods":""}"#);
        assert!(parse_input("mouse-move", "0").is_err());
    }

    /// Runs `expect <rest>` against a probe that has `tooltip` showing (or not).
    fn expect_with_tooltip(rest: &str, tooltip: Option<&str>) -> anyhow::Result<()> {
        let asked = RefCell::new(Vec::new());
        let send = |request: Request| -> anyhow::Result<String> {
            asked.borrow_mut().push(format!("{request:?}"));
            match request {
                Request::Tooltip => tooltip.map(str::to_string).ok_or_else(|| anyhow!("no tooltip is showing")),
                _ => Ok("[]".into()),
            }
        };
        check(rest, &HashMap::new(), &send)
    }

    #[test]
    fn tooltip_checks() {
        assert!(expect_with_tooltip("tooltip", Some("Lock the preview")).is_ok());
        assert!(expect_with_tooltip("tooltip \"Lock the preview\"", Some("Lock the preview")).is_ok());
        assert!(expect_with_tooltip("tooltip \"Lock\"", Some("Lock the preview")).is_err(), "exact unless ~");
        assert!(expect_with_tooltip("tooltip ~ Lock the", Some("Lock the preview")).is_ok());
        assert!(expect_with_tooltip("tooltip ~ Unlock", Some("Lock the preview")).is_err());
        assert!(expect_with_tooltip("tooltip", None).is_err());
        assert!(expect_with_tooltip("no tooltip", None).is_ok());
        assert!(expect_with_tooltip("no tooltip", Some("x")).is_err());
    }

    #[test]
    fn numeric_and_tooltip_clauses() {
        let mut n = node("40", &["disabled"], 0.);
        assert!(clause_holds(&n, "value >= 40", None, "#s").unwrap().0);
        assert!(clause_holds(&n, "value > 39.5", None, "#s").unwrap().0);
        assert!(!clause_holds(&n, "value < 40", None, "#s").unwrap().0);
        assert!(clause_holds(&n, "value <= 40", None, "#s").unwrap().0);
        assert!(clause_holds(&n, "disabled", None, "#s").unwrap().0);
        n.value = Some("fits".into());
        assert!(!clause_holds(&n, "value > 1", None, "#s").unwrap().0, "a value that is not a number never passes");
        n.tooltip = Some("Resize the preview".into());
        assert!(clause_holds(&n, "tooltip ~ Resize", None, "#s").unwrap().0);
        assert!(clause_holds(&n, "tooltip = Resize the preview", None, "#s").unwrap().0);
        assert!(!clause_holds(&n, "tooltip = Resize", None, "#s").unwrap().0);
        n.label = Some("35 tris  ·  1 LOD  ·  converted by Apex".into());
        assert!(clause_holds(&n, "label ^= 35 tris  ·  1 LOD", None, "#s").unwrap().0);
        assert!(clause_holds(&n, "label ~ converted", None, "#s").unwrap().0);
        assert!(!clause_holds(&n, "label ^= 1 LOD", None, "#s").unwrap().0);
    }


    fn node(value: &str, states: &[&str], y: f32) -> Node {
        Node {
            path: "log/scrollbar".into(),
            role: Some("ScrollBar".into()),
            label: None,
            value: Some(value.into()),
            states: states.iter().map(|s| s.to_string()).collect(),
            bounds: [0., y, 10., 100.],
            visible: true,
            tooltip: None,
        }
    }

    #[test]
    fn value_clauses() {
        let n = node("120 of 840 px", &[], 0.);
        assert!(clause_holds(&n, "value ~ of 840", None, "#s").unwrap().0);
        assert!(clause_holds(&n, "value ^= 120", None, "#s").unwrap().0);
        assert!(!clause_holds(&n, "value ^= 0 of", None, "#s").unwrap().0);
        assert!(!clause_holds(&n, "value = fits", None, "#s").unwrap().0);
    }

    #[test]
    fn states_and_movement() {
        let n = node("fits", &["focused"], 60.);
        assert!(clause_holds(&n, "focused", None, "#s").unwrap().0);
        assert!(!clause_holds(&n, "checked", None, "#s").unwrap().0);
        assert!(clause_holds(&n, "moved 0 60", Some(&[0., 0., 10., 100.]), "#s").unwrap().0);
        assert!(clause_holds(&n, "moved 0 61", Some(&[0., 0., 10., 100.]), "#s").unwrap().0);
        assert!(!clause_holds(&n, "moved 0 40", Some(&[0., 0., 10., 100.]), "#s").unwrap().0);
        assert!(clause_holds(&n, "moved 0 60", None, "#s").is_err(), "moved needs a mark");
        assert!(clause_holds(&n, "wobbly", None, "#s").is_err(), "unknown clauses are errors, not passes");
    }
}
