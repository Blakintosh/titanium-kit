//! The command line. Exit codes: 0 clean, 1 findings (or stale clippy files), 2 the tool itself failed.

use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, bail};

use crate::rules::{self, RULES, Settings, StoryIndex};
use crate::workspace::Workspace;
use crate::{config, docs, finding, gen_clippy};

const USAGE: &str = "\
titanium-lint: the design-system lints Blackbird and Apex share.

usage:
  titanium-lint [--root <workspace>] lint [--json] [<file or folder>...]
      Check the workspace (or just the files named, for an editor hook). Prints
      `path:line RULE-ID message → fix`; --json prints the findings as JSON.
  titanium-lint [--root <workspace>] gen-clippy [--check] [--out <folder>]
      Write every tier's clippy.toml from the kit's tier sources and titanium-lint.toml.
      --check compares instead and fails on a stale file; --out writes somewhere else.
  titanium-lint [--root <workspace>] doc-check
      The kit only: fail when the scale rows of the guide differ from tokens.rs, or when DESIGN.md's generated
      block is stale.
  titanium-lint [--root <workspace>] design-md [--check]
      The kit only: rewrite DESIGN.md's generated block (scales, components, variants) from the code.
  titanium-lint explain <RULE-ID>   What a rule wants, with a broken and a fixed example.
  titanium-lint rules [--json]       Every rule.
  titanium-lint selftest             Every rule trips its broken fixture and passes its fixed one.

The workspace root is the nearest folder with a titanium-lint.toml, unless --root says otherwise.
A bare `titanium-lint <file>...` means `lint <file>...`.
";

pub fn run(args: Vec<String>) -> ExitCode {
    match dispatch(args) {
        Ok(code) => code,
        Err(error) => {
            say_err(&format!("titanium-lint: {error:#}"));
            ExitCode::from(2)
        }
    }
}

fn say(text: &str) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{text}").ok();
}

fn say_err(text: &str) {
    let mut err = std::io::stderr().lock();
    writeln!(err, "{text}").ok();
}

fn dispatch(mut args: Vec<String>) -> anyhow::Result<ExitCode> {
    let mut root = None;
    if let Some(at) = args.iter().position(|a| a == "--root") {
        if at + 1 >= args.len() {
            bail!("--root needs a folder");
        }
        root = Some(PathBuf::from(args.remove(at + 1)));
        args.remove(at);
    }
    let command = args.first().cloned().unwrap_or_default();
    let rest: Vec<String> = args.iter().skip(1).cloned().collect();
    match command.as_str() {
        "lint" => lint(root, &rest),
        "gen-clippy" => gen_clippy(root, &rest),
        "doc-check" => doc_check(root),
        "design-md" => design_md(root, &rest),
        "explain" => explain(&rest),
        "rules" => list_rules(&rest),
        "selftest" => Ok(selftest()),
        "" | "help" | "--help" | "-h" => {
            say(USAGE);
            Ok(ExitCode::SUCCESS)
        }
        _ if command.ends_with(".rs") || command == "--json" || std::path::Path::new(&command).is_dir() => lint(root, &args),
        other => bail!("unknown command `{other}`\n\n{USAGE}"),
    }
}

fn lint(root: Option<PathBuf>, args: &[String]) -> anyhow::Result<ExitCode> {
    let json = args.iter().any(|a| a == "--json");
    let names: Vec<PathBuf> = args.iter().filter(|a| !a.starts_with("--")).map(PathBuf::from).collect();
    let root = config::find_root(root.as_deref())?;
    let config = config::load(&root)?;
    config::validate(&root, &config)?;
    let workspace = Workspace::load(&root)?;
    let settings = Settings::new(&config.lint, workspace.denied.clone());
    let files = if names.is_empty() { workspace.all_files(&config.lint.exclude) } else { workspace.named_files(&names)? };

    // TI-DOC-01 needs each doc crate's stories, so read those crates once if any of their files is being checked.
    let mut stories: std::collections::HashMap<String, StoryIndex> = std::collections::HashMap::new();
    for file in files.iter().filter(|f| settings.doc_crates.contains(&f.krate)) {
        if stories.contains_key(&file.krate) {
            continue;
        }
        let sources: Vec<String> = crate::workspace::crate_sources(&file.crate_dir)
            .iter()
            .filter_map(|path| std::fs::read_to_string(path).ok())
            .collect();
        stories.insert(file.krate.clone(), StoryIndex::from_sources(sources.iter().map(String::as_str)));
    }

    let mut findings = Vec::new();
    for file in &files {
        let source = std::fs::read_to_string(&file.path).with_context(|| format!("reading {}", file.path.display()))?;
        findings.extend(rules::check_source(&file.display, &file.krate, &source, &settings, stories.get(&file.krate)));
    }
    if json {
        say(&finding::json(&findings, files.len()));
    } else {
        for f in &findings {
            say(&f.text());
        }
        if findings.is_empty() {
            say_err(&format!("titanium-lint: {} files, no findings", files.len()));
        } else {
            say_err(&format!(
                "titanium-lint: {} findings in {} files. `titanium-lint explain <RULE-ID>` shows what each rule wants.",
                findings.len(),
                files.len()
            ));
        }
    }
    Ok(if findings.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn gen_clippy(root: Option<PathBuf>, args: &[String]) -> anyhow::Result<ExitCode> {
    let check = args.iter().any(|a| a == "--check");
    let out = args.iter().position(|a| a == "--out").and_then(|at| args.get(at + 1)).map(PathBuf::from);
    let root = config::find_root(root.as_deref())?;
    let config = config::load(&root)?;
    let outcome = gen_clippy::run(&root, &config, &gen_clippy::Options { check, out })?;
    for note in &outcome.notes {
        say(&format!("gen-clippy: {note}"));
    }
    for path in &outcome.written {
        say(&format!("gen-clippy: wrote {path}"));
    }
    for path in &outcome.unchanged {
        say(&format!("gen-clippy: {path} is up to date"));
    }
    for path in &outcome.stale {
        say(&format!("gen-clippy: {path} is stale; run `titanium-lint gen-clippy`"));
    }
    Ok(if outcome.stale.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn doc_check(root: Option<PathBuf>) -> anyhow::Result<ExitCode> {
    let root = config::find_root(root.as_deref())?;
    let config = config::load(&root)?;
    let paths = docs::paths(&root, &config)?;
    let scales = docs::read_scales(&std::fs::read_to_string(&paths.tokens).context("reading tokens.rs")?)?;
    let guide = std::fs::read_to_string(&paths.guide).context("reading the guide")?;
    let mut problems = docs::check_guide(&guide, &scales);
    let design = std::fs::read_to_string(&paths.design).context("reading DESIGN.md")?;
    if docs::splice(&design, &docs::generated_block(&paths)?)? != design {
        problems.push("DESIGN.md: the generated block is stale; run `titanium-lint design-md`".into());
    }
    for problem in &problems {
        say(problem);
    }
    if problems.is_empty() {
        say_err("titanium-lint doc-check: the guide, DESIGN.md and tokens.rs agree");
    }
    Ok(if problems.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn design_md(root: Option<PathBuf>, args: &[String]) -> anyhow::Result<ExitCode> {
    let root = config::find_root(root.as_deref())?;
    let config = config::load(&root)?;
    let paths = docs::paths(&root, &config)?;
    let design = std::fs::read_to_string(&paths.design).context("reading DESIGN.md")?;
    let next = docs::splice(&design, &docs::generated_block(&paths)?)?;
    if args.iter().any(|a| a == "--check") {
        if next != design {
            say("design-md: DESIGN.md is stale; run `titanium-lint design-md`");
            return Ok(ExitCode::FAILURE);
        }
        say("design-md: DESIGN.md is up to date");
    } else if next != design {
        std::fs::write(&paths.design, next).context("writing DESIGN.md")?;
        say("design-md: rewrote the generated block of DESIGN.md");
    } else {
        say("design-md: DESIGN.md is up to date");
    }
    Ok(ExitCode::SUCCESS)
}

fn explain(args: &[String]) -> anyhow::Result<ExitCode> {
    let Some(id) = args.first() else { bail!("explain needs a rule ID; `titanium-lint rules` lists them") };
    let Some(rule) = rules::rule(id) else { bail!("no rule `{id}`; `titanium-lint rules` lists them") };
    let findings = rules::check_fixture("bad.rs", rule.bad);
    let mut text = format!("{}: {}\n\n{}\n\n── Trips the rule ──\n\n{}\n", rule.id, rule.title, rule.why, strip_header(rule.bad));
    for f in findings.iter().filter(|f| f.rule == rule.id) {
        text.push_str(&format!("  {}\n", f.text()));
    }
    text.push_str(&format!("\n── Passes ──\n\n{}", strip_header(rule.good)));
    say(&text);
    Ok(ExitCode::SUCCESS)
}

/// The fixtures' `//! crate:` line is for the selftest, not the reader.
fn strip_header(source: &str) -> String {
    source.lines().filter(|l| !l.trim_start().starts_with("//! crate:")).collect::<Vec<_>>().join("\n")
}

fn list_rules(args: &[String]) -> anyhow::Result<ExitCode> {
    if args.iter().any(|a| a == "--json") {
        let list: Vec<serde_json::Value> =
            RULES.iter().map(|r| serde_json::json!({ "id": r.id, "title": r.title, "why": r.why })).collect();
        say(&serde_json::to_string_pretty(&list)?);
    } else {
        for rule in RULES {
            say(&format!("{:<11} {}", rule.id, rule.title));
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn selftest() -> ExitCode {
    let problems = rules::selftest();
    if problems.is_empty() {
        say(&format!("titanium-lint selftest: all {} rules trip their broken fixture and pass the fixed one", RULES.len()));
        ExitCode::SUCCESS
    } else {
        for problem in &problems {
            say(problem);
        }
        ExitCode::FAILURE
    }
}
