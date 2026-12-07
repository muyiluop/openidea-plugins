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
}
