//! OpenIDEA guest plugin "JVM Default Parameters" — plugin API 1.3 adapter.
//!
//! One sentence: it gives the JVM options (`-Xmx…`, `-D…`) and the program
//! arguments you configure to **every launch configuration the IDE shows for the
//! project**, without editing any of them by hand.
//!
//! How: the Spring Boot entries in the run dialog are *generated* by the IDE on
//! every listing (`crates/ide-run/src/detect.rs::spring_boot_apps`) as
//! `java -cp ${classpath} <main class>` with no VM options at all. A configuration
//! saved in `.openidea/run.toml` with the same id replaces the generated one
//! (`crates/ide-host/src/ops/run.rs`, "saved wins"), so applying the parameters is
//! writing one table per detected application into `.openidea/run.toml`, using the
//! command line the IDE itself would use.
//!
//! Nothing here is Spring-specific: the parameters are plain JVM options and
//! program arguments. Spring only comes in through the *detection* of the
//! applications, because those are the JVM launch configurations the IDE lists
//! today — the ids have to match the IDE's, so the rules are mirrored exactly.
//!
//! The command also pins the values into the project's own
//! `.openidea/settings.toml`, because a plugin's settings page always opens in the
//! global scope: without pinning, editing a value there would change every
//! project.

use jvm_params_core::detect::{self, Files, Reader};
use jvm_params_core::project_settings;
use jvm_params_core::run_toml;
use jvm_params_core::settings::{self, Defaults, SettingsSource};
use jvm_params_core::springboot;
use openidea_plugin::{
    host, register_plugin, Context, Error, Invocation, NotificationLevel, Plugin, Project,
};

mod text;

use text::Text;

/// The plugin id, as `plugin.toml` declares it: the key of the plugin's table in
/// the IDE's settings.
const PLUGIN_ID: &str = "muyiluop.jvm-default-parameters";

const PREVIEW_COMMAND: &str = "jvm-params.preview";
const APPLY_COMMAND: &str = "jvm-params.apply-run-files";

/// How many build files and source files the scan may ask for.
const BUILD_FILE_LIMIT: u32 = 512;
const SOURCE_LIMIT: u32 = 4000;

/// The plugin instance. It keeps no state: settings, detection and planning are
/// cheap enough to redo per command, and re-reading the settings is what makes a
/// change take effect immediately.
#[derive(Default)]
pub struct JvmParams;

impl Plugin for JvmParams {
    fn activate(&mut self, _ctx: &Context) -> Result<(), Error> {
        let defaults = load_defaults();
        host::log(
            openidea_plugin::LogLevel::Info,
            &format!("jvm-default-parameters ready: {}", defaults.summary()),
        );
        for warning in &defaults.warnings {
            host::log(openidea_plugin::LogLevel::Warn, &format!("jvm-default-parameters: {warning}"));
        }
        Ok(())
    }

    fn run_command(
        &mut self,
        id: &str,
        ctx: &Invocation,
        _arg: Option<&str>,
    ) -> Result<Option<String>, Error> {
        let text = Text::new();
        match id {
            PREVIEW_COMMAND => Ok(Some(preview(ctx, &text)?)),
            APPLY_COMMAND => Ok(Some(apply(ctx, &text)?)),
            other => Err(text.failed(&format!("unknown command {other}")).into()),
        }
    }
}

/// What would be written, without writing anything.
fn preview(ctx: &Invocation, text: &Text) -> Result<String, Error> {
    let project = ctx.project().ok_or_else(|| text.open_a_project())?;
    let (root, defaults) = settings_of(&project, text)?;
    let scan = scan(&project, &root, text);
    let entries = run_toml::entries(&scan.apps, &defaults);

    let mut out = format!("{}\n", text.title());
    out.push_str(&format!(
        "{}\n\n",
        text.parameters(
            &jvm_params_core::shell::join_args(&defaults.vm_options),
            &jvm_params_core::shell::join_args(&defaults.program_args),
            defaults.mode.as_str(),
        )
    ));
    if entries.is_empty() {
        out.push_str(&format!("{}\n", text.no_applications()));
    } else {
        out.push_str(&format!("{}\n", text.applications(entries.len())));
        for entry in &entries {
            out.push_str(&format!("  {} — {}\n", entry.id, entry.name));
        }
    }
    for problem in &scan.problems {
        out.push_str(&format!("{}\n", text.hint(problem)));
    }
    out.push_str(&format!("\n{}\n", text.preview_note()));

    host::notify(NotificationLevel::Info, text.title(), &text.would_save(entries.len()));
    Ok(out)
}

/// Writes the configurations and pins the values to the project.
fn apply(ctx: &Invocation, text: &Text) -> Result<String, Error> {
    let project = ctx.project().ok_or_else(|| text.open_a_project())?;
    let (root, defaults) = settings_of(&project, text)?;
    let scan = scan(&project, &root, text);
    let entries = run_toml::entries(&scan.apps, &defaults);

    let mut report = String::new();
    let mut failures: Vec<String> = scan.problems.clone();
    let mut pinned = false;

    // 1. The configurations the run dialog lists, minus the ones for applications
    //    that are gone (a renamed module would otherwise keep a broken entry).
    //    Deleting is only safe when the scan is trustworthy: see
    //    `run_toml::prune_allowed`, which also covers an empty scan.
    let prune = run_toml::prune_allowed(defaults.prune_stale, scan.modules, &scan.problems);
    let (saved, pruned) = match save_run_toml(&project, &entries, &defaults, prune) {
        Ok(result) => result,
        Err(err) => {
            failures.push(err.to_string());
            (0, Vec::new())
        }
    };
    report.push_str(&format!("{}\n", text.saved(scan.apps.len(), saved)));
    if !pruned.is_empty() {
        report.push_str(&format!("{}\n", text.pruned(&pruned)));
    } else if defaults.prune_stale && !prune {
        report.push_str(&format!("{}\n", text.skipped_prune()));
    }

    // 2. Pin the values to this project: the settings page opens in the global
    //    scope, so without this a later global edit would change every project.
    if defaults.pin_to_project {
        match save_project_settings(&project, &defaults) {
            Ok(true) => {
                pinned = true;
                report.push_str(&format!("{}\n", text.pinned()));
            }
            Ok(false) => pinned = true,
            Err(err) => failures.push(format!("{}: {err}", project_settings::PROJECT_SETTINGS)),
        }
    } else {
        report.push_str(&format!("{}\n", text.pinning_off()));
    }

    if saved > 0 {
        report.push_str(&format!("\n{}\n", text.next()));
    }
    for failure in &failures {
        report.push_str(&format!("{}\n", text.failed(failure)));
    }
    // A write that was refused is almost always the optional capability: say so
    // once, instead of leaving the user with a raw host error.
    if failures.iter().any(|failure| {
        let failure = failure.to_ascii_lowercase();
        failure.contains("permission") || failure.contains("denied") || failure.contains("拒绝")
    }) {
        report.push_str(&format!("{}\n", text.hint(&text.need_write_capability())));
    }

    if saved == 0 && !pinned && !failures.is_empty() {
        host::notify(
            NotificationLevel::Warning,
            text.title(),
            &text.nothing_written(failures.len()),
        );
        return Ok(report);
    }
    if failures.is_empty() {
        host::notify(NotificationLevel::Info, text.title(), &text.done(saved, pinned));
    } else {
        host::notify(
            NotificationLevel::Warning,
            text.title(),
            &text.partially_done(saved, failures.len()),
        );
    }
    Ok(report)
}

/// The settings, after checking that there is anything to do at all.
fn settings_of(project: &Project, text: &Text) -> Result<(String, Defaults), Error> {
    let root = project.root()?;
    let defaults = load_defaults();
    if !defaults.enabled {
        return Err(text.disabled().into());
    }
    if !defaults.has_parameters() {
        return Err(text.no_parameters().into());
    }
    for warning in &defaults.warnings {
        host::log(openidea_plugin::LogLevel::Warn, &format!("jvm-default-parameters: {warning}"));
    }
    Ok((root, defaults))
}

/// Everything the two commands look at, scanned once.
struct Scan {
    apps: Vec<springboot::App>,
    /// Modules the build was split into; `0` means detection found no build file
    /// at all, which is also what an incomplete scan looks like.
    modules: usize,
    /// Paths that could not be listed, and lists that hit a limit.
    problems: Vec<String>,
}

fn scan(project: &Project, root: &str, text: &Text) -> Scan {
    let mut problems = Vec::new();
    let files = Files {
        poms: find(project, root, "**/pom.xml", BUILD_FILE_LIMIT, &mut problems, text),
        gradle_builds: {
            let mut builds = find(project, root, "**/build.gradle", BUILD_FILE_LIMIT, &mut problems, text);
            builds.extend(find(project, root, "**/build.gradle.kts", BUILD_FILE_LIMIT, &mut problems, text));
            builds
        },
    };
    let reader = ProjectReader { project };
    let modules = detect::detect(root, &files, &reader);
    let mut sources = Vec::new();
    for glob in springboot::source_globs() {
        sources.extend(find(project, root, glob, SOURCE_LIMIT, &mut problems, text));
    }
    sources.sort();
    sources.dedup();
    let apps = springboot::apps(&modules, &sources, &reader);
    Scan { apps, modules: modules.modules.len(), problems }
}

/// Writes the detected applications into `.openidea/run.toml`, keeping the
/// tables the user wrote there, and — only when `prune` says the scan can be
/// trusted — removes the tables of applications that are gone. Returns how many
/// tables changed and which ids were pruned.
fn save_run_toml(
    project: &Project,
    entries: &[run_toml::Entry],
    defaults: &Defaults,
    prune: bool,
) -> Result<(usize, Vec<String>), Error> {
    let existing = if project.exists(run_toml::RUN_TOML).unwrap_or(false) {
        project
            .read_file(run_toml::RUN_TOML)
            .map_err(|err| Error::Failed(format!("{}: {err}", run_toml::RUN_TOML)))?
    } else {
        String::new()
    };
    let (text, changed) = run_toml::upsert(&existing, entries, defaults)
        .map_err(|err| Error::Failed(format!("{}: {err}", run_toml::RUN_TOML)))?;
    let (text, pruned) = if prune {
        run_toml::prune_stale(&text, entries)
            .map_err(|err| Error::Failed(format!("{}: {err}", run_toml::RUN_TOML)))?
    } else {
        (text, Vec::new())
    };
    if changed == 0 && pruned.is_empty() {
        return Ok((0, pruned));
    }
    // Last line of defence: a rewrite that would leave nothing must never replace
    // a file that had something in it. Losing the user's launch configurations is
    // worse than leaving a stale entry behind.
    if text.trim().is_empty() && !existing.trim().is_empty() {
        return Err(Error::Failed(format!(
            "{}: refusing to replace a non-empty file with an empty one",
            run_toml::RUN_TOML
        )));
    }
    project
        .write_file(run_toml::RUN_TOML, &text)
        .map_err(|err| Error::Failed(format!("{}: {err}", run_toml::RUN_TOML)))?;
    Ok((changed, pruned))
}

/// Writes the plugin's values into `<project>/.openidea/settings.toml`.
fn save_project_settings(project: &Project, defaults: &Defaults) -> Result<bool, Error> {
    let path = project_settings::PROJECT_SETTINGS;
    let existing = if project.exists(path).unwrap_or(false) {
        project
            .read_file(path)
            .map_err(|err| Error::Failed(format!("{path}: {err}")))?
    } else {
        String::new()
    };
    let (text, changed) = project_settings::upsert(&existing, PLUGIN_ID, defaults);
    if !changed {
        return Ok(false);
    }
    project
        .write_file(path, &text)
        .map_err(|err| Error::Failed(format!("{path}: {err}")))?;
    Ok(true)
}

fn load_defaults() -> Defaults {
    settings::load(&HostSettings)
}

/// `host::setting` as JSON text, exactly what [`settings::load`] expects.
struct HostSettings;

impl SettingsSource for HostSettings {
    fn setting(&self, key: &str) -> Option<String> {
        host::setting(key)
    }
}

/// Lists project files for `glob`; an error or a reached limit becomes a problem
/// the report shows, so "found nothing" is never silently indistinguishable from
/// "could not read".
///
/// The host answers `find_files` with **absolute** paths, while detection and the
/// `Reader` work on project-relative ones, so every path is made relative here,
/// once, before anything looks at it.
fn find(
    project: &Project,
    root: &str,
    glob: &str,
    limit: u32,
    problems: &mut Vec<String>,
    text: &Text,
) -> Vec<String> {
    match project.find_files(glob, limit) {
        Ok(paths) => {
            if paths.len() as u32 >= limit {
                problems.push(text.truncated(glob, limit));
            }
            paths.iter().filter_map(|path| detect::relative_path(root, path)).collect()
        }
        Err(err) => {
            problems.push(format!("{glob}: {err}"));
            Vec::new()
        }
    }
}

/// Reads project files through the host (unsaved editor contents win).
struct ProjectReader<'a> {
    project: &'a Project,
}

impl Reader for ProjectReader<'_> {
    fn read(&self, relative_path: &str) -> Option<String> {
        self.project.read_file(relative_path).ok()
    }
}

// Plugin API 1.3: no optional exports.
register_plugin!(JvmParams);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    const POM: &str = "<project><build><plugins><plugin>\
        <artifactId>spring-boot-maven-plugin</artifactId></plugin></plugins></build></project>";

    const APP: &str = "package demo;\n\
        @SpringBootApplication\n\
        public class App { public static void main(String[] args) {} }\n";

    /// A project laid out the way the host reports it: `find_files` answers with
    /// absolute paths (`/review-jvm/pom.xml`), as the SDK documents.
    fn project(root: &str) -> MockHost {
        let mock = MockHost::install().with_capabilities(&["project.read", "project.write"]);
        mock.set_project_root(Some(root));
        mock
    }

    fn run_command(mock: &MockHost, command: &str) -> String {
        let invocation = mock.invocation();
        match JvmParams.run_command(command, &invocation, None) {
            Ok(text) => text.unwrap_or_default(),
            Err(err) => panic!("{command} failed: {err:?}"),
        }
    }

    fn read_run_toml(mock: &MockHost) -> String {
        let invocation = mock.invocation();
        let project = invocation.project().expect("a project");
        project.read_file(run_toml::RUN_TOML).unwrap_or_default()
    }

    #[test]
    fn preview_detects_an_application_from_absolute_host_paths() {
        let mock = project("/review-jvm");
        mock.add_file("pom.xml", POM);
        mock.add_file("src/main/java/demo/App.java", APP);
        mock.set_setting("jvmParams.vmOptions", "\"-Xmx2g\"");

        let report = run_command(&mock, PREVIEW_COMMAND);

        assert!(report.contains("application:demo.App"), "preview said:\n{report}");
    }

    #[test]
    fn apply_writes_the_application_found_through_absolute_paths() {
        let mock = project("/review-jvm");
        mock.add_file("pom.xml", POM);
        mock.add_file("src/main/java/demo/App.java", APP);
        mock.set_setting("jvmParams.vmOptions", "\"-Xmx2g\"");

        run_command(&mock, APPLY_COMMAND);
        let text = read_run_toml(&mock);

        assert!(text.contains(r#"id = "application:demo.App""#), "run.toml:\n{text}");
        assert!(text.contains("-Xmx2g"), "run.toml:\n{text}");
        // A build at the project root has no module, so the field is not written.
        assert!(!text.contains("module = "), "run.toml:\n{text}");
    }

    #[test]
    fn a_failed_scan_never_empties_an_existing_run_toml() {
        // No build file at all: detection finds no module, which is also what a
        // scan that went wrong looks like. The saved configuration must survive.
        let mock = project("/review-jvm");
        let existing = "[[configurations]]\n\
            id = \"application:demo.App\"\n\
            name = \"App\"\n\
            kind = \"spring-boot\"\n\
            command = \"java\"\n\
            debug-adapter = \"java-debug\"\n\
            args = [\"-cp\", \"${classpath}\", \"demo.App\"]\n";
        mock.add_file(".openidea/run.toml", existing);
        mock.set_setting("jvmParams.vmOptions", "\"-Xmx2g\"");

        let report = run_command(&mock, APPLY_COMMAND);

        assert_eq!(read_run_toml(&mock), existing, "report:\n{report}");
        assert!(report.contains("application:demo.App") || !report.contains("removed"), "report:\n{report}");
    }
}
