//! `.openidea/run.toml` — the launch configurations the IDE lists.
//!
//! The IDE materialises its Spring Boot entries on every listing and drops any
//! detected configuration whose id is already saved in `.openidea/run.toml`
//! (`crates/ide-host/src/ops/run.rs::detected_and_saved`), so saving a
//! configuration with the **same id** is what gives the entry picked in the run
//! dialog its parameters.
//!
//! A Java configuration carries its command line in `command` + `args`, exactly
//! like the IDE's own JetBrains importer writes them:
//!
//! ```text
//! java [JVM options] -cp ${classpath} <main class> [program arguments]
//! ```
//!
//! `src/features/run/jvmTypes.ts` parses those `args` back into the form fields
//! and `src/features/run/store.ts` resolves `${classpath}` against the module
//! named by `module` before launching, so no classpath is computed here.
//!
//! The file is shared with the user, so it is edited as text: a table whose `id`
//! matches keeps every field this plugin does not own, and the rewrite is refused
//! (leaving the file untouched) when the existing text is something this module
//! cannot read safely — a multi-line array, a `[[configurations]]` header it does
//! not recognize, or two tables with the same id.

use crate::merge::{adopt_configured, merge_args, option_key, replace_previous};
use crate::settings::Defaults;
use crate::shell::{join_args, split_args};
use crate::springboot::App;
use std::collections::BTreeMap;

/// Path of the file, relative to the project root.
pub const RUN_TOML: &str = ".openidea/run.toml";

/// The classpath placeholder the IDE replaces with the module's runtime classpath.
pub const CLASSPATH: &str = "${classpath}";

/// The kind the IDE gives the Spring Boot configurations it detects.
pub const KIND: &str = "spring-boot";

/// The debug adapter of the Java configurations.
pub const DEBUG_ADAPTER: &str = "java-debug";

/// One `[[configurations]]` table this plugin owns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// Owning module, relative to the project root; empty for the root build.
    pub module: String,
    pub command: String,
    /// `[JVM options…, "-cp", "${classpath}", main class, program arguments…]`.
    pub args: Vec<String>,
    pub debug_adapter: Option<String>,
}

impl Entry {
    /// The table as TOML text, starting at the header line and ending with a newline.
    pub fn render(&self) -> String {
        let mut out = String::from("[[configurations]]\n");
        out.push_str(&format!("id = {}\n", quote(&self.id)));
        out.push_str(&format!("name = {}\n", quote(&self.name)));
        out.push_str(&format!("kind = {}\n", quote(&self.kind)));
        if !self.module.is_empty() {
            out.push_str(&format!("module = {}\n", quote(&self.module)));
        }
        out.push_str(&format!("command = {}\n", quote(&self.command)));
        if let Some(adapter) = &self.debug_adapter {
            out.push_str(&format!("debug-adapter = {}\n", quote(adapter)));
        }
        out.push_str(&format!("args = {}\n", array(&self.args)));
        out
    }

    /// The main class of the entry, read back from its command line.
    pub fn main_class(&self) -> String {
        if let Some(cp) = self.args.iter().position(|arg| arg == "-cp") {
            if let Some(main) = self.args.get(cp + 2) {
                return main.clone();
            }
        }
        String::new()
    }
}

/// The entries for the detected applications, with the configured parameters.
pub fn entries(apps: &[App], defaults: &Defaults) -> Vec<Entry> {
    apps.iter()
        .map(|app| {
            let mut args = defaults.vm_options.clone();
            args.push("-cp".to_string());
            args.push(CLASSPATH.to_string());
            args.push(app.main_class.clone());
            args.extend(defaults.program_args.iter().cloned());
            Entry {
                id: app.id.clone(),
                name: app.name.clone(),
                kind: KIND.to_string(),
                module: app.module.clone(),
                command: "java".to_string(),
                args,
                debug_adapter: Some(DEBUG_ADAPTER.to_string()),
            }
        })
        .collect()
}

/// First characters of the comment line that records what the plugin itself put
/// into the file last time.
pub const MARKER_PREFIX: &str = "# jvm-default-parameters: ";

/// The parameters the plugin wrote last time, as read back from [`MARKER_PREFIX`].
/// A setting that changes later has to replace *these* tokens; a token the user
/// edited no longer matches and is kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Previous {
    pub vm: Vec<String>,
    pub program: Vec<String>,
}

impl Previous {
    pub fn of(defaults: &Defaults) -> Self {
        Self { vm: defaults.vm_options.clone(), program: defaults.program_args.clone() }
    }

    /// Whether the file carries no record of what the plugin wrote (it predates
    /// the marker, or the plugin never wrote it).
    pub fn is_empty(&self) -> bool {
        self.vm.is_empty() && self.program.is_empty()
    }
}

/// The comment line recording what the plugin applied, so the next apply can tell
/// its own previous values from values the user set.
pub fn marker(defaults: &Defaults) -> String {
    let value = serde_json::json!({ "vm": defaults.vm_options, "program": defaults.program_args });
    format!("{MARKER_PREFIX}{value}")
}

/// Splits the marker comment line(s) off a file, keeping their line endings.
fn split_marker(text: &str) -> (String, String) {
    let mut marker = String::new();
    let mut body = String::new();
    for line in text.split_inclusive('\n') {
        if line.trim_end_matches(['\r', '\n']).starts_with(MARKER_PREFIX) {
            marker.push_str(line);
        } else {
            body.push_str(line);
        }
    }
    (marker, body)
}

/// The file text without the marker comment.
pub fn strip_marker(text: &str) -> String {
    split_marker(text).1
}

/// What the plugin itself wrote last time; empty for a file it has not written.
pub fn previous_defaults(text: &str) -> Previous {
    for line in text.lines() {
        let Some(raw) = line.trim().strip_prefix(MARKER_PREFIX) else { continue };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else { continue };
        let list = |key: &str| -> Vec<String> {
            value
                .get(key)
                .and_then(|value| value.as_array())
                .map(|items| items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect())
                .unwrap_or_default()
        };
        return Previous { vm: list("vm"), program: list("program") };
    }
    Previous::default()
}

/// Puts the marker comment above `body`.
fn with_marker(body: &str, defaults: &Defaults) -> String {
    let newline = newline_of(body);
    let marker = marker(defaults);
    if body.is_empty() {
        format!("{marker}{newline}")
    } else {
        format!("{marker}{newline}{body}")
    }
}

/// Merges `entries` into the text of an existing file: a table whose `id` matches
/// keeps the fields this plugin does not own (environment, working directory,
/// before-launch tasks, …) and gets its command line merged, every other table is
/// left exactly as it is, new tables are appended. Returns the new text and how
/// many tables were added or changed; `Err` means the file was left untouched
/// because rewriting it safely was not possible.
pub fn upsert(text: &str, entries: &[Entry], defaults: &Defaults) -> Result<(String, usize), String> {
    upsert_with(text, entries, defaults, &Previous::default())
}

/// [`upsert`] for a file this plugin wrote before: tokens that match `previous`
/// are the plugin's own values and are replaced by the current ones (or dropped
/// when the setting no longer sets them), so changing a value in Settings updates
/// the file instead of being mistaken for a value the user chose.
pub fn upsert_with(
    text: &str,
    entries: &[Entry],
    defaults: &Defaults,
    previous: &Previous,
) -> Result<(String, usize), String> {
    let body = strip_marker(text);
    let newline = newline_of(&body);
    let mut blocks = blocks(&body)?;
    let mut changed = 0usize;
    let mut appended: Vec<String> = Vec::new();

    for entry in entries {
        match blocks.iter().position(|block| block.id.as_deref() == Some(entry.id.as_str())) {
            Some(index) => {
                let merged = merge_block(&blocks[index], entry, defaults, previous);
                if merged != blocks[index].text {
                    changed += 1;
                    blocks[index].text = merged;
                }
            }
            None => {
                changed += 1;
                appended.push(entry.render());
            }
        }
    }

    let rendered = render(blocks, appended, newline);
    if rendered.trim().is_empty() {
        return Ok((String::new(), changed));
    }
    // Without a configuration of its own there is nothing the marker could
    // describe, and adding it would rewrite a file the scan could not vouch for.
    if entries.is_empty() {
        return Ok((rendered, changed));
    }
    Ok((with_marker(&rendered, defaults), changed))
}

/// Removes the configurations this plugin wrote for applications the IDE no longer
/// detects (a module was renamed or deleted, a main class moved), so the run
/// dialog does not keep listing configurations that cannot start.
///
/// Only tables the plugin clearly wrote are candidates: an `application:` id with
/// the `java -cp ${classpath}` shape and the Java debug adapter. Everything else —
/// the user's own configurations, other kinds — is left alone. Returns the new
/// text and the removed ids.
pub fn prune_stale(text: &str, entries: &[Entry]) -> Result<(String, Vec<String>), String> {
    let (marker, body) = split_marker(text);
    let newline = newline_of(&body);
    let blocks = blocks(&body)?;
    let wanted: Vec<&str> = entries.iter().map(|entry| entry.id.as_str()).collect();
    let mut kept: Vec<Block> = Vec::new();
    let mut removed: Vec<String> = Vec::new();
    for block in blocks {
        let stale = block
            .id
            .as_deref()
            .filter(|id| id.starts_with("application:") && !wanted.contains(id))
            .is_some_and(|_| looks_managed(&block));
        match (&block.id, stale) {
            (Some(id), true) => removed.push(id.clone()),
            _ => kept.push(block),
        }
    }
    Ok((format!("{marker}{}", render(kept, Vec::new(), newline)), removed))
}

/// Whether stale configurations may be deleted.
///
/// Pruning is the only destructive thing this plugin does, and "stale" is defined
/// by detection alone, so it runs only when the scan is trustworthy: the setting
/// is on, every glob was listed without hitting a limit (`problems` is empty) and
/// the project did show at least one module. A scan that produced nothing at all
/// is far more likely to have failed than to describe a project whose
/// applications were all deleted, and launch configurations the user had
/// customised are not recoverable once deleted.
pub fn prune_allowed(enabled: bool, modules: usize, problems: &[String]) -> bool {
    enabled && problems.is_empty() && modules > 0
}

/// The newline the file uses, so a rewrite of a CRLF file does not mix styles.
fn newline_of(text: &str) -> &'static str {
    if text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// Joins the blocks (and the tables to append) back into the file text.
fn render(blocks: Vec<Block>, appended: Vec<String>, newline: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let normalize = |text: &str| {
        let text = text.replace("\r\n", "\n");
        if newline == "\r\n" {
            text.replace('\n', "\r\n")
        } else {
            text
        }
    };
    for block in blocks.into_iter() {
        if block.text.trim().is_empty() {
            continue;
        }
        parts.push(normalize(block.text.trim_end_matches(['\r', '\n'])));
    }
    for block in appended {
        parts.push(normalize(block.trim_end_matches(['\r', '\n'])));
    }
    if parts.is_empty() {
        return String::new();
    }
    let mut out = parts.join(&format!("{newline}{newline}"));
    out.push_str(newline);
    out
}

/// Whether a table carries the command line this plugin writes, i.e. whether it is
/// safe to consider it managed by the plugin.
fn looks_managed(block: &Block) -> bool {
    let fields = values(&block.text);
    let text = |key: &str| fields.get(key).and_then(|value| string_value(value));
    let Some(args) = fields.get("args").and_then(|value| array_value(Some(value))) else {
        return false;
    };
    text("kind").as_deref() == Some(KIND)
        && text("command").as_deref() == Some("java")
        && text("debug-adapter").as_deref() == Some(DEBUG_ADAPTER)
        && args.iter().any(|arg| arg == "-cp")
        && args.iter().any(|arg| arg == CLASSPATH)
}

/// One `[[configurations]]` table inside the file.
struct Block {
    text: String,
    id: Option<String>,
}

/// Splits the file into tables: each `[[configurations]]` block with everything
/// that follows it, and a leading block holding the header of the file (comments,
/// other tables) which is never rewritten.
fn blocks(text: &str) -> Result<Vec<Block>, String> {
    if let Some(line) = text.lines().find(|line| multi_line_array(line)) {
        return Err(format!(
            "{} contains an array that spans several lines, which this plugin cannot edit safely: {}",
            RUN_TOML,
            line.trim()
        ));
    }
    let mut out: Vec<Block> = Vec::new();
    let mut header = String::new();
    for line in text.split_inclusive('\n') {
        // CRLF files are read and written with their own line ending; internally
        // everything is LF so the tables compare equal on a second pass.
        let line = line.strip_suffix("\r\n").map(|line| format!("{line}\n")).unwrap_or_else(|| line.to_string());
        if is_configurations_header(&line) {
            out.push(Block { text: line, id: None });
            continue;
        }
        match out.last_mut() {
            Some(block) => {
                if block.id.is_none() {
                    block.id = field(&line, "id");
                }
                block.text.push_str(&line);
            }
            None => header.push_str(&line),
        }
    }
    // The text above the first table (file comment, other settings) belongs to that
    // table's block, so its spacing is kept exactly as the user wrote it.
    if !header.is_empty() {
        match out.first_mut() {
            Some(first) => first.text.insert_str(0, &header),
            None => out.push(Block { text: header, id: None }),
        }
    }
    // Two tables with the same id would make the host pick one and leave the other
    // around; refuse instead of silently rewriting one of them.
    let mut seen: Vec<&str> = Vec::new();
    for block in &out {
        if let Some(id) = block.id.as_deref() {
            if seen.contains(&id) {
                return Err(format!("{} declares the configuration `{id}` twice", RUN_TOML));
            }
            seen.push(id);
        }
    }
    // The blank line that separates two tables belongs to the separation, not to
    // the table: keeping it here would make a rewrite of the table look like a
    // change on every pass.
    for block in &mut out {
        while block.text.ends_with("\n\n") {
            block.text.pop();
        }
    }
    Ok(out)
}

/// `[[configurations]]`, tolerating spaces and a trailing comment.
fn is_configurations_header(line: &str) -> bool {
    let line = line.trim();
    let Some(rest) = line.strip_prefix("[[") else {
        return false;
    };
    let Some(end) = rest.find("]]") else {
        return false;
    };
    if rest[..end].trim() != "configurations" {
        return false;
    }
    let tail = rest[end + 2..].trim_start();
    tail.is_empty() || tail.starts_with('#')
}

/// A `key = …` line of a table, matched by its key name.
fn field(line: &str, name: &str) -> Option<String> {
    let (key, value) = line.split_once('=')?;
    if key.trim() != name {
        return None;
    }
    string_value(value)
}

/// Whether a line holds an `args = [` array that is not closed on the same line.
fn multi_line_array(line: &str) -> bool {
    let trimmed = line.trim_start();
    if !trimmed.starts_with("args") {
        return false;
    }
    let Some((key, value)) = trimmed.split_once('=') else {
        return false;
    };
    if key.trim() != "args" {
        return false;
    }
    let value = value.trim();
    value.starts_with('[') && !value.ends_with(']')
}

/// Merges the configured parameters into one existing table **in place**.
///
/// Only the lines the plugin owns are touched — the command line, and the fields
/// that carry the id and the launch shape. Everything else stays on its original
/// line, in its original order, comments included: applying the parameters to a
/// configuration the user has edited and committed should show up as a one-line
/// diff, not as a rewritten file.
fn merge_block(block: &Block, entry: &Entry, defaults: &Defaults, previous: &Previous) -> String {
    let fields = values(&block.text);
    let existing_args = array_value(fields.get("args")).unwrap_or_default();
    let (existing_program_args, existing_vm) = split_command_args(&existing_args);
    let classpath = classpath_of(&existing_args).unwrap_or_else(|| CLASSPATH.to_string());
    // A configuration this plugin wrote but without a marker (an older version)
    // hands its configured keys over once, so a changed setting is not stuck
    // behind a value that looks like the user's.
    let adopt = previous.is_empty() && looks_managed(block);
    let existing_vm = if adopt {
        adopt_configured(&existing_vm, &defaults.vm_options)
    } else {
        replace_previous(&existing_vm, &previous.vm, &defaults.vm_options)
    };
    let existing_program_args = if adopt {
        adopt_configured(&existing_program_args, &defaults.program_args)
    } else {
        replace_previous(&existing_program_args, &previous.program, &defaults.program_args)
    };

    let mut args = merge_args(&existing_vm, &defaults.vm_options, defaults.mode);
    args.push("-cp".to_string());
    args.push(classpath);
    args.push(entry.main_class());
    args.extend(merge_program_args(&existing_program_args, &defaults.program_args, defaults.mode));

    let mut lines: Vec<String> = block.text.lines().map(str::to_string).collect();
    if lines.is_empty() {
        lines.push("[[configurations]]".to_string());
    }
    set_field(&mut lines, "id", &quote(&entry.id));
    set_field(&mut lines, "name", &quote(&entry.name));
    set_field(&mut lines, "kind", &quote(&entry.kind));
    if entry.module.is_empty() {
        remove_field(&mut lines, "module");
    } else {
        set_field(&mut lines, "module", &quote(&entry.module));
    }
    set_field(&mut lines, "command", &quote(&entry.command));
    match &entry.debug_adapter {
        Some(adapter) => set_field(&mut lines, "debug-adapter", &quote(adapter)),
        None => remove_field(&mut lines, "debug-adapter"),
    }
    set_field(&mut lines, "args", &array(&args));

    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Replaces the `key = …` line of a table, or appends it when the table has none.
/// A `#` comment that trails the value is kept, so a one-line rewrite stays a
/// one-line diff.
fn set_field(lines: &mut Vec<String>, key: &str, value: &str) {
    for line in lines.iter_mut().skip(1) {
        if field_key(line) == Some(key) {
            let comment = trailing_comment(line);
            let mut fresh = format!("{key} = {value}");
            if !comment.is_empty() {
                fresh.push_str("  ");
                fresh.push_str(comment);
            }
            *line = fresh;
            return;
        }
    }
    lines.push(format!("{key} = {value}"));
}

/// The `#` comment of a line, when the `#` is not inside a quoted value.
fn trailing_comment(line: &str) -> &str {
    let mut in_quote = false;
    let mut escaped = false;
    for (index, c) in line.char_indices() {
        if in_quote {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_quote = false,
                _ => {}
            }
        } else if c == '"' {
            in_quote = true;
        } else if c == '#' {
            return &line[index..];
        }
    }
    ""
}

/// Removes the `key = …` line of a table, if it has one.
fn remove_field(lines: &mut Vec<String>, key: &str) {
    lines.retain(|line| field_key(line) != Some(key));
}

/// The key of a `key = value` line, skipping comments and the table header.
fn field_key(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') || trimmed.starts_with('[') {
        return None;
    }
    let (key, _) = line.split_once('=')?;
    let key = key.trim();
    if key.is_empty() {
        None
    } else {
        Some(key)
    }
}

/// Merges the program arguments, keeping the merge idempotent: an argument that
/// is already there is never added twice, whatever its shape.
fn merge_program_args(base: &[String], extra: &[String], mode: crate::merge::Mode) -> Vec<String> {
    let mut out = base.to_vec();
    for arg in extra {
        let key = option_key(arg);
        match mode {
            crate::merge::Mode::Append => {
                let present = out.iter().any(|existing| {
                    existing == arg || (key.is_some() && option_key(existing) == key)
                });
                if !present {
                    out.push(arg.clone());
                }
            }
            crate::merge::Mode::Override => {
                let position = key.as_ref().and_then(|key| {
                    out.iter().position(|existing| option_key(existing).as_ref() == Some(key))
                });
                match position {
                    Some(index) => out[index] = arg.clone(),
                    None => {
                        if !out.iter().any(|existing| existing == arg) {
                            out.push(arg.clone());
                        }
                    }
                }
            }
        }
    }
    out
}

/// The simple `key = value` fields of a table, as raw text.
fn values(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in text.lines().skip(1) {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || key.starts_with('#') {
            continue;
        }
        out.insert(key.to_string(), value.trim().to_string());
    }
    out
}

/// The JVM options and the program arguments of a Java command line, i.e. what is
/// around `-cp ${classpath} <main class>`.
fn split_command_args(args: &[String]) -> (Vec<String>, Vec<String>) {
    let Some(cp) = args.iter().position(|arg| arg == "-cp" || arg == "-classpath" || arg == "--class-path") else {
        return (Vec::new(), args.to_vec());
    };
    let vm = args[..cp].to_vec();
    let main = cp + 2;
    let mut rest = Vec::new();
    if main + 1 < args.len() {
        rest.extend_from_slice(&args[main + 1..]);
    }
    (rest, vm)
}

/// The classpath token of a Java command line, when it is an explicit one.
fn classpath_of(args: &[String]) -> Option<String> {
    let cp = args.iter().position(|arg| arg == "-cp" || arg == "-classpath" || arg == "--class-path")?;
    args.get(cp + 1).cloned()
}

/// A TOML array of strings.
fn array(values: &[String]) -> String {
    let items: Vec<String> = values.iter().map(|value| quote(value)).collect();
    format!("[{}]", items.join(", "))
}

/// The strings of a TOML array of strings.
fn array_value(raw: Option<&String>) -> Option<Vec<String>> {
    let raw = raw?.trim();
    let inner = raw.strip_prefix('[')?.strip_suffix(']')?;
    let mut out = Vec::new();
    let mut rest = inner;
    loop {
        let Some(at) = rest.find('"') else {
            break;
        };
        let (value, used) = parse_quoted(&rest[at..])?;
        out.push(value);
        rest = &rest[at + used..];
        rest = rest.trim_start();
        rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
        if rest.is_empty() {
            break;
        }
    }
    Some(out)
}

/// A TOML string literal at the start of `text`: the value, for `"…"` and `'…'`.
fn string_value(text: &str) -> Option<String> {
    let text = text.trim();
    if text.starts_with('"') {
        return parse_quoted(text).map(|(value, _)| value);
    }
    let rest = text.strip_prefix('\'')?;
    let end = rest.find('\'')?;
    Some(rest[..end].to_string())
}

/// Parses one `"…"` literal: the value and the number of bytes consumed.
fn parse_quoted(text: &str) -> Option<(String, usize)> {
    let mut chars = text.strip_prefix('"')?.char_indices();
    let mut out = String::new();
    while let Some((index, c)) = chars.next() {
        match c {
            '"' => return Some((out, index + 2)),
            '\\' => match chars.next()?.1 {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).map(|(_, c)| c).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

/// A TOML string literal for `value`.
pub fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The arguments of a configuration as a single line, for messages.
pub fn args_line(args: &[String]) -> String {
    join_args(args)
}

/// The arguments of a configuration, read back from its line.
pub fn args_of(line: &str) -> Vec<String> {
    split_args(line)
}

/// A Spring Boot application as the IDE detects it, for tests and previews.
pub fn example_app() -> App {
    App {
        id: "application:attach-dma:com.attach.dma.AttachDmaApplication".to_string(),
        name: "AttachDmaApplication".to_string(),
        module: "attach-dma".to_string(),
        main_class: "com.attach.dma.AttachDmaApplication".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::merge::Mode;

    const APP: &str = "application:attach-dma:com.attach.dma.AttachDmaApplication";

    fn app() -> App {
        example_app()
    }

    fn defaults() -> Defaults {
        let mut defaults = Defaults::schema_defaults();
        defaults.vm_options = vec!["-Xmx2g".to_string(), "-Dnacos.namespace=new_dev_local".to_string()];
        defaults.program_args = vec!["--server.port=8081".to_string()];
        defaults
    }

    fn merge(text: &str, entries: &[Entry], defaults: &Defaults) -> (String, usize) {
        upsert_with(text, entries, defaults, &previous_defaults(text)).expect("upsert")
    }

    #[test]
    fn renders_a_configuration_the_ide_will_list() {
        let entries = entries(&[app()], &defaults());
        let text = entries[0].render();
        assert!(text.starts_with("[[configurations]]\n"), "{text}");
        assert!(text.contains(&format!("id = \"{APP}\"")), "{text}");
        assert!(text.contains("name = \"AttachDmaApplication\""), "{text}");
        assert!(text.contains("kind = \"spring-boot\""), "{text}");
        assert!(text.contains("module = \"attach-dma\""), "{text}");
        assert!(text.contains("command = \"java\""), "{text}");
        assert!(text.contains("debug-adapter = \"java-debug\""), "{text}");
        assert!(
            text.contains(
                "args = [\"-Xmx2g\", \"-Dnacos.namespace=new_dev_local\", \"-cp\", \"${classpath}\", \"com.attach.dma.AttachDmaApplication\", \"--server.port=8081\"]"
            ),
            "{text}"
        );
    }

    #[test]
    fn appends_to_an_empty_file() {
        let (text, changed) = merge("", &entries(&[app()], &defaults()), &defaults());
        assert_eq!(changed, 1);
        assert!(text.starts_with(MARKER_PREFIX), "{text}");
        assert!(text.contains("\n[[configurations]]\n"), "{text}");
    }

    #[test]
    fn keeps_the_configurations_the_user_wrote() {
        let existing = "[[configurations]]\nid = \"user:migrate\"\nname = \"Migrate\"\nkind = \"shell\"\ncommand = \"mvn\"\nargs = [\"flyway:migrate\"]\n";
        let (text, changed) = merge(existing, &entries(&[app()], &defaults()), &defaults());
        assert_eq!(changed, 1);
        assert!(text.contains("id = \"user:migrate\""), "{text}");
        assert!(text.contains("args = [\"flyway:migrate\"]"), "{text}");
    }

    #[test]
    fn rewriting_is_idempotent() {
        let defaults = defaults();
        let (first, _) = merge("", &entries(&[app()], &defaults), &defaults);
        let (second, changed) = merge(&first, &entries(&[app()], &defaults), &defaults);
        assert_eq!(changed, 0, "second pass must not change anything:\n{second}");
        assert_eq!(first, second);
    }

    #[test]
    fn the_marker_records_what_was_applied() {
        let defaults = defaults();
        let (text, _) = merge("", &entries(&[app()], &defaults), &defaults);
        assert_eq!(previous_defaults(&text), Previous::of(&defaults));
    }

    #[test]
    fn a_changed_default_replaces_the_plugins_own_previous_value() {
        let first = defaults();
        let (text, _) = merge("", &entries(&[app()], &first), &first);
        let mut second = first.clone();
        second.vm_options[0] = "-Xmx4g".to_string();
        let (text, changed) = merge(&text, &entries(&[app()], &second), &second);
        assert_eq!(changed, 1, "{text}");
        assert!(text.contains("\"-Xmx4g\""), "{text}");
        assert!(!text.contains("\"-Xmx2g\""), "the previous value is still there:\n{text}");
    }

    #[test]
    fn a_value_the_user_edited_is_not_replaced_by_a_changed_default() {
        let first = defaults();
        let (text, _) = merge("", &entries(&[app()], &first), &first);
        // The user changes the entry in the IDE's run-configuration editor.
        let edited: String = text
            .lines()
            .map(|line| {
                if line.starts_with("args = ") {
                    line.replace("\"-Xmx2g\"", "\"-Xmx1g\"")
                } else {
                    line.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let mut second = first.clone();
        second.vm_options[0] = "-Xmx4g".to_string();
        let (text, _) = merge(&format!("{edited}\n"), &entries(&[app()], &second), &second);
        assert!(text.contains("\"-Xmx1g\""), "the user's value was replaced:\n{text}");
        assert!(!strip_marker(&text).contains("\"-Xmx4g\""), "{text}");
    }

    #[test]
    fn a_default_removed_from_the_settings_leaves_the_file() {
        let first = defaults();
        let (text, _) = merge("", &entries(&[app()], &first), &first);
        let mut second = first.clone();
        second.vm_options.retain(|arg| !arg.starts_with("-Dnacos"));
        let (text, changed) = merge(&text, &entries(&[app()], &second), &second);
        assert_eq!(changed, 1, "{text}");
        assert!(!text.contains("-Dnacos"), "{text}");
    }

    #[test]
    fn many_configurations_keep_the_same_separation_on_a_second_pass() {
        let defaults = defaults();
        let mut second_app = app();
        second_app.id = "application:attach-auth:com.attach.auth.AttachAuthApplication".to_string();
        second_app.name = "AttachAuthApplication".to_string();
        second_app.module = "attach-auth".to_string();
        second_app.main_class = "com.attach.auth.AttachAuthApplication".to_string();
        let apps = vec![app(), second_app];
        let (first, added) = merge("", &entries(&apps, &defaults), &defaults);
        assert_eq!(added, 2, "{first}");
        assert_eq!(first.matches("[[configurations]]").count(), 2);
        let (second, changed) = merge(&first, &entries(&apps, &defaults), &defaults);
        assert_eq!(changed, 0, "second pass changed the file:\n{second}");
        assert_eq!(first, second);
        assert!(first.contains("\n\n[[configurations]]"), "one blank line between tables:\n{first}");
        assert!(!first.ends_with("\n\n"), "no blank line at the end:\n{first}");
    }

    #[test]
    fn an_old_plugin_configuration_adopts_the_configured_keys_and_keeps_extra_fields() {
        let existing = format!(
            "[[configurations]]\nid = \"{APP}\"\nname = \"AttachDmaApplication\"\nkind = \"spring-boot\"\nmodule = \"attach-dma\"\ncommand = \"java\"\ndebug-adapter = \"java-debug\"\nargs = [\"-Xmx4g\", \"-cp\", \"${{classpath}}\", \"com.attach.dma.AttachDmaApplication\", \"--spring.profiles.active=dev\"]\nenv = {{ A = \"1\" }}\n"
        );
        let (text, changed) = merge(&existing, &entries(&[app()], &defaults()), &defaults());
        assert_eq!(changed, 1);
        // A file without the marker predates the plugin's record of what it wrote:
        // the keys the settings configure are taken over once.
        assert!(text.contains("\"-Xmx2g\""), "the configured value is missing: {text}");
        assert!(!strip_marker(&text).contains("\"-Xmx4g\""), "{text}");
        assert!(text.contains("\"-Dnacos.namespace=new_dev_local\""), "the missing option is added: {text}");
        assert!(text.contains("\"--server.port=8081\""), "{text}");
        assert!(
            text.contains("--spring.profiles.active=dev"),
            "the program argument the user wrote stays: {text}"
        );
        assert!(text.contains("env = { A = \"1\" }"), "unknown fields stay: {text}");
    }

    #[test]
    fn a_program_argument_is_never_duplicated() {
        let defaults = defaults();
        let (first, _) = merge("", &entries(&[app()], &defaults), &defaults);
        let (second, changed) = merge(&first, &entries(&[app()], &defaults), &defaults);
        assert_eq!(changed, 0, "{second}");
        assert_eq!(strip_marker(&second).matches("--server.port=8081").count(), 1, "{second}");
    }

    #[test]
    fn override_mode_replaces_the_vm_options_in_place() {
        let mut defaults = defaults();
        defaults.mode = Mode::Override;
        let existing = format!(
            "[[configurations]]\nid = \"{APP}\"\nname = \"AttachDmaApplication\"\nkind = \"spring-boot\"\nmodule = \"attach-dma\"\ncommand = \"java\"\nargs = [\"-Xmx4g\", \"-cp\", \"${{classpath}}\", \"com.attach.dma.AttachDmaApplication\"]\n"
        );
        let (text, _) = merge(&existing, &entries(&[app()], &defaults), &defaults);
        assert!(text.contains("\"-Xmx2g\""), "{text}");
        assert!(!strip_marker(&text).contains("\"-Xmx4g\""), "{text}");
        assert!(text.contains("${classpath}"), "{text}");
    }

    #[test]
    fn quotes_survive_a_round_trip() {
        let mut defaults = defaults();
        defaults.vm_options = vec!["-Dname=a b".to_string(), r"-Dpath=C:\temp\x".to_string()];
        let (text, _) = merge("", &entries(&[app()], &defaults), &defaults);
        let map = values(&text);
        let args = array_value(map.get("args")).expect("args");
        assert_eq!(
            args,
            vec![
                "-Dname=a b",
                r"-Dpath=C:\temp\x",
                "-cp",
                "${classpath}",
                "com.attach.dma.AttachDmaApplication",
                "--server.port=8081",
            ]
        );
        assert_eq!(string_value(&quote("a\"b\\c")).as_deref(), Some("a\"b\\c"));
    }

    #[test]
    fn reads_a_command_line_back_into_its_parts() {
        let args = vec![
            "-Xmx2g".to_string(),
            "-cp".to_string(),
            "${classpath}".to_string(),
            "com.attach.dma.AttachDmaApplication".to_string(),
            "--server.port=8081".to_string(),
        ];
        let (program, vm) = split_command_args(&args);
        assert_eq!(vm, vec!["-Xmx2g"]);
        assert_eq!(program, vec!["--server.port=8081"]);
        assert_eq!(classpath_of(&args).as_deref(), Some("${classpath}"));
        assert_eq!(
            args_line(&args),
            "-Xmx2g -cp ${classpath} com.attach.dma.AttachDmaApplication --server.port=8081"
        );
    }

    #[test]
    fn a_header_with_spaces_or_a_comment_is_recognized() {
        let existing = format!("[[ configurations ]]  # mine\nid = \"{APP}\"\nargs = []\n");
        let (text, changed) = merge(&existing, &entries(&[app()], &defaults()), &defaults());
        assert_eq!(changed, 1, "the table is found and merged, not duplicated: {text}");
        assert_eq!(text.matches("configurations").count(), 1, "no duplicate table: {text}");
    }

    #[test]
    fn a_single_quoted_id_still_matches() {
        let existing = format!(
            "[[configurations]]\nid = '{APP}'\nname = \"AttachDmaApplication\"\nkind = \"spring-boot\"\nmodule = \"attach-dma\"\ncommand = \"java\"\nargs = [\"-cp\", \"${{classpath}}\", \"com.attach.dma.AttachDmaApplication\"]\n"
        );
        let (text, changed) = merge(&existing, &entries(&[app()], &defaults()), &defaults());
        assert_eq!(changed, 1);
        assert_eq!(text.matches("[[configurations]]").count(), 1, "no duplicate table: {text}");
    }

    #[test]
    fn a_multi_line_array_is_refused_instead_of_being_corrupted() {
        let existing = "[[configurations]]\nid = \"x\"\nargs = [\n  \"-Xmx1g\",\n  \"-cp\",\n]\n";
        let error = upsert(existing, &entries(&[app()], &defaults()), &defaults()).unwrap_err();
        assert!(error.contains("spans several lines"), "{error}");
    }

    #[test]
    fn two_tables_with_the_same_id_are_refused() {
        let existing = "[[configurations]]\nid = \"x\"\nargs = []\n\n[[configurations]]\nid = \"x\"\nargs = []\n";
        let error = upsert(existing, &entries(&[app()], &defaults()), &defaults()).unwrap_err();
        assert!(error.contains("twice"), "{error}");
    }

    #[test]
    fn only_the_command_line_changes_in_a_user_edited_table() {
        let existing = format!(
            concat!(
                "{marker}\n",
                "# my run configurations\n",
                "[[configurations]]\n",
                "id = \"{APP}\"    # the app\n",
                "name = \"AttachDmaApplication\"\n",
                "kind = \"spring-boot\"\n",
                "module = \"attach-dma\"\n",
                "command = \"java\"\n",
                "debug-adapter = \"java-debug\"\n",
                "args = [\"-Xmx4g\", \"-cp\", \"${{classpath}}\", \"com.attach.dma.AttachDmaApplication\"]\n",
                "\n",
                "env = {{ PROFILE = \"dev\" }}\n",
                "working-directory = \"attach-dma\"\n",
            ),
            APP = APP,
            marker = marker(&defaults())
        );
        let (text, changed) = merge(&existing, &entries(&[app()], &defaults()), &defaults());
        assert_eq!(changed, 1);
        // Untouched lines keep their text, order and comments.
        assert!(
            strip_marker(&text).starts_with("# my run configurations\n[[configurations]]\n"),
            "{text}"
        );
        assert!(text.contains("# the app"), "the trailing comment stays: {text}");
        assert!(text.contains("\nenv = { PROFILE = \"dev\" }\n"), "{text}");
        assert!(text.contains("working-directory = \"attach-dma\"\n"), "{text}");
        // And the command line got the missing option and the program argument.
        assert!(text.contains("\"-Dnacos.namespace=new_dev_local\""), "{text}");
        assert!(text.contains("\"--server.port=8081\""), "{text}");
        assert!(text.contains("\"-Xmx4g\""), "the configuration's own value stays: {text}");
    }

    #[test]
    fn a_crlf_file_is_read_and_written_with_crlf() {
        let defaults = defaults();
        let existing = format!(
            "[[configurations]]\r\nid = \"{APP}\"\r\nname = \"AttachDmaApplication\"\r\nkind = \"spring-boot\"\r\nmodule = \"attach-dma\"\r\ncommand = \"java\"\r\nargs = [\"-cp\", \"${{classpath}}\", \"com.attach.dma.AttachDmaApplication\"]\r\n"
        );
        let (text, changed) = merge(&existing, &entries(&[app()], &defaults), &defaults);
        assert_eq!(changed, 1);
        assert!(!text.replace("\r\n", "").contains('\n'), "no bare LF: {text:?}");
        let (again, changed) = merge(&text, &entries(&[app()], &defaults), &defaults);
        assert_eq!(changed, 0, "{again:?}");
        assert_eq!(text, again);
    }

    #[test]
    fn stale_plugin_configurations_are_removed() {
        let gone = app();
        let mut entries = entries(&[app()], &defaults());
        entries[0].id = "application:attach-ai:com.attach.ai.AttachAiApplication".to_string();
        entries[0].name = "AttachAiApplication".to_string();
        entries[0].module = "attach-ai".to_string();
        entries[0].args[2] = "com.attach.ai.AttachAiApplication".to_string();
        let text = format!(
            concat!(
                "[[configurations]]\n",
                "id = \"{}\"\n",
                "name = \"AttachDmaApplication\"\n",
                "kind = \"spring-boot\"\n",
                "module = \"attach-dma\"\n",
                "command = \"java\"\n",
                "debug-adapter = \"java-debug\"\n",
                "args = [\"-cp\", \"${{classpath}}\", \"com.attach.dma.AttachDmaApplication\"]\n",
                "\n",
                "[[configurations]]\n",
                "id = \"user:migrate\"\n",
                "name = \"Migrate\"\n",
                "kind = \"shell\"\n",
                "command = \"mvn\"\n",
                "args = [\"flyway:migrate\"]\n",
            ),
            gone.id
        );
        let (pruned, removed) = prune_stale(&text, &entries).expect("prune");
        assert_eq!(removed, vec![gone.id.clone()]);
        assert!(!pruned.contains("attach-dma"), "{pruned}");
        assert!(pruned.contains("id = \"user:migrate\""), "the user's own table stays: {pruned}");
        assert_eq!(pruned.matches("[[configurations]]").count(), 1, "{pruned}");
    }

    #[test]
    fn a_hand_written_application_id_is_not_pruned() {
        // Same id prefix, but not the shape the plugin writes: leave it alone.
        let text = "[[configurations]]\nid = \"application:attach-old:com.x.Old\"\nname = \"Old\"\nkind = \"application\"\ncommand = \"java\"\nargs = [\"-cp\", \"lib/*\", \"com.x.Old\"]\n";
        let (pruned, removed) = prune_stale(text, &entries(&[app()], &defaults())).expect("prune");
        assert!(removed.is_empty(), "{removed:?}");
        assert_eq!(pruned, text);
    }

    #[test]
    fn pruning_keeps_the_file_byte_identical_when_nothing_is_stale() {
        let defaults = defaults();
        let (text, _) = merge("", &entries(&[app()], &defaults), &defaults);
        let (pruned, removed) = prune_stale(&text, &entries(&[app()], &defaults)).expect("prune");
        assert!(removed.is_empty());
        assert_eq!(pruned, text, "a no-op prune must not touch the file");
    }

    #[test]
    fn pruning_needs_a_trustworthy_scan() {
        let clean: Vec<String> = Vec::new();
        // Enabled, modules detected, nothing went wrong: the one case that prunes.
        assert!(prune_allowed(true, 3, &clean));
        // Disabled by the setting.
        assert!(!prune_allowed(false, 3, &clean));
        // No module at all: a project with build files of its own always has one,
        // so this is a failed or empty scan, not "every application was deleted".
        assert!(!prune_allowed(true, 0, &clean));
        // A glob that failed or hit its limit means detection is incomplete.
        assert!(!prune_allowed(true, 3, &["**/pom.xml: denied".to_string()]));
    }
}
