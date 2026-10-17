//! Performance gates: `gate` blocks in scenarios, measured by the probe's `Timed` request and checked against a
//! budgets file. See docs/chase.md ("Perf gates").
//!
//! ```text
//! gate arrow_step warmup 5 runs 30 "Explorer: arrow one row"
//!   before key home
//!   time key down up
//!   after key escape
//! end
//! ```
//!
//! The name is a key in the budgets file's section (`budgets.toml`: `[apex] arrow_step = { ms = 16 }`). Each
//! iteration runs the `before` steps, the one `time` step (measured: the UI thread's own CPU time from the input to
//! the last frame with work in it), then the `after` steps. `time key a b c` and `time type abc` press the next
//! key (or type the next character) each iteration, wrapping round; `time click <sel> until <sel>` also waits for
//! the second selector to be visible, and `settle <ms>` keeps drawing for at least that long (work a debounce timer
//! delivers later). `before every 7 <step>` runs a step on every seventh iteration only. After the warm-up the median must meet the budget and the 95th percentile
//! (nearest rank) may run over it by the file's `p95_slack`, the rule the C# Shots gates used. `gate frame peak` gates
//! the worst single frame (16 ms of CPU) of the response instead of all of it, for one-frame budgets whose response runs
//! on in a transition (a dialog fading in).

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, anyhow, bail};
use chase::protocol::{Request, Timing};

/// One entry of the budgets file's section.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Budget {
    pub ms: f64,
    /// Reported beside the ceiling, never gated.
    pub target: Option<f64>,
}

/// A section of a budgets file and the file's `p95_slack`.
#[derive(Debug, Clone)]
pub struct Budgets {
    pub slack: f64,
    entries: BTreeMap<String, Budget>,
}

impl Budgets {
    /// `section` of the budgets file at `path` (`[apex]` in Apex's `rust/budgets.toml`).
    pub fn load(path: &Path, section: &str) -> anyhow::Result<Budgets> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Budgets::parse(&text, section).with_context(|| format!("in {}", path.display()))
    }

    pub fn parse(text: &str, section: &str) -> anyhow::Result<Budgets> {
        let doc: toml::Table = toml::from_str(text)?;
        let slack = doc.get("defaults").and_then(|d| d.get("p95_slack")).and_then(number).unwrap_or(2.0);
        let table = doc.get(section).and_then(toml::Value::as_table).ok_or_else(|| anyhow!("no [{section}] section"))?;
        let entries = table
            .iter()
            .filter_map(|(name, v)| Some((name.clone(), Budget { ms: v.get("ms").and_then(number)?, target: v.get("target").and_then(number) })))
            .collect();
        Ok(Budgets { slack, entries })
    }

    pub fn get(&self, name: &str) -> anyhow::Result<Budget> {
        self.entries.get(name).copied().ok_or_else(|| anyhow!("the budgets file has no `{name}` with an `ms`"))
    }
}

fn number(v: &toml::Value) -> Option<f64> {
    v.as_float().or_else(|| v.as_integer().map(|i| i as f64))
}

/// Median and nearest-rank 95th percentile of `samples` (sorted in place).
pub fn median_p95(samples: &mut [f64]) -> (f64, f64) {
    samples.sort_by(f64::total_cmp);
    let n = samples.len();
    if n == 0 {
        return (0.0, 0.0);
    }
    let median = if n % 2 == 1 { samples[n / 2] } else { (samples[n / 2 - 1] + samples[n / 2]) / 2.0 };
    let rank = ((n as f64 * 0.95).ceil() as usize).clamp(1, n);
    (median, samples[rank - 1])
}

/// What one gate measured and whether it held.
#[derive(Debug, Clone)]
pub struct Verdict {
    pub pass: bool,
    pub line: String,
}

/// What a gate's iterations measured, for [`judge`].
pub struct Samples {
    pub cpu: Vec<f64>,
    pub peak: Vec<f64>,
    /// Timed runs that began while the app was still busy.
    pub restless: usize,
    /// Timed runs where the thread was still busy after 5 s.
    pub unsettled: usize,
    /// Timed runs after which no frame was drawn: the input did nothing.
    pub blank: usize,
    pub wall: Vec<f64>,
    pub warmup: usize,
    pub thread_cpu: bool,
    /// The last iteration's busy ticks (`CHASE_PERF_TRACE=1` prints them under the verdict).
    pub trace: Vec<[f32; 2]>,
}

/// The gate rule: median at or under the budget, p95 at or under the budget times the slack.
pub fn judge(name: &str, label: &str, budget: Budget, slack: f64, measure: Measure, mut samples: Samples) -> Verdict {
    let (total_median, _) = median_p95(&mut samples.cpu);
    let (peak_median, _) = median_p95(&mut samples.peak);
    let (gated, other, other_name) = match measure {
        Measure::Total => (&mut samples.cpu, peak_median, "worst 16 ms"),
        Measure::Peak => (&mut samples.peak, total_median, "all of it"),
    };
    let (median, p95) = median_p95(gated);
    let max = gated.last().copied().unwrap_or(0.0);
    let (wall_median, wall_p95) = median_p95(&mut samples.wall);
    // A gate whose input draws nothing measures nothing; it would pass at 0 ms whatever the app does.
    let blank_runs = samples.blank * 2 > samples.cpu.len();
    let pass = median <= budget.ms && p95 <= budget.ms * slack && !blank_runs;
    let target = budget.target.map_or(String::new(), |t| {
        format!(" · target {t} ms {}", if median <= t { "met" } else { "not met (reported, not gated)" })
    });
    let line = format!(
        "{} {name}{}  median {median:.2} ms · p95 {p95:.2} ms · max {max:.2} · budget {} ms (p95 limit {}){target} · wall {wall_median:.1} / {wall_p95:.1} · {} runs after {} warm-up · {}",
        if pass { "PASS" } else { "FAIL" },
        if label.is_empty() { String::new() } else { format!(" \"{label}\"") },
        budget.ms,
        budget.ms * slack,
        samples.cpu.len(),
        samples.warmup,
        if samples.thread_cpu { "UI-thread CPU" } else { "wall time (no thread clock)" },
    );
    let restless = if samples.restless > 0 { format!(" · {} runs began with the app still busy", samples.restless) } else { String::new() };
    let unsettled = if samples.unsettled > 0 { format!(" · {} runs were still busy after 5 s (their first 5 s are the sample)", samples.unsettled) } else { String::new() };
    let blank = if samples.blank > 0 {
        format!(" · NO FRAME followed the input in {} of {} runs{}", samples.blank, samples.cpu.len(), if blank_runs { ": it did nothing, so this measures nothing" } else { "" })
    } else {
        String::new()
    };
    let line = format!("{line} · {other_name} median {other:.2} ms{restless}{unsettled}{blank}");
    let mut line = line;
    if std::env::var_os("CHASE_PERF_TRACE").is_some() && !samples.trace.is_empty() {
        let ticks: Vec<String> = samples.trace.iter().map(|[at, cost]| format!("{at:.0}ms:{cost:.1}")).collect();
        line.push_str(&format!("
        last run, busy ticks (since the input: CPU ms): {}", ticks.join(" ")));
    }
    Verdict { pass, line }
}

/// `every 7 key escape` is a step for every seventh iteration (the first included); a plain step is for each.
fn every(rest: &str) -> anyhow::Result<(usize, String)> {
    match rest.strip_prefix("every ") {
        Some(more) => {
            let (n, step) = more.trim().split_once(' ').context("every <n> <step>")?;
            let n = n.parse::<usize>().ok().filter(|n| *n > 0).context("every <n>: a number above 0")?;
            Ok((n, step.trim().to_string()))
        }
        None => Ok((1, rest.to_string())),
    }
}

/// What a gate's sample is: all the CPU the response took, or the worst single frame of it (two 8 ms ticks).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    Total,
    Peak,
}

/// A parsed `gate … end` block.
#[derive(Debug, PartialEq)]
pub struct Gate {
    pub name: String,
    pub label: String,
    pub warmup: usize,
    pub runs: usize,
    pub measure: Measure,
    before: Vec<(usize, String)>,
    after: Vec<(usize, String)>,
    verb: String,
    args: String,
    until: Option<String>,
    settle_ms: Option<u64>,
}

impl Gate {
    /// `header` is the line after `gate`; `body` the lines up to `end`.
    pub fn parse(header: &str, body: &[&str]) -> anyhow::Result<Gate> {
        let (words, label) = match header.split_once('"') {
            Some((words, rest)) => (words, rest.trim_end().strip_suffix('"').context("the gate's label needs a closing quote")?.to_string()),
            None => (header, String::new()),
        };
        let mut words = words.split_whitespace();
        let name = words.next().context("gate <name> [warmup N] [runs N] [\"label\"]")?.to_string();
        let (mut warmup, mut runs, mut measure) = (5, 30, Measure::Total);
        while let Some(word) = words.next() {
            if word == "peak" {
                measure = Measure::Peak;
                continue;
            }
            let value = words.next().with_context(|| format!("{word} needs a number"))?.parse::<usize>().with_context(|| format!("{word} needs a number"))?;
            match word {
                "warmup" => warmup = value,
                "runs" => runs = value,
                other => bail!("unknown gate option `{other}`"),
            }
        }
        if runs == 0 {
            bail!("a gate needs at least one timed run");
        }
        let (mut before, mut after, mut time) = (Vec::new(), Vec::new(), None);
        for line in body {
            let (head, rest) = line.split_once(' ').map_or((*line, ""), |(h, r)| (h, r.trim()));
            match head {
                "before" => before.push(every(rest)?),
                "after" => after.push(every(rest)?),
                "time" if time.is_some() => bail!("a gate has one `time` step"),
                "time" => time = Some(rest.to_string()),
                _ => bail!("in a gate, a line starts with before, time or after: {line}"),
            }
        }
        let time = time.context("a gate needs a `time` step")?;
        let (action, until) = match time.rsplit_once(" until ") {
            Some((action, until)) => (action.trim(), Some(until.trim().to_string())),
            None => (time.as_str(), None),
        };
        let (action, settle_ms) = match action.rsplit_once(" settle ") {
            Some((action, ms)) => (action.trim(), Some(ms.trim().parse::<u64>().context("settle <ms>")?)),
            None => (action, None),
        };
        let (verb, args) = action.split_once(' ').map_or((action, ""), |(v, a)| (v, a.trim()));
        if !["key", "type", "click", "right", "hover", "scroll", "set"].contains(&verb) {
            bail!("`time {verb}` isn't something to measure: key, type, click, right, hover, scroll or set");
        }
        Ok(Gate { name, label, warmup, runs, measure, before, after, verb: verb.into(), args: args.into(), until, settle_ms })
    }

    /// The request for iteration `i`.
    pub fn request(&self, i: usize) -> anyhow::Result<Request> {
        let action = match self.verb.as_str() {
            "key" => {
                let keys: Vec<&str> = self.args.split_whitespace().collect();
                Request::Key { keys: keys.get(i % keys.len().max(1)).context("time key needs a key")?.to_string() }
            }
            "type" => {
                let chars: Vec<char> = self.args.chars().collect();
                Request::Type { text: chars.get(i % chars.len().max(1)).context("time type needs text")?.to_string() }
            }
            "click" => Request::Click { selector: self.args.clone(), right: false },
            "right" => Request::Click { selector: self.args.clone(), right: true },
            "hover" => Request::Hover { selector: self.args.clone() },
            "scroll" => {
                let (delta, selector) = self.args.split_once(' ').map_or((self.args.as_str(), None), |(d, s)| (d, Some(s.trim().to_string())));
                Request::Scroll { selector, delta: delta.parse().context("time scroll <px> [selector]")? }
            }
            "set" => {
                let (key, value) = self.args.split_once(' ').context("time set <key> <value>")?;
                Request::Set { key: key.into(), value: value.into() }
            }
            other => bail!("`time {other}`"),
        };
        Ok(Request::Timed { action: Box::new(action), until: self.until.clone(), settle_ms: self.settle_ms })
    }

    /// Runs the warm-up and the timed iterations. `step` runs an ordinary scenario step (the `before` and `after` lines).
    pub fn run(
        &self,
        budgets: &Budgets,
        step: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        send: &dyn Fn(Request) -> anyhow::Result<String>,
    ) -> anyhow::Result<Verdict> {
        let budget = budgets.get(&self.name)?;
        let mut samples = Samples { cpu: Vec::new(), peak: Vec::new(), restless: 0, unsettled: 0, blank: 0, wall: Vec::new(), warmup: self.warmup, thread_cpu: true, trace: Vec::new() };
        for i in 0..self.warmup + self.runs {
            for (every, line) in &self.before {
                if i % every == 0 {
                    step(line).with_context(|| format!("before: {line}"))?;
                }
            }
            let reply = send(self.request(i)?).with_context(|| format!("iteration {i} of {}", self.name))?;
            let timing: Timing = serde_json::from_str(&reply).with_context(|| format!("reading the timing: {reply}"))?;
            samples.thread_cpu &= timing.thread_cpu;
            samples.trace = timing.trace;
            if i >= self.warmup {
                samples.cpu.push(timing.cpu_ms);
                samples.peak.push(timing.peak_ms.max(0.0));
                samples.restless += usize::from(!timing.rested);
                samples.unsettled += usize::from(!timing.settled);
                samples.blank += usize::from(timing.frames == 0);
                samples.wall.push(timing.wall_ms);
            }
            for (every, line) in &self.after {
                if i % every == 0 {
                    step(line).with_context(|| format!("after: {line}"))?;
                }
            }
        }
        Ok(judge(&self.name, &self.label, budget, budgets.slack, self.measure, samples))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const FILE: &str = "[defaults]\np95_slack = 2.0\n[apex]\nframe = { ms = 16 }\nopen_asset = { ms = 200, target = 100 }\nslope = { max_ratio = 1.2 }\n[other]\nframe = { ms = 5 }\n";

    #[test]
    fn budgets_come_from_the_named_section() {
        let b = Budgets::parse(FILE, "apex").unwrap();
        assert_eq!(b.slack, 2.0);
        assert_eq!(b.get("frame").unwrap(), Budget { ms: 16.0, target: None });
        assert_eq!(b.get("open_asset").unwrap(), Budget { ms: 200.0, target: Some(100.0) });
        assert!(b.get("slope").is_err(), "an entry without ms isn't a time gate");
        assert_eq!(Budgets::parse(FILE, "other").unwrap().get("frame").unwrap().ms, 5.0);
        assert!(Budgets::parse(FILE, "nope").is_err());
    }

    #[test]
    fn median_and_nearest_rank_p95() {
        assert_eq!(median_p95(&mut [3.0, 1.0, 2.0]), (2.0, 3.0));
        assert_eq!(median_p95(&mut [1.0, 2.0, 3.0, 4.0]), (2.5, 4.0));
        let mut thirty: Vec<f64> = (1..=30).map(f64::from).collect();
        assert_eq!(median_p95(&mut thirty), (15.5, 29.0), "nearest rank: ceil(30 * 0.95) = 29th");
    }

    #[test]
    fn the_rule_is_median_within_budget_and_p95_within_slack() {
        let budget = Budget { ms: 16.0, target: None };
        let run = |cpu: &[f64]| judge("frame", "", budget, 2.0, Measure::Total, Samples { cpu: cpu.to_vec(), peak: cpu.to_vec(), restless: 0, unsettled: 0, blank: 0, wall: cpu.to_vec(), warmup: 5, thread_cpu: true, trace: Vec::new() }).pass;
        assert!(run(&[10.0; 30]));
        // p95 between 16 and 32 passes; above 32 fails; a median over 16 fails however low p95 is.
        let mut some_slow = vec![10.0; 28];
        some_slow.extend([30.0, 30.0]);
        assert!(run(&some_slow));
        let mut too_slow = vec![10.0; 27];
        too_slow.extend([40.0, 40.0, 40.0]);
        assert!(!run(&too_slow));
        assert!(!run(&[17.0; 30]));
    }

    #[test]
    fn a_gate_block_parses_and_cycles_its_input() {
        let gate = Gate::parse(r##"filter_keystroke warmup 2 runs 7 "Explorer filter""##, &["before key ctrl-f", "time type ab until #results", "after key escape"]).unwrap();
        assert_eq!((gate.warmup, gate.runs, gate.label.as_str()), (2, 7, "Explorer filter"));
        let sent = |i| match gate.request(i).unwrap() {
            Request::Timed { action, until, .. } => (format!("{action:?}"), until),
            other => panic!("{other:?}"),
        };
        assert!(sent(0).0.contains("\"a\"") && sent(1).0.contains("\"b\"") && sent(2).0.contains("\"a\""));
        assert_eq!(sent(0).1.as_deref(), Some("#results"));
        let keys = Gate::parse("arrow_step", &["time key down up"]).unwrap();
        assert!(format!("{:?}", keys.request(1).unwrap()).contains("\"up\""));
    }

    #[test]
    fn settle_and_every_steps() {
        let gate = Gate::parse("clear", &["before every 3 key ctrl-a", "before wait 400", "time key escape settle 300 until #empty"]).unwrap();
        assert_eq!(gate.settle_ms, Some(300));
        assert_eq!(gate.until.as_deref(), Some("#empty"));
        assert_eq!(gate.before, vec![(3, "key ctrl-a".to_string()), (1, "wait 400".to_string())]);
        assert!(Gate::parse("x", &["before every 0 key a", "time key a"]).is_err());
        assert!(Gate::parse("x", &["time key a settle soon"]).is_err());
    }

    #[test]
    fn a_peak_gate_is_judged_on_its_worst_frame() {
        let gate = Gate::parse("frame peak runs 3", &["time key a"]).unwrap();
        assert_eq!(gate.measure, Measure::Peak);
        let budget = Budget { ms: 16.0, target: None };
        // All of the response is 80 ms (a dialog fading in over many frames) but no frame took more than 12.
        let samples = || Samples { cpu: vec![80.0; 30], peak: vec![12.0; 30], restless: 0, unsettled: 0, blank: 0, wall: vec![250.0; 30], warmup: 5, thread_cpu: true, trace: Vec::new() };
        assert!(judge("frame", "", budget, 2.0, Measure::Peak, samples()).pass);
        let total = judge("frame", "", budget, 2.0, Measure::Total, samples());
        assert!(!total.pass && total.line.contains("worst 16 ms median 12.00"), "{}", total.line);
    }

    #[test]
    fn a_gate_whose_input_draws_nothing_fails() {
        let budget = Budget { ms: 16.0, target: None };
        let samples = |blank| Samples { cpu: vec![0.3; 30], peak: vec![0.3; 30], restless: 0, unsettled: 0, blank, wall: vec![0.1; 30], warmup: 5, thread_cpu: true, trace: Vec::new() };
        let nothing = judge("frame", "", budget, 2.0, Measure::Total, samples(30));
        assert!(!nothing.pass && nothing.line.contains("it did nothing"), "{}", nothing.line);
        // An odd run with no frame is noted, not failed.
        let odd = judge("frame", "", budget, 2.0, Measure::Total, samples(3));
        assert!(odd.pass && odd.line.contains("NO FRAME followed the input in 3 of 30"), "{}", odd.line);
    }

    #[test]
    fn bad_gates_are_refused() {
        assert!(Gate::parse("x", &[]).is_err(), "no time step");
        assert!(Gate::parse("x", &["time key a", "time key b"]).is_err());
        assert!(Gate::parse("x", &["time wait"]).is_err());
        assert!(Gate::parse("x runs 0", &["time key a"]).is_err());
        assert!(Gate::parse("x", &["expect foo"]).is_err());
        assert!(Gate::parse("x speed 3", &["time key a"]).is_err());
    }
}
