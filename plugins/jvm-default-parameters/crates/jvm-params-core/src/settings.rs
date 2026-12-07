//! The plugin's settings, read through [`SettingsSource`] so they can be tested
//! without the SDK.
//!
//! Only five keys exist, and every one of them is declared in
//! `settings.schema.json` — a key that cannot be set in Settings › Plugins is a
//! bug, not a hidden feature: no JVM-parameter behaviour may depend on something
//! the user cannot see.

use crate::merge::Mode;
use crate::shell;

/// Master switch: when off nothing is written at all.
pub const KEY_ENABLED: &str = "jvmParams.enabled";
/// JVM options, one line (`-Xmx2g -Dfoo="a b"`).
pub const KEY_VM_OPTIONS: &str = "jvmParams.vmOptions";
/// Program (application) arguments, one line (`--server.port=8081`).
pub const KEY_PROGRAM_ARGS: &str = "jvmParams.programArgs";
/// How to combine the defaults with parameters that already exist.
pub const KEY_MODE: &str = "jvmParams.mode";
/// Whether Apply pins the values into the project's `.openidea/settings.toml`.
pub const KEY_PIN_TO_PROJECT: &str = "jvmParams.pinToProject";
/// Whether Apply removes configurations of applications that no longer exist.
pub const KEY_PRUNE_STALE: &str = "jvmParams.pruneStale";

/// Every setting key the plugin reads, in schema order.
pub fn key_names() -> Vec<&'static str> {
    vec![
        KEY_ENABLED,
        KEY_VM_OPTIONS,
        KEY_PROGRAM_ARGS,
        KEY_MODE,
        KEY_PIN_TO_PROJECT,
        KEY_PRUNE_STALE,
    ]
}

/// The values of one setting, as text (`None` when the user never set it).
pub trait SettingsSource {
    fn setting(&self, key: &str) -> Option<String>;
}

/// The effective settings for one project, with any parse warnings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Defaults {
    /// Master switch: when false nothing is injected anywhere.
    pub enabled: bool,
    /// JVM options, already split into arguments.
    pub vm_options: Vec<String>,
    /// Application (program) arguments, already split into arguments.
    pub program_args: Vec<String>,
    /// How to combine the defaults with parameters that already exist.
    pub mode: Mode,
    /// Whether Apply writes the values into `<project>/.openidea/settings.toml`.
    pub pin_to_project: bool,
    /// Whether Apply removes saved configurations of applications that are gone.
    pub prune_stale: bool,
    /// Problems found while reading the settings, shown once as a warning.
    pub warnings: Vec<String>,
}

impl Default for Defaults {
    fn default() -> Self {
        Self::schema_defaults()
    }
}

impl Defaults {
    /// The value every setting has when the user has not touched it.
    pub fn schema_defaults() -> Self {
        Self {
            enabled: true,
            vm_options: Vec::new(),
            program_args: Vec::new(),
            mode: Mode::Append,
            pin_to_project: true,
            prune_stale: true,
            warnings: Vec::new(),
        }
    }

    /// Whether there is anything to inject at all.
    pub fn has_parameters(&self) -> bool {
        !self.vm_options.is_empty() || !self.program_args.is_empty()
    }

    /// A one-line summary for the status bar / notifications.
    pub fn summary(&self) -> String {
        format!(
            "VM: {} · Program: {} · mode: {}",
            if self.vm_options.is_empty() {
                "—".to_string()
            } else {
                shell::join_args(&self.vm_options)
            },
            if self.program_args.is_empty() {
                "—".to_string()
            } else {
                shell::join_args(&self.program_args)
            },
            self.mode.as_str()
        )
    }
}

/// Reads all settings from `source`. Never fails: bad values become warnings and
/// fall back to the schema default.
pub fn load<S: SettingsSource + ?Sized>(source: &S) -> Defaults {
    let mut warnings = Vec::new();
    let base = Defaults::schema_defaults();
    Defaults {
        enabled: read_bool(source, KEY_ENABLED, base.enabled, &mut warnings),
        vm_options: read_args(source, KEY_VM_OPTIONS, &mut warnings),
        program_args: read_args(source, KEY_PROGRAM_ARGS, &mut warnings),
        mode: read_mode(source, KEY_MODE, base.mode, &mut warnings),
        pin_to_project: read_bool(source, KEY_PIN_TO_PROJECT, base.pin_to_project, &mut warnings),
        prune_stale: read_bool(source, KEY_PRUNE_STALE, base.prune_stale, &mut warnings),
        warnings,
    }
}

fn raw_value<S: SettingsSource + ?Sized>(source: &S, key: &str) -> Option<String> {
    source.setting(key).map(|s| s.trim().to_string())
}

fn read_bool<S: SettingsSource + ?Sized>(
    source: &S,
    key: &str,
    default: bool,
    warnings: &mut Vec<String>,
) -> bool {
    let Some(raw) = raw_value(source, key) else {
        return default;
    };
    if raw.is_empty() || raw == "null" {
        return default;
    }
    match serde_json::from_str::<serde_json::Value>(&raw) {
        Ok(serde_json::Value::Bool(b)) => b,
        Ok(serde_json::Value::String(s)) => parse_bool_text(&s, key, default, warnings),
        Ok(serde_json::Value::Number(n)) => n.as_i64().map(|v| v != 0).unwrap_or(default),
        _ => parse_bool_text(&raw, key, default, warnings),
    }
}

fn parse_bool_text(text: &str, key: &str, default: bool, warnings: &mut Vec<String>) -> bool {
    match text.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => true,
        "false" | "0" | "no" | "off" => false,
        other => {
            warnings.push(format!("{key}: '{other}' is not a boolean, using {default}"));
            default
        }
    }
}

/// `append` / `override`; anything else falls back to the default with a warning.
fn read_mode<S: SettingsSource + ?Sized>(
    source: &S,
    key: &str,
    default: Mode,
    warnings: &mut Vec<String>,
) -> Mode {
    let Some(raw) = read_string(source, key) else {
        return default;
    };
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return default;
    }
    match trimmed.as_str() {
        "append" => Mode::Append,
        "override" => Mode::Override,
        other => {
            warnings.push(format!("{key}: '{other}' is not a merge mode, using {}", default.as_str()));
            default
        }
    }
}

fn read_string<S: SettingsSource + ?Sized>(source: &S, key: &str) -> Option<String> {
    let raw = raw_value(source, key)?;
    match serde_json::from_str::<serde_json::Value>(&raw) {
        Ok(serde_json::Value::String(s)) => Some(s),
        Ok(serde_json::Value::Null) => None,
        Ok(serde_json::Value::Array(items)) => Some(
            items
                .iter()
                .map(|item| match item {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect::<Vec<_>>()
                .join(" "),
        ),
        Ok(other) => Some(other.to_string()),
        Err(_) => {
            if raw.is_empty() {
                None
            } else {
                Some(raw)
            }
        }
    }
}

fn read_args<S: SettingsSource + ?Sized>(
    source: &S,
    key: &str,
    warnings: &mut Vec<String>,
) -> Vec<String> {
    let Some(text) = read_string(source, key) else {
        return Vec::new();
    };
    if text.trim().is_empty() {
        return Vec::new();
    }
    match shell::try_split_args(&text) {
        Ok(args) => args,
        Err(err) => {
            warnings.push(format!("{key}: {err}"));
            shell::split_args(&text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Debug, Default)]
    struct Fake(BTreeMap<String, String>);

    impl Fake {
        fn new(pairs: &[(&str, &str)]) -> Self {
            Self(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
        }
    }

    impl SettingsSource for Fake {
        fn setting(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
    }

    #[test]
    fn empty_source_yields_schema_defaults() {
        let defaults = load(&Fake::default());
        assert!(defaults.enabled);
        assert!(defaults.vm_options.is_empty());
        assert!(defaults.program_args.is_empty());
        assert_eq!(defaults.mode, Mode::Append);
        assert!(defaults.pin_to_project);
        assert!(defaults.warnings.is_empty());
        assert!(!defaults.has_parameters());
    }

    #[test]
    fn every_key_is_declared_in_the_schema() {
        let schema = include_str!("../../../settings.schema.json");
        for key in key_names() {
            assert!(
                schema.contains(&format!("\"{key}\"")),
                "{key} is read by the plugin but not declared in settings.schema.json"
            );
        }
    }

    #[test]
    fn reads_json_string_parameters() {
        let source = Fake::new(&[
            (KEY_VM_OPTIONS, r#""-Xmx1g -Dfoo=\"a b\"""#),
            (KEY_PROGRAM_ARGS, r#""--server.port=8080 --debug""#),
        ]);
        let defaults = load(&source);
        assert_eq!(defaults.vm_options, vec!["-Xmx1g", "-Dfoo=a b"]);
        assert_eq!(defaults.program_args, vec!["--server.port=8080", "--debug"]);
        assert!(defaults.has_parameters());
    }

    #[test]
    fn reads_booleans_in_every_shape() {
        let source = Fake::new(&[
            (KEY_ENABLED, "false"),
            (KEY_PIN_TO_PROJECT, "\"off\""),
        ]);
        let defaults = load(&source);
        assert!(!defaults.enabled);
        assert!(!defaults.pin_to_project);
    }

    #[test]
    fn bad_boolean_falls_back_with_warning() {
        let source = Fake::new(&[(KEY_ENABLED, "\"maybe\"")]);
        let defaults = load(&source);
        assert!(defaults.enabled);
        assert_eq!(defaults.warnings.len(), 1);
        assert!(defaults.warnings[0].contains("is not a boolean"));
    }

    #[test]
    fn reads_mode_case_insensitively() {
        assert_eq!(load(&Fake::new(&[(KEY_MODE, "\"Override\"")])).mode, Mode::Override);
        assert_eq!(load(&Fake::new(&[(KEY_MODE, r#"" append ""#)])).mode, Mode::Append);
    }

    #[test]
    fn an_unknown_mode_warns_and_falls_back() {
        let defaults = load(&Fake::new(&[(KEY_MODE, "\"replace\"")]));
        assert_eq!(defaults.mode, Mode::Append);
        assert_eq!(defaults.warnings.len(), 1);
        assert!(defaults.warnings[0].contains("not a merge mode"));
    }

    #[test]
    fn unterminated_quote_warns_and_keeps_the_value() {
        let source = Fake::new(&[(KEY_VM_OPTIONS, r#""-Xmx1g -Dfoo=\"bar""#)]);
        let defaults = load(&source);
        assert_eq!(defaults.vm_options, vec!["-Xmx1g", "-Dfoo=bar"]);
        assert_eq!(defaults.warnings.len(), 1);
        assert!(defaults.warnings[0].contains("unterminated"));
    }

    #[test]
    fn raw_text_and_arrays_are_tolerated() {
        assert_eq!(load(&Fake::new(&[(KEY_VM_OPTIONS, "-Xmx1g")])).vm_options, vec!["-Xmx1g"]);
        assert_eq!(
            load(&Fake::new(&[(KEY_VM_OPTIONS, r#"["-Xmx1g","-ea"]"#)])).vm_options,
            vec!["-Xmx1g", "-ea"]
        );
    }

    #[test]
    fn summary_mentions_both_sides() {
        let source = Fake::new(&[
            (KEY_VM_OPTIONS, r#""-Xmx1g""#),
            (KEY_PROGRAM_ARGS, r#""--debug""#),
        ]);
        let summary = load(&source).summary();
        assert!(summary.contains("-Xmx1g"));
        assert!(summary.contains("--debug"));
        assert!(summary.contains("append"));
    }
}
