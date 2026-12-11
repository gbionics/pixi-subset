// Copyright (c) 2026 Generative Bionics S.R.L.
// SPDX-License-Identifier: BSD-3-Clause

//! Parse only extension controls. Native arguments are retained as OsStrings;
//! the installed executable's help describes option arity, not a pinned schema.
use miette::{IntoDiagnostic, bail};
use regex::Regex;
use std::{collections::BTreeMap, ffi::OsString, io::IsTerminal, path::PathBuf};

pub const WRAPPED: [&str; 6] = ["install", "run", "shell", "shell-hook", "list", "tree"];
pub const MANAGEMENT: [&str; 4] = ["insert", "exclude", "reset", "show"];

#[derive(Clone, Debug)]
pub struct Invocation {
    pub pixi: PathBuf,
    pub verb: String,
    pub args: Vec<OsString>,
}

impl Invocation {
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> miette::Result<Option<Self>> {
        let mut arguments = arguments.into_iter();
        let mut prefix = Vec::new();
        let mut pixi = std::env::var_os("PIXI_SUBSET_PIXI")
            .map(PathBuf::from)
            .unwrap_or_else(|| "pixi".into());
        while let Some(arg) = arguments.next() {
            let text = arg.to_string_lossy();
            if text == "--pixi" {
                pixi = arguments
                    .next()
                    .ok_or_else(|| miette::miette!("--pixi needs a path"))?
                    .into();
            } else if let Some(path) = text.strip_prefix("--pixi=") {
                pixi = path.into();
            } else if matches!(text.as_ref(), "--help" | "-h") {
                print_help(&prefix);
                return Ok(None);
            } else if text == "--version" || text == "-V" {
                println!("pixi-subset {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            } else if WRAPPED.contains(&canonical_verb(&text))
                || MANAGEMENT.contains(&text.as_ref())
                || text == "doctor"
            {
                let verb = canonical_verb(&text).to_owned();
                prefix.extend(arguments);
                return Ok(Some(Self {
                    pixi,
                    verb,
                    args: prefix,
                }));
            } else if text.starts_with('-') {
                let needs_value = [
                    "--manifest-path",
                    "-m",
                    "--workspace",
                    "-w",
                    "--environment",
                    "-e",
                    "--config-file",
                    "--color",
                ]
                .contains(&text.as_ref());
                prefix.push(arg);
                if needs_value {
                    prefix.push(arguments.next().ok_or_else(|| {
                        miette::miette!("missing option value before subcommand")
                    })?);
                }
            } else if let Some(renamed) = match text.as_ref() {
                "include" => Some("insert"),
                "remove" => Some("exclude"),
                _ => None,
            } {
                bail!("`pixi subset {text}` is not a subset command; use `pixi subset {renamed}`");
            } else {
                bail!("unknown subset command {text}; use `pixi subset --help`");
            }
        }
        print_help(&prefix);
        Ok(None)
    }
}

/// Mirror native Pixi's `--color`/`PIXI_COLOR` choice for our own help text.
pub fn use_color(prefix: &[OsString]) -> bool {
    let mut choice = std::env::var("PIXI_COLOR").ok();
    let mut arguments = prefix.iter().map(|arg| arg.to_string_lossy());
    while let Some(arg) = arguments.next() {
        if arg == "--color" {
            choice = arguments.next().map(Into::into);
        } else if let Some(value) = arg.strip_prefix("--color=") {
            choice = Some(value.into());
        }
    }
    match choice.as_deref() {
        Some("always") => true,
        Some("never") => false,
        _ => {
            std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
                && std::io::stdout().is_terminal()
        }
    }
}

/// Top-level help laid out and styled like native `pixi --help`.
pub fn help_text(color: bool) -> String {
    const SECTIONS: [(&str, &[(&str, &str)]); 4] = [
        (
            "Subset Commands",
            &[
                (
                    "insert",
                    "Insert packages into the subset, or all of them with --all",
                ),
                (
                    "exclude",
                    "Exclude packages from the subset, or all of them with --all",
                ),
                (
                    "reset",
                    "Go back to the default subset defined by the workspace",
                ),
                ("show", "Show the packages explicitly in the subset"),
            ],
        ),
        (
            "Wrapped Pixi Commands",
            &[
                (
                    "install",
                    "Install the subset packages and their dependencies [alias: i]",
                ),
                (
                    "run",
                    "Install the subset, then run a task or command [alias: r]",
                ),
                ("shell", "Install the subset, then start a shell [alias: s]"),
                (
                    "shell-hook",
                    "Install the subset, then print an activation script",
                ),
                (
                    "list",
                    "List the subset packages and their dependencies [alias: ls]",
                ),
                (
                    "tree",
                    "Show the dependency tree of the subset packages [alias: t]",
                ),
            ],
        ),
        (
            "Diagnostic Commands",
            &[("doctor", "Report native Pixi capabilities and limitations")],
        ),
        (
            "Options",
            &[
                (
                    "    --pixi <PATH>",
                    "Pixi executable to delegate to [env: PIXI_SUBSET_PIXI=] [default: pixi]",
                ),
                ("-h, --help", "Display help information"),
                ("-V, --version", "Print version"),
            ],
        ),
    ];
    // Native Pixi: bold underlined bright-green headers, bright-cyan literals.
    let header = |text: &str| {
        if color {
            format!("\x1b[1m\x1b[4m\x1b[92m{text}:\x1b[0m")
        } else {
            format!("{text}:")
        }
    };
    let literal = |text: &str| {
        if color {
            format!("\x1b[96m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    };
    let mut out = format!(
        "pixi-subset [version {}] - Checkout-Local Package Subsets for Pixi Workspaces.

pixi-subset installs only a subset of the packages, and the dependencies they need, into the
ordinary environment of a Pixi workspace.
The subset is saved per checkout; the manifest and lock file are never modified.

Basic Usage:
    Choose the subset of packages to work with:
    $ pixi subset exclude --all
    $ pixi subset insert numpy pytest

    Install the subset and use it:
    $ pixi subset install
    $ pixi subset run test

Wrapped commands accept the arguments of the native Pixi command, and their --help is the
native one. Put native options after the command.
Installed packages outside the subset are kept unless --prune is given.

Set PIXI_SUBSET_TRACE=1 to print every native Pixi command before it is run.

For more information, see README.md and agent-docs/pixi-cli-gaps.md

{} {} {} {}
",
        env!("CARGO_PKG_VERSION"),
        header("Usage"),
        literal("pixi subset"),
        literal("[OPTIONS]"),
        literal("<COMMAND>"),
    );
    for (title, rows) in SECTIONS {
        let width = rows.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
        out.push_str(&format!("\n{}\n", header(title)));
        for (name, about) in rows {
            // Colour option names but not the punctuation between them.
            let styled = name
                .split(", ")
                .map(|part| {
                    let trimmed = part.trim_start();
                    let indent = &part[..part.len() - trimmed.len()];
                    format!("{indent}{}", literal(trimmed))
                })
                .collect::<Vec<_>>()
                .join(", ");
            let pad = " ".repeat(width - name.len());
            out.push_str(&format!("  {styled}{pad}  {about}\n"));
        }
    }
    out
}

pub fn print_help(prefix: &[OsString]) {
    print!("{}", help_text(use_color(prefix)));
}

#[derive(Clone, Debug)]
struct OptionSpec {
    name: String,
    value: bool,
}

#[derive(Default, Debug)]
pub struct NativeHelp {
    options: BTreeMap<String, OptionSpec>,
    text: String,
}

#[derive(Debug)]
pub struct Scan {
    pub args: Vec<OsString>,
    pub options: BTreeMap<String, Vec<OsString>>,
    pub positionals: Vec<OsString>,
    pub prune: bool,
    pub native_options: Vec<(String, Vec<OsString>)>,
    pub spans: Vec<(String, usize, usize)>,
}

impl Scan {
    pub fn has(&self, name: &str) -> bool {
        self.options.contains_key(name)
    }
    pub fn values(&self, name: &str) -> Vec<String> {
        self.options
            .get(name)
            .into_iter()
            .flatten()
            .map(|v| v.to_string_lossy().into_owned())
            .collect()
    }
    pub fn value(&self, name: &str) -> Option<String> {
        self.values(name).last().cloned()
    }
    pub fn project(&self, help: &NativeHelp, excluded: &[&str]) -> Vec<OsString> {
        self.native_options
            .iter()
            .filter(|(name, _)| help.supports(name) && !excluded.contains(&name.as_str()))
            .flat_map(|(_, tokens)| tokens.iter().cloned())
            .collect()
    }
    pub fn without(&self, excluded: &[&str]) -> Vec<OsString> {
        let mut keep = vec![true; self.args.len()];
        for (name, start, end) in &self.spans {
            if excluded.contains(&name.as_str()) {
                keep[*start..*end].fill(false);
            }
        }
        self.args
            .iter()
            .zip(keep)
            .filter(|(_, keep)| *keep)
            .map(|(arg, _)| arg.clone())
            .collect()
    }
    pub fn discovery(&self) -> Vec<OsString> {
        let mut args = Vec::new();
        for name in ["manifest-path", "workspace", "config-file", "no-config"] {
            if let Some(values) = self.options.get(name) {
                args.push(format!("--{name}").into());
                if name != "no-config" {
                    args.push(values.last().unwrap().clone());
                }
            }
        }
        args
    }
}

impl NativeHelp {
    pub fn parse(help: &str) -> miette::Result<Self> {
        let ansi = Regex::new(r"\x1b\[[0-9;]*[a-zA-Z]").into_diagnostic()?;
        let plain = ansi.replace_all(help, "");
        let pattern = Regex::new(r"(?m)^ {2,8}(?:(-[A-Za-z0-9]),?\s+)?(--[a-z][a-z0-9-]*)([^\n]*)")
            .into_diagnostic()?;
        let mut result = Self {
            text: plain.to_string(),
            ..Self::default()
        };
        for capture in pattern.captures_iter(&plain) {
            let name = capture[2].trim_start_matches("--").to_string();
            // Optional booleans use [=<BOOL>] and do not consume the next word.
            let tail = capture[3].trim_start();
            let value = tail.starts_with('<');
            let spec = OptionSpec { name, value };
            result.options.insert(capture[2].into(), spec.clone());
            if let Some(short) = capture.get(1) {
                result.options.insert(short.as_str().into(), spec);
            }
        }
        Ok(result)
    }
    pub fn allowed_values(&self, name: &str) -> Vec<String> {
        let Some(start) = self.text.find(&format!("--{name} <")) else {
            return Vec::new();
        };
        let block = &self.text[start..];
        let Some(start) = block.find("[possible values:") else {
            return Vec::new();
        };
        block[start + 17..]
            .split(']')
            .next()
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .collect()
    }
    pub fn supports(&self, name: &str) -> bool {
        self.options.contains_key(&format!("--{name}"))
    }

    pub fn scan(
        &self,
        arguments: &[OsString],
        run: bool,
        manage_prune: bool,
    ) -> miette::Result<Scan> {
        let mut result = Scan {
            args: Vec::new(),
            options: BTreeMap::new(),
            positionals: Vec::new(),
            prune: false,
            native_options: Vec::new(),
            spans: Vec::new(),
        };
        let mut index = 0;
        let mut trailing = false;
        while index < arguments.len() {
            let start = index;
            let output_start = result.args.len();
            let arg = &arguments[index];
            let text = arg.to_string_lossy();
            if trailing || text == "--" {
                result.args.push(arg.clone());
                if text != "--" || trailing {
                    result.positionals.push(arg.clone());
                }
                trailing = true;
                index += 1;
                continue;
            }
            if text == "--prune" && manage_prune {
                result.prune = true;
                index += 1;
                continue;
            }
            let (key, inline) = text
                .split_once('=')
                .map_or((text.as_ref(), None), |(key, value)| (key, Some(value)));
            let mut attached = None;
            let spec = self.options.get(key).or_else(|| {
                if key.starts_with('-')
                    && !key.starts_with("--")
                    && key.len() > 2
                    && key.as_bytes()[1].is_ascii()
                {
                    let short = &key[..2];
                    let spec = self.options.get(short)?;
                    if spec.value {
                        attached = Some(&key[2..]);
                    }
                    Some(spec)
                } else {
                    None
                }
            });
            result.args.push(arg.clone());
            if let Some(spec) = spec {
                let value = if let Some(value) = inline.or(attached) {
                    // Preserve native arguments byte-for-byte; routing paths may
                    // be non-Unicode, so take their value from the original OS string.
                    if inline.is_some() {
                        arg.as_encoded_bytes()
                            .iter()
                            .position(|b| *b == b'=')
                            .map(|p| {
                                // Reconstruct via platform-safe prefix removal below.
                                strip_prefix(arg, p + 1)
                            })
                            .unwrap()
                    } else {
                        let _ = value;
                        strip_prefix(arg, 2)
                    }
                } else if spec.value {
                    index += 1;
                    if let Some(value) = arguments.get(index) {
                        result.args.push(value.clone());
                        value.clone()
                    } else {
                        OsString::new()
                    }
                } else {
                    OsString::new()
                };
                result
                    .spans
                    .push((spec.name.clone(), output_start, result.args.len()));
                result.native_options.push((
                    spec.name.clone(),
                    arguments[start..=index.min(arguments.len() - 1)].to_vec(),
                ));
                result
                    .options
                    .entry(spec.name.clone())
                    .or_default()
                    .push(value);
            } else if text.starts_with("--") {
                result
                    .options
                    .entry(key.trim_start_matches("--").into())
                    .or_default()
                    .push(inline.unwrap_or("").into());
            } else if !text.starts_with('-') || text == "-" {
                result.positionals.push(arg.clone());
                trailing = run;
            }
            index += 1;
        }
        Ok(result)
    }
}

fn strip_prefix(value: &OsString, length: usize) -> OsString {
    // Option prefixes are ASCII; preserve native path bytes/code units.
    #[cfg(unix)]
    {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        OsString::from_vec(value.as_os_str().as_bytes()[length..].to_vec())
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        OsString::from_wide(
            &value
                .as_os_str()
                .encode_wide()
                .skip(length)
                .collect::<Vec<_>>(),
        )
    }
}

fn canonical_verb(name: &str) -> &str {
    match name {
        "i" => "install",
        "r" => "run",
        "s" => "shell",
        "ls" => "list",
        "t" => "tree",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forward_unknown_options_and_command_boundary() {
        let help = NativeHelp::parse(
            "  -e, --environment <ENV>\n      --future-option <VALUE>\n      --offline[=<BOOL>]\n",
        )
        .unwrap();
        let args: Vec<_> = [
            "--future-option",
            "two words",
            "-edev",
            "--offline=false",
            "--prune",
            "echo",
            "--prune",
            "--new-flag",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        let scan = help.scan(&args, true, true).unwrap();
        assert!(scan.prune);
        assert_eq!(
            scan.options.get("environment").and_then(|v| v.last()),
            Some(&OsString::from("dev"))
        );
        assert_eq!(scan.positionals, ["echo", "--prune", "--new-flag"]);
        assert_eq!(
            scan.args,
            [
                "--future-option",
                "two words",
                "-edev",
                "--offline=false",
                "echo",
                "--prune",
                "--new-flag"
            ]
            .map(OsString::from)
        );
    }
    #[cfg(unix)]
    #[test]
    fn preserves_non_unicode_option_values() {
        use std::os::unix::ffi::OsStringExt;
        let help = NativeHelp::parse("      --config-file <PATH>\n").unwrap();
        let argument = OsString::from_vec(b"--config-file=/tmp/\xff.toml".to_vec());
        let scan = help
            .scan(std::slice::from_ref(&argument), false, false)
            .unwrap();
        assert_eq!(scan.args, [argument]);
        assert_eq!(
            scan.discovery(),
            [
                OsString::from("--config-file"),
                OsString::from_vec(b"/tmp/\xff.toml".to_vec())
            ]
        );
    }

    #[test]
    fn non_materializing_options_are_never_consumed() {
        let scan = NativeHelp::default()
            .scan(&["--prune".into()], false, false)
            .unwrap();
        assert_eq!(scan.args, ["--prune"]);
        assert!(!scan.prune);
    }

    #[test]
    fn help_follows_native_layout_and_only_colors_on_request() {
        let plain = help_text(false);
        assert!(!plain.contains('\x1b'));
        assert!(plain.contains("\nUsage: pixi subset [OPTIONS] <COMMAND>\n"));
        for verb in WRAPPED.iter().chain(&MANAGEMENT).chain(&["doctor"]) {
            assert!(plain.contains(&format!("\n  {verb} ")), "{verb}");
        }
        assert!(plain.lines().all(|line| line.len() <= 100));
        let ansi = Regex::new(r"\x1b\[[0-9;]*m").unwrap();
        assert_eq!(ansi.replace_all(&help_text(true), ""), plain);
    }

    #[test]
    fn explicit_boundary_is_preserved() {
        let scan = NativeHelp::default()
            .scan(&["--".into(), "--prune".into()], true, true)
            .unwrap();
        assert!(!scan.prune);
        assert_eq!(scan.args, ["--", "--prune"]);
    }
}
