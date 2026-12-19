//! Pins the plugin's values to the project: `<project>/.openidea/settings.toml`.
//!
//! A plugin's settings page has no `defaultScope`, so the IDE opens it in the
//! **global** scope: what the user types there applies to every project, which
//! makes it far too easy to change every project by accident. The host reads a
//! plugin's values from the project's effective settings whenever the root is an
//! open project (and from the global settings otherwise), so writing the values
//! into the project layer once makes the project win from then on: a later edit
//! of the global value no longer reaches this project.
//!
//! Only the **data** keys are pinned — the JVM options, the program arguments and
//! the merge mode. The switches (`enabled`, `pinToProject`) stay global: pinning
//! them would lock the project, because the project layer is the one that wins and
//! the user could no longer turn the plugin off from Settings.
//!
//! The file is a plain TOML document shared with the IDE's own settings, so only
//! the `[plugins."<id>"]` table is rebuilt here and every other line is kept as it
//! is. Plugin keys are written quoted (`"jvmParams.vmOptions"`) since a bare key
//! would be read as a nested table.

use crate::settings::{Defaults, KEY_MODE, KEY_PROGRAM_ARGS, KEY_VM_OPTIONS};

/// The project layer of the IDE's settings.
pub const PROJECT_SETTINGS: &str = ".openidea/settings.toml";

/// The values of `plugin_id`'s table in a project settings file, as JSON text —
/// the form [`crate::settings::SettingsSource::setting`] expects.
///
/// Both shapes the file is written in are understood: the `[plugins."<id>"]`
/// table this module writes, and the inline `plugins = { "<id>" = { … } }` table
/// the IDE itself writes (0.1.61). Reading the project layer explicitly is what
/// makes the parameters project-local: a background activation has no window,
/// so the host's `settings.get` would answer with the **global** values there.
pub fn read_plugin_values(text: &str, plugin_id: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    if let Some(body) = header_body(text, plugin_id).or_else(|| inline_body(text, plugin_id)) {
        parse_pairs(&body, &mut out);
    }
    out
}

/// The body of a `[plugins."<id>"]` table: its lines up to the next header.
fn header_body(text: &str, plugin_id: &str) -> Option<String> {
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if !is_plugin_header(line, plugin_id) {
            continue;
        }
        let mut body = String::new();
        for line in lines.by_ref() {
            if line.trim_start().starts_with('[') {
                break;
            }
            body.push_str(line);
            body.push('\n');
        }
        return Some(body);
    }
    None
}

/// The body of the plugin's sub-table inside an inline `plugins = { … }` table.
fn inline_body(text: &str, plugin_id: &str) -> Option<String> {
    let mut offset = 0;
    while let Some(position) = text[offset..].find("plugins") {
        let start = offset + position;
        // The assignment starts a line; `plugins.foo` is not it.
        let at_line_start = start == 0 || text[..start].ends_with('\n');
        if !at_line_start {
            offset = start + "plugins".len();
            continue;
        }
        let rest = text[start + "plugins".len()..].trim_start();
        if let Some(rest) = rest.strip_prefix('=') {
            let rest = rest.trim_start();
            if rest.starts_with('{') {
                if let Some(table) = inside_braces(rest) {
                    if let Some(body) = plugin_sub_table(table, plugin_id) {
                        return Some(body);
                    }
                }
            }
        }
        offset = start + "plugins".len();
    }
    None
}

/// `s` starts with `{`: the text between it and its matching `}`. Strings,
/// including TOML's multi-line `"""` / `'''` strings, are skipped whole, so a
/// brace inside a value does not count.
fn inside_braces(s: &str) -> Option<&str> {
    let mut index = 0usize;
    let mut depth = 0usize;
    while index < s.len() {
        let rest = &s[index..];
        if let Some((value, after)) = string_value(rest) {
            let _ = value;
            index = s.len() - after.len();
            continue;
        }
        let ch = rest.chars().next()?;
        match ch {
            '{' => {
                depth += 1;
                index += 1;
            }
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&s[1..index]);
                }
                index += 1;
            }
            _ => index += ch.len_utf8(),
        }
    }
    None
}

/// Inside the `plugins` inline table, the sub-table of `plugin_id`.
fn plugin_sub_table(table: &str, plugin_id: &str) -> Option<String> {
    let mut search = table;
    loop {
        let position = search.find('"').or_else(|| search.find('\''))?;
        let (key, rest) = string_value(&search[position..])?;
        search = rest;
        if key != plugin_id {
            continue;
        }
        let rest = rest.trim_start();
        let Some(rest) = rest.strip_prefix('=') else { continue };
        let rest = rest.trim_start();
        if !rest.starts_with('{') {
            continue;
        }
        return inside_braces(rest).map(str::to_string);
    }
}

/// Parses `"key" = value` / `key = value` pairs separated by commas.
fn parse_pairs(body: &str, out: &mut std::collections::BTreeMap<String, String>) {
    let mut rest = body;
    loop {
        rest = rest.trim_start_matches(|ch: char| ch.is_whitespace() || ch == ',');
        if rest.is_empty() || rest.starts_with('#') {
            break;
        }
        let Some((key, after_key)) = key_value(rest) else {
            match rest.find(|ch| ch == ',' || ch == '\n') {
                Some(index) => {
                    rest = &rest[index + 1..];
                    continue;
                }
                None => break,
            }
        };
        let after_key = after_key.trim_start();
        let Some(after_key) = after_key.strip_prefix('=') else {
            match rest.find(|ch| ch == ',' || ch == '\n') {
                Some(index) => {
                    rest = &rest[index + 1..];
                    continue;
                }
                None => break,
            }
        };
        let after_key = after_key.trim_start();
        let Some((value, after_value)) = json_value(after_key) else {
            match rest.find(|ch| ch == ',' || ch == '\n') {
                Some(index) => {
                    rest = &rest[index + 1..];
                    continue;
                }
                None => break,
            }
        };
        out.insert(key, value);
        rest = after_value;
    }
}

/// A key: a quoted string or a bare `a.b`.
fn key_value(s: &str) -> Option<(String, &str)> {
    if s.starts_with('"') || s.starts_with('\'') {
        return string_value(s);
    }
    let end = s.find('=')?;
    let key = s[..end].trim();
    if key.is_empty() {
        return None;
    }
    Some((key.to_string(), &s[end..]))
}

/// A TOML string at `s`, with its escapes decoded; also the rest after it.
fn string_value(s: &str) -> Option<(String, &str)> {
    if s.starts_with("\"\"\"") {
        return multiline_string(s, "\"\"\"", true);
    }
    if s.starts_with("'''") {
        return multiline_string(s, "'''", false);
    }
    let mut chars = s.char_indices();
    let (_, quote) = chars.next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for (index, ch) in chars {
        if quote == '"' && escaped {
            match ch {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                'u' | 'U' => {
                    let digits = if ch == 'u' { 4 } else { 8 };
                    let start = index + 1;
                    let hex = s.get(start..start + digits)?;
                    let code = u32::from_str_radix(hex, 16).ok()?;
                    out.push(char::from_u32(code)?);
                    // Continue after the digits: `chars` is not advanced here,
                    // so rebuild the remainder and return below.
                    let mut rest = s.get(start + digits..)?;
                    rest = rest.strip_prefix(quote).unwrap_or(rest);
                    return Some((out, rest));
                }
                other => out.push(other),
            }
            escaped = false;
            continue;
        }
        if quote == '"' && ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == quote {
            return Some((out, &s[index + ch.len_utf8()..]));
        }
        out.push(ch);
    }
    None
}

/// A TOML multi-line string (the IDE writes `"""` values when the setting
/// contains newlines, e.g. the multi-line VM options box).
fn multiline_string<'a>(s: &'a str, delimiter: &str, escapes: bool) -> Option<(String, &'a str)> {
    let body = s.get(delimiter.len()..)?;
    // TOML drops a newline directly after the opening delimiter.
    let body = body.strip_prefix('\n').unwrap_or(body);
    let mut out = String::new();
    let mut index = 0usize;
    while index < body.len() {
        let rest = &body[index..];
        if rest.starts_with(delimiter) {
            return Some((out, &body[index + delimiter.len()..]));
        }
        let ch = rest.chars().next()?;
        if escapes && ch == '\\' {
            let mut chars = rest.chars();
            chars.next();
            let next = chars.next()?;
            match next {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                other => out.push(other),
            }
            index += 1 + next.len_utf8();
            continue;
        }
        out.push(ch);
        index += ch.len_utf8();
    }
    None
}

/// A TOML value as JSON text (`"str"`, `true`, `42`), and the rest after it.
fn json_value(s: &str) -> Option<(String, &str)> {
    if s.starts_with('"') || s.starts_with('\'') {
        let (value, rest) = string_value(s)?;
        return Some((serde_json::to_string(&value).ok()?, rest));
    }
    for word in ["true", "false"] {
        if let Some(rest) = s.strip_prefix(word) {
            return Some((word.to_string(), rest));
        }
    }
    let end = s
        .find(|ch: char| ch == ',' || ch == '}' || ch == '\n' || ch.is_whitespace())
        .unwrap_or(s.len());
    let number = s[..end].trim();
    if number.is_empty() || number.parse::<f64>().is_err() {
        return None;
    }
    Some((number.to_string(), &s[end..]))
}

/// The value of one pinned key.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    Str(String),
}

/// The keys `upsert` writes, in the order it writes them.
fn values(defaults: &Defaults) -> Vec<(&'static str, Value)> {
    vec![
        (KEY_VM_OPTIONS, Value::Str(crate::shell::join_args(&defaults.vm_options))),
        (KEY_PROGRAM_ARGS, Value::Str(crate::shell::join_args(&defaults.program_args))),
        (KEY_MODE, Value::Str(defaults.mode.as_str().to_string())),
    ]
}

/// The `[plugins."id"]` header this module manages.
pub fn header(plugin_id: &str) -> String {
    format!("[plugins.{}]", toml_string(plugin_id))
}

/// The table alone, one key per line, without a trailing newline.
pub fn section(plugin_id: &str, defaults: &Defaults) -> String {
    let mut out = header(plugin_id);
    for (key, value) in values(defaults) {
        out.push('\n');
        out.push_str(&toml_string(key));
        out.push_str(" = ");
        match value {
            Value::Str(s) => out.push_str(&toml_string(&s)),
        }
    }
    out
}

/// Sets the plugin's table in `text`, keeping everything else. The second value
/// says whether the text changed.
pub fn upsert(text: &str, plugin_id: &str, defaults: &Defaults) -> (String, bool) {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    // Work on lines without their line ending, whatever the platform wrote.
    let lines: Vec<&str> = text.split_terminator('\n').map(|line| line.trim_end_matches('\r')).collect();
    let mut out: Vec<String> = Vec::new();

    let start = lines.iter().position(|line| is_plugin_header(line, plugin_id));
    match start {
        Some(start) => {
            let end = lines[start + 1..]
                .iter()
                .position(|line| line.trim_start().starts_with('['))
                .map(|offset| start + 1 + offset)
                .unwrap_or(lines.len());
            for line in &lines[..start] {
                out.push((*line).to_string());
            }
            for line in section(plugin_id, defaults).split('\n') {
                out.push(line.to_string());
            }
            for line in &lines[end..] {
                out.push((*line).to_string());
            }
        }
        None => {
            for line in &lines {
                out.push((*line).to_string());
            }
            if !out.iter().all(|line| line.trim().is_empty()) {
                out.push(String::new());
            }
            for line in section(plugin_id, defaults).split('\n') {
                out.push(line.to_string());
            }
        }
    }

    // One trailing newline, no trailing blank lines.
    while out.last().is_some_and(|line| line.trim().is_empty()) {
        out.pop();
    }
    let mut result = out.join(newline);
    result.push_str(newline);
    let changed = result != text;
    (result, changed)
}

/// Whether `line` opens the table `[plugins.<plugin_id>]`, tolerating spaces,
/// single quotes and a trailing comment. Pinning must never append a second table
/// for an id that is already there: TOML would refuse the whole file.
fn is_plugin_header(line: &str, plugin_id: &str) -> bool {
    let line = line.trim();
    let Some(rest) = line.strip_prefix('[') else {
        return false;
    };
    if rest.starts_with('[') {
        // An array of tables, not ours.
        return false;
    }
    let Some(end) = rest.find(']') else {
        return false;
    };
    let tail = rest[end + 1..].trim_start();
    if !(tail.is_empty() || tail.starts_with('#')) {
        return false;
    }
    let inner: String = rest[..end].chars().filter(|c| !c.is_whitespace() && *c != '"' && *c != '\'').collect();
    let expected: String = format!("plugins.{plugin_id}");
    inner == expected
}

/// A TOML basic string, quoted and escaped.
fn toml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if (other as u32) < 0x20 || other == '\u{7f}' => {
                out.push_str(&format!("\\u{:04X}", other as u32))
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::merge::Mode;

    fn defaults() -> Defaults {
        let mut defaults = Defaults::schema_defaults();
        defaults.vm_options = vec!["-Xmx2g".to_string(), "-Dfile.encoding=UTF-8".to_string()];
        defaults.program_args = vec!["--server.port=8081".to_string()];
        defaults.mode = Mode::Override;
        defaults
    }

    #[test]
    fn renders_the_table_the_ide_reads() {
        let text = section("acme.jvm", &defaults());
        assert_eq!(
            text,
            concat!(
                "[plugins.\"acme.jvm\"]\n",
                "\"jvmParams.vmOptions\" = \"-Xmx2g -Dfile.encoding=UTF-8\"\n",
                "\"jvmParams.programArgs\" = \"--server.port=8081\"\n",
                "\"jvmParams.mode\" = \"override\"",
            )
        );
    }

    #[test]
    fn the_switches_are_not_pinned() {
        let text = section("acme.jvm", &defaults());
        assert!(!text.contains("pinToProject"), "{text}");
        assert!(!text.contains("jvmParams.enabled"), "{text}");
    }

    #[test]
    fn appends_to_an_empty_file() {
        let (text, changed) = upsert("", "acme.jvm", &defaults());
        assert!(changed);
        assert!(text.starts_with("[plugins.\"acme.jvm\"]\n"), "{text}");
        assert!(text.ends_with("override\"\n"), "{text}");
    }

    #[test]
    fn keeps_the_other_tables_of_the_project() {
        let before = concat!(
            "[editor]\n",
            "fontSize = 15\n",
            "\n",
            "[files]\n",
            "\"fileType.bicep\" = \"bicep\"\n",
        );
        let (text, changed) = upsert(before, "acme.jvm", &defaults());
        assert!(changed);
        assert!(text.starts_with(before.trim_end_matches('\n')));
        assert!(text.contains("[plugins.\"acme.jvm\"]\n\"jvmParams.vmOptions\""));
        assert!(text.contains("\"fileType.bicep\" = \"bicep\""), "{text}");
    }

    #[test]
    fn rewriting_is_idempotent() {
        let (once, _) = upsert("[editor]\nfontSize = 15\n", "acme.jvm", &defaults());
        let (twice, changed) = upsert(&once, "acme.jvm", &defaults());
        assert!(!changed);
        assert_eq!(once, twice);
    }

    #[test]
    fn a_changed_value_rewrites_only_the_plugin_table() {
        let (once, _) = upsert("[editor]\nfontSize = 15\n", "acme.jvm", &defaults());
        let mut other = defaults();
        other.vm_options = vec!["-Xmx4g".to_string()];
        let (twice, changed) = upsert(&once, "acme.jvm", &other);
        assert!(changed);
        assert!(twice.contains("\"jvmParams.vmOptions\" = \"-Xmx4g\""), "{twice}");
        assert!(twice.starts_with("[editor]\nfontSize = 15\n"));
        assert_eq!(twice.matches("[plugins.").count(), 1);
    }

    #[test]
    fn a_crlf_file_stays_crlf_and_is_byte_stable() {
        let (once, _) = upsert("[editor]\r\nfontSize = 15\r\n", "acme.jvm", &defaults());
        assert!(once.contains("[editor]\r\n"), "{once:?}");
        assert!(!once.replace("\r\n", "").contains('\r'), "no stray CR: {once:?}");
        let (twice, changed) = upsert(&once, "acme.jvm", &defaults());
        assert!(!changed, "{twice:?}");
        assert_eq!(once, twice);
    }

    #[test]
    fn a_header_written_differently_is_still_found() {
        for variant in [
            "[plugins.acme.jvm]",
            "[ plugins . \"acme.jvm\" ]",
            "[plugins.'acme.jvm']  # pinned",
        ] {
            let text = format!("{variant}\n\"jvmParams.mode\" = \"append\"\n");
            let (out, _) = upsert(&text, "acme.jvm", &defaults());
            assert_eq!(out.matches("[plugins").count(), 1, "{variant} produced {out}");
        }
    }

    #[test]
    fn another_plugins_table_is_left_alone() {
        let text = "[plugins.\"acme.other\"]\n\"x.y\" = \"1\"\n";
        let (out, changed) = upsert(text, "acme.jvm", &defaults());
        assert!(changed);
        assert!(out.starts_with("[plugins.\"acme.other\"]\n\"x.y\" = \"1\"\n"), "{out}");
    }

    #[test]
    fn escapes_quotes_and_backslashes() {
        let mut d = Defaults::schema_defaults();
        d.vm_options = vec!["-Dpath=C:\\temp\\x".to_string()];
        let text = section("acme.jvm", &d);
        assert!(text.contains("\"jvmParams.vmOptions\" = \"-Dpath=C:\\\\temp\\\\x\""), "{text}");
    }

    #[test]
    fn the_written_keys_are_the_keys_the_plugin_reads() {
        let names = crate::settings::key_names();
        for (key, _) in values(&Defaults::schema_defaults()) {
            assert!(names.contains(&key), "{key} is pinned but never read");
        }
    }

    #[test]
    fn reads_the_inline_table_the_ide_writes() {
        let text = concat!(
            "plugins = { \"acme.jvm\" = { \"jvmParams.vmOptions\" = \"-Xmx9g -Dfrom.project=1\", ",
            "\"jvmParams.enabled\" = true } }\n\n[languages.python]\ninterpreter = \"C:/x.exe\"\n"
        );
        let values = read_plugin_values(text, "acme.jvm");
        assert_eq!(
            values.get("jvmParams.vmOptions").map(String::as_str),
            Some("\"-Xmx9g -Dfrom.project=1\"")
        );
        assert_eq!(values.get("jvmParams.enabled").map(String::as_str), Some("true"));
        assert_eq!(values.get("interpreter"), None);
    }

    #[test]
    fn ignores_another_plugins_inline_table() {
        let text = concat!(
            "plugins = { \"other.plugin\" = { \"x.y\" = \"1\" }, ",
            "\"acme.jvm\" = { \"jvmParams.mode\" = \"override\" } }\n"
        );
        let values = read_plugin_values(text, "acme.jvm");
        assert_eq!(values.len(), 1);
        assert_eq!(values.get("jvmParams.mode").map(String::as_str), Some("\"override\""));
    }

    #[test]
    fn reads_the_header_table() {
        let text = concat!(
            "[plugins.\"acme.jvm\"]\n",
            "\"jvmParams.vmOptions\" = \"-Xms64m \"\n",
            "\"jvmParams.enabled\" = false\n\n",
            "[editor]\nfontSize = 15\n"
        );
        let values = read_plugin_values(text, "acme.jvm");
        assert_eq!(values.get("jvmParams.vmOptions").map(String::as_str), Some("\"-Xms64m \""));
        assert_eq!(values.get("jvmParams.enabled").map(String::as_str), Some("false"));
        assert_eq!(values.get("fontSize"), None);
    }

    #[test]
    fn decodes_escaped_multiline_values() {
        let text = concat!(
            "plugins = { \"acme.jvm\" = { \"jvmParams.vmOptions\" = ",
            "\"-Xms64m\\n-Xmx128m\\n-Da=\\\"b c\\\"\" } }\n"
        );
        let values = read_plugin_values(text, "acme.jvm");
        assert_eq!(
            values.get("jvmParams.vmOptions").map(String::as_str),
            Some("\"-Xms64m\\n-Xmx128m\\n-Da=\\\"b c\\\"\"")
        );
    }

    #[test]
    fn reads_a_table_over_several_lines_with_a_multiline_string() {
        // The IDE writes `"""` when the value contains newlines (the multi-line
        // VM options box), and keeps the inline table itself on one long line.
        let text = concat!(
            "plugins = { \"acme.jvm\" = { \"jvmParams.vmOptions\" = \"\"\"\n",
            "-Xms512M \n-Xmx512M \n\"\"\", \"jvmParams.enabled\" = true } }\n",
            "\n[languages.python]\ninterpreter = \"C:/x.exe\"\n"
        );
        let values = read_plugin_values(text, "acme.jvm");
        assert_eq!(
            values.get("jvmParams.vmOptions").map(String::as_str),
            Some("\"-Xms512M \\n-Xmx512M \\n\"")
        );
        assert_eq!(values.get("jvmParams.enabled").map(String::as_str), Some("true"));
    }
}
