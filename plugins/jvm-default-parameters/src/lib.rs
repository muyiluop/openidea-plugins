//! OpenIDEA guest plugin "JVM Default Parameters" — plugin API 1.3 adapter.
//!
//! It gives the JVM options (`-Xmx…`, `-D…`) and the program arguments you configure
//! to **every launch configuration the IDE shows for the project**, without editing
//! any of them by hand.
//!
//! How: the Spring Boot entries in the run dialog are *generated* by the IDE on
//! every listing (`crates/ide-run/src/detect.rs::spring_boot_apps`) as
//! `java -cp ${classpath} <main class>` with no VM options at all. A configuration
//! saved in `.openidea/run.toml` with the same id replaces the generated one
//! (`crates/ide-host/src/ops/run.rs`, "saved wins"), so applying the parameters is
//! writing one table per detected application into `.openidea/run.toml`, using the
//! command line the IDE itself would use.
//!
//! The file is a **derived cache**, not the source of truth: the plugin re-applies
//! it when the IDE starts, when the file disappears or is rewritten (the IDE's own
//! configuration editor can overwrite it), and when the settings or a build file
//! change. Cleaning `.openidea` or switching branches therefore cannot lose the
//! parameters for more than one event.
//!
//! Nothing here is Spring-specific: the parameters are plain JVM options and
//! program arguments. Spring only comes in through the *detection* of the
//! applications, because those are the JVM launch configurations the IDE lists
//! today — the ids have to match the IDE's, so the rules are mirrored exactly.

use jvm_params_core::detect::{self, Files, Reader};
use jvm_params_core::project_settings;
use jvm_params_core::run_toml;
use jvm_params_core::settings::{self, Defaults, SettingsSource};
use jvm_params_core::springboot;
use openidea_plugin::{
    host, register_plugin, Context, Error, Event, Invocation, NotificationLevel, Plugin,
    PluginRunConfiguration, Project, RunConfigurations,
};

mod text;

use text::Text;

/// The plugin id, as `plugin.toml` declares it: the key of the plugin's table in
/// the project settings file.
const PLUGIN_ID: &str = "muyiluop.jvm-default-parameters";

const PREVIEW_COMMAND: &str = "jvm-params.preview";
const APPLY_COMMAND: &str = "jvm-params.apply-run-files";

/// How many build files and source files the scan may ask for.
const BUILD_FILE_LIMIT: u32 = 512;
const SOURCE_LIMIT: u32 = 4000;

/// The plugin instance. It keeps no state between activations: settings,
/// detection and planning are cheap enough to redo per activation, and re-reading
/// the settings is what makes a change take effect immediately.
#[derive(Default)]
pub struct JvmParams {
    /// Whether this activation already scanned every open project. The instance
    /// is reclaimed after a few idle minutes, so a later activation scans again;
    /// in between, only a missing or emptied `run.toml` is rebuilt.
    scanned: bool,
}

impl JvmParams {
    /// Re-applies the project's settings when `run.toml` is missing or does not
    /// carry them (yet). Cheap when nothing changed: it only reads the file.
    ///
    /// `force` skips that check: after a settings change the parameters can
    /// differ in a way the file's text cannot reveal (`mode`, `pruneStale`),
    /// and the merge itself is idempotent, so a rescan is the reliable answer.
    fn consider(&mut self, project: &Project, force: bool) {
        let defaults = load_defaults_for(project);
        if !defaults.enabled || !defaults.has_parameters() {
            return;
        }
        if !force && self.scanned && !needs_apply(project, &defaults) {
            return;
        }
        apply_quietly(project, &defaults);
    }
}

impl Plugin for JvmParams {
    fn activate(&mut self, ctx: &Context) -> Result<(), Error> {
        // `engines.openidea` already refuses to install on an older IDE; this
        // also covers a linked/development copy, which skips the installer.
        if !api_supports_auto_refresh(&ctx.api_version) {
            let text = Text::new();
            let message = text.needs_newer_ide(&ctx.api_version);
            host::log(openidea_plugin::LogLevel::Warn, &format!("jvm-default-parameters: {message}"));
            host::notify(NotificationLevel::Warning, text.title(), &message);
            return Ok(());
        }
        let defaults = load_defaults();
        host::log(
            openidea_plugin::LogLevel::Info,
            &format!("jvm-default-parameters ready: {}", defaults.summary()),
        );
        for warning in &defaults.warnings {
            host::log(openidea_plugin::LogLevel::Warn, &format!("jvm-default-parameters: {warning}"));
        }
        // A background activation has no window: `host::project_of(path)` from an
        // event and `host::projects()` are the only ways to reach the projects.
        for kind in [
            openidea_plugin::EventKind::FilesChanged,
            openidea_plugin::EventKind::EditorFocused,
            openidea_plugin::EventKind::SettingsChanged,
        ] {
            let _ = host::subscribe(kind);
        }
        let projects = host::projects().unwrap_or_default();
        host::log(
            openidea_plugin::LogLevel::Info,
            &format!("jvm-default-parameters: activation, {} open project(s)", projects.len()),
        );
        for project in &projects {
            self.consider(project, false);
        }
        self.scanned = true;
        Ok(())
    }

    fn handle_events(&mut self, events: &[Event], ctx: &Invocation) {
        let mut paths: Vec<String> = Vec::new();
        let mut settings_changed = false;
        let mut relevant_change = false;
        for event in events {
            match event {
                Event::FilesChanged(files) => {
                    let changed: Vec<String> = files
                        .created
                        .iter()
                        .chain(files.modified.iter())
                        .chain(files.removed.iter())
                        .filter(|path| is_relevant_change(path))
                        .cloned()
                        .collect();
                    relevant_change |= !changed.is_empty();
                    paths.extend(changed);
                }
                Event::EditorFocused(Some(path)) => paths.push(path.clone()),
                // Only this plugin's own settings arrive here: the host diffs
                // the plugin's schema keys and drops the event when none moved.
                Event::Other { kind, .. } if kind == "settings-changed" => settings_changed = true,
                _ => {}
            }
        }
        if settings_changed {
            host::log(
                openidea_plugin::LogLevel::Info,
                "jvm-default-parameters: settings changed, re-applying",
            );
        }
        // The changed file's own project is the most precise handle; a window
        // context and the open-project list cover the rest.
        let mut roots = std::collections::BTreeSet::new();
        let mut projects: Vec<Project> = Vec::new();
        let mut push = |project: Project, projects: &mut Vec<Project>| {
            if let Ok(root) = project.root() {
                if roots.insert(root) {
                    projects.push(project);
                }
            }
        };
        for path in &paths {
            if let Some(project) = host::project_of(path) {
                push(project, &mut projects);
            }
        }
        if let Some(project) = ctx.project() {
            push(project, &mut projects);
        }
        // A settings change made in a window without a project (Settings can be
        // its own window) concerns every open project: global values changed, so
        // each project has to re-check its own layer.
        if settings_changed || projects.is_empty() {
            for project in host::projects().unwrap_or_default() {
                push(project, &mut projects);
            }
        }
        for project in &projects {
            // A build file or the settings file changed: rescan instead of trusting
            // the tokens already in `run.toml` (a new module adds an application
            // without changing any parameter).
            if settings_changed || relevant_change {
                self.consider(project, true);
            } else {
                self.consider(project, false);
            }
        }
        self.scanned = true;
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

/// Whether this host can refresh the run list after the plugin writes, which
/// needs plugin API 1.24 (`host::refresh_run_configurations`).
fn api_supports_auto_refresh(version: &str) -> bool {
    let mut parts = version.split('.').filter_map(|part| part.parse::<u64>().ok());
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    (major, minor) >= (1, 24)
}

/// Declared only so the IDE accepts `host::refresh_run_configurations`; the
/// plugin's own configurations come from `.openidea/run.toml`, not from here.
impl RunConfigurations for JvmParams {
    fn configurations(&mut self, _project_root: &str) -> Vec<PluginRunConfiguration> {
        Vec::new()
    }
}

/// What one write changed, for the report and the notification.
struct Outcome {
    found: usize,
    saved: usize,
    pruned: Vec<String>,
    pruned_allowed: bool,
    problems: Vec<String>,
}

/// Re-applies the parameters without asking, logging the outcome instead of
/// notifying: this runs on every activation (startup, file change, editor focus).
/// Re-applies the parameters without asking, logging the outcome instead of
/// notifying: this runs on every activation (startup, file change, editor focus).
fn apply_quietly(project: &Project, defaults: &Defaults) {
    let text = Text::new();
    match write_run_toml(project, defaults, &text) {
        Ok(outcome) => {
            if outcome.problems.is_empty() && outcome.saved == 0 && outcome.found == 0 {
                host::log(
                    openidea_plugin::LogLevel::Warn,
                    "jvm-default-parameters: no Spring Boot application found in this project",
                );
            } else {
                host::log(
                    openidea_plugin::LogLevel::Info,
                    &format!(
                        "jvm-default-parameters: {} application(s) found, {} configuration(s) written",
                        outcome.found, outcome.saved
                    ),
                );
                for problem in &outcome.problems {
                    host::log(openidea_plugin::LogLevel::Warn, &format!("jvm-default-parameters: {problem}"));
                }
            }
        }
        Err(error) => {
            host::log(
                openidea_plugin::LogLevel::Warn,
                &format!("jvm-default-parameters: could not apply: {error}"),
            );
        }
    }
}

/// A cheap check before a scan: is there anything to rebuild? The file is
/// missing, unreadable, or clearly not the one this plugin writes (no generated
/// entry, or the first configured VM option is absent).
fn needs_apply(project: &Project, defaults: &Defaults) -> bool {
    match project.read_file(run_toml::RUN_TOML) {
        Ok(text) => {
            if !text.contains("kind = \"spring-boot\"") {
                return true;
            }
            // Every configured token has to be there: comparing one of them is
            // not enough when the project layer differs from the global value in
            // its later options (both start with `-Xms512M`, say).
            defaults
                .vm_options
                .iter()
                .chain(defaults.program_args.iter())
                .any(|token| !text.contains(token.as_str()))
        }
        Err(_) => true,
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

/// Writes the configurations and reports what changed.
fn apply(ctx: &Invocation, text: &Text) -> Result<String, Error> {
    let project = ctx.project().ok_or_else(|| text.open_a_project())?;
    let (_root, defaults) = settings_of(&project, text)?;
    let outcome = write_run_toml(&project, &defaults, text)?;

    let mut report = format!("{}\n", text.saved(outcome.found, outcome.saved));
    if !outcome.pruned.is_empty() {
        report.push_str(&format!("{}\n", text.pruned(&outcome.pruned)));
    } else if defaults.prune_stale && !outcome.pruned_allowed {
        report.push_str(&format!("{}\n", text.skipped_prune()));
    }

    if outcome.problems.is_empty() {
        if outcome.found == 0 {
            host::notify(
                NotificationLevel::Warning,
                text.title(),
                &text.no_applications_found(outcome.found, 0),
            );
        } else if outcome.saved > 0 {
            report.push_str(&format!("\n{}\n", text.next()));
            host::notify(NotificationLevel::Info, text.title(), &text.done(outcome.saved));
        } else {
            host::notify(NotificationLevel::Info, text.title(), &text.already_applied());
        }
    } else {
        for problem in &outcome.problems {
            report.push_str(&format!("{}\n", text.failed(problem)));
        }
        if outcome.problems.iter().any(|problem| {
            let problem = problem.to_ascii_lowercase();
            problem.contains("permission") || problem.contains("denied") || problem.contains("拒绝")
        }) {
            report.push_str(&format!("{}\n", text.hint(&text.need_write_capability())));
        }
        host::notify(
            NotificationLevel::Warning,
            text.title(),
            &text.partially_done(outcome.saved, outcome.problems.len()),
        );
    }
    Ok(report)
}

/// The settings, after checking that there is anything to do at all.
fn settings_of(project: &Project, text: &Text) -> Result<(String, Defaults), Error> {
    let root = project.root()?;
    let defaults = load_defaults_for(project);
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

/// Reads the project's `run.toml`, merges the detected applications into it and
/// writes it back only when something changed.
fn write_run_toml(project: &Project, defaults: &Defaults, text: &Text) -> Result<Outcome, Error> {
    let root = project.root()?;
    let scan = scan(project, &root, text);
    let entries = run_toml::entries(&scan.apps, defaults);
    let pruned_allowed = run_toml::prune_allowed(defaults.prune_stale, scan.modules, &scan.problems);
    let mut problems = scan.problems.clone();
    let (saved, pruned) = match save_run_toml(project, &entries, defaults, pruned_allowed) {
        Ok(result) => result,
        Err(error) => {
            problems.push(error.to_string());
            (0, Vec::new())
        }
    };
    Ok(Outcome { found: scan.apps.len(), saved, pruned, pruned_allowed, problems })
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
    // What this plugin wrote last time, so a value changed in Settings replaces
    // its own previous token instead of being taken for a value the user chose.
    let previous = run_toml::previous_defaults(&existing);
    let (text, changed) = run_toml::upsert_with(&existing, entries, defaults, &previous)
        .map_err(|err| Error::Failed(format!("{}: {err}", run_toml::RUN_TOML)))?;
    let (text, pruned) = if prune {
        run_toml::prune_stale(&text, entries)
            .map_err(|err| Error::Failed(format!("{}: {err}", run_toml::RUN_TOML)))?
    } else {
        (text, Vec::new())
    };
    if text == existing {
        return Ok((0, pruned));
    }
    // Last line of defence: a rewrite that would leave nothing must never replace
    // a file that had something in it. Losing the user's launch configurations is
    // worse than leaving a stale entry behind.
    if run_toml::strip_marker(&text).trim().is_empty() && !existing.trim().is_empty() {
        return Err(Error::Failed(format!(
            "{}: refusing to replace a non-empty file with an empty one",
            run_toml::RUN_TOML
        )));
    }
    project
        .write_file(run_toml::RUN_TOML, &text)
        .map_err(|err| Error::Failed(format!("{}: {err}", run_toml::RUN_TOML)))?;
    // Ask the IDE to re-list the run configurations: the frontend reloads
    // `.openidea/run.toml` when that event arrives, so an open Run dialog or
    // Services picks the new command line up without restarting the project.
    if let Err(error) = host::refresh_run_configurations(Some(project)) {
        host::log(
            openidea_plugin::LogLevel::Debug,
            &format!("jvm-default-parameters: refresh run configurations: {error}"),
        );
    }
    Ok((changed, pruned))
}

/// Whether a changed path can change the generated configurations: the run
/// configurations file, the project settings, or a build file.
fn is_relevant_change(path: &str) -> bool {
    let path = path.replace('\\', "/").to_ascii_lowercase();
    let name = path.rsplit('/').next().unwrap_or("");
    name == "pom.xml"
        || name == "build.gradle"
        || name == "build.gradle.kts"
        || (name == "run.toml" && path.contains(".openidea/"))
        || (name == "settings.toml" && path.contains(".openidea/"))
}

fn load_defaults() -> Defaults {
    settings::load(&HostSettings)
}

/// The settings that apply to `project`: its own `.openidea/settings.toml` layer
/// first (what the IDE writes when a project is open), then the host's value —
/// which is the **global** one in a background activation, where there is no
/// window for the host to resolve a project from.
fn load_defaults_for(project: &Project) -> Defaults {
    let local = project
        .read_file(project_settings::PROJECT_SETTINGS)
        .map(|text| project_settings::read_plugin_values(&text, PLUGIN_ID))
        .unwrap_or_default();
    settings::load(&MergedSettings { local })
}

/// Project values first, then the host's answer (global in the background).
struct MergedSettings {
    local: std::collections::BTreeMap<String, String>,
}

impl SettingsSource for MergedSettings {
    fn setting(&self, key: &str) -> Option<String> {
        self.local.get(key).cloned().or_else(|| host::setting(key))
    }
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

// Plugin API 1.24: the `runConfigurations` export exists only so the host lets
// the plugin refresh the run list after writing the file.
register_plugin!(JvmParams, run_configurations);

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
        let mock = MockHost::install().with_capabilities(&["project.read", "project.write", "events"]);
        mock.set_project_root(Some(root));
        mock
    }

    fn run_command(mock: &MockHost, command: &str) -> String {
        let invocation = mock.invocation();
        match JvmParams::default().run_command(command, &invocation, None) {
            Ok(text) => text.unwrap_or_default(),
            Err(err) => panic!("{command} failed: {err:?}"),
        }
    }

    fn read_run_toml(mock: &MockHost) -> String {
        let invocation = mock.invocation();
        let project = invocation.project().expect("a project");
        project.read_file(run_toml::RUN_TOML).unwrap_or_default()
    }

    /// The event the workbench posts on Settings › Plugins → Apply, after the
    /// host checked that one of this plugin's own keys changed.
    fn settings_changed() -> Event {
        Event::Other {
            kind: "settings-changed".into(),
            data: "[\"jvmParams.vmOptions\"]".into(),
        }
    }

    #[test]
    fn activation_listens_to_settings_changes() {
        let mock = project("/review-jvm");
        let mut plugin = JvmParams::default();
        let context = mock.context(PLUGIN_ID);
        plugin.activate(&context).expect("activation");

        assert!(
            mock.subscriptions().contains(&openidea_plugin::EventKind::SettingsChanged),
            "the settings-changed event is not subscribed: {:?}",
            mock.subscriptions()
        );
    }

    #[test]
    fn a_settings_change_creates_a_missing_run_toml() {
        let mock = project("/review-jvm");
        mock.add_file("pom.xml", POM);
        mock.add_file("src/main/java/demo/App.java", APP);
        mock.set_setting("jvmParams.vmOptions", "\"-Xmx2g\"");
        // The project was already scanned in an earlier activation, so only a
        // real event can explain the rebuild.
        let mut plugin = JvmParams { scanned: true, ..Default::default() };
        let invocation = mock.invocation();

        plugin.handle_events(&[settings_changed()], &invocation);

        assert!(
            read_run_toml(&mock).contains("application:demo.App"),
            "settings-changed did not create run.toml"
        );
    }

    #[test]
    fn a_settings_change_reapplies_even_when_every_token_is_present() {
        let mock = project("/review-jvm");
        mock.add_file("pom.xml", POM);
        mock.add_file("src/main/java/demo/App.java", APP);
        // Every configured token is already in the file, so the cheap staleness
        // check says "fresh" — only forcing a re-apply removes the stale table.
        mock.add_file(
            ".openidea/run.toml",
            "[[configurations]]\n\
             id = \"application:demo.App\"\n\
             name = \"App\"\n\
             kind = \"spring-boot\"\n\
             command = \"java\"\n\
             debug-adapter = \"java-debug\"\n\
             args = [\"-Xmx2g\", \"-cp\", \"${classpath}\", \"demo.App\"]\n\
             \n\
             [[configurations]]\n\
             id = \"application:demo.Gone\"\n\
             name = \"Gone\"\n\
             kind = \"spring-boot\"\n\
             command = \"java\"\n\
             debug-adapter = \"java-debug\"\n\
             args = [\"-cp\", \"${classpath}\", \"demo.Gone\"]\n",
        );
        mock.set_setting("jvmParams.vmOptions", "\"-Xmx2g\"");
        mock.set_setting("jvmParams.pruneStale", "true");
        let mut plugin = JvmParams { scanned: true, ..Default::default() };
        let invocation = mock.invocation();

        plugin.handle_events(&[settings_changed()], &invocation);

        let text = read_run_toml(&mock);
        assert!(!text.contains("demo.Gone"), "the stale table survived:\n{text}");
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

        run_command(&mock, APPLY_COMMAND);
        assert_eq!(read_run_toml(&mock), existing, "run.toml was rewritten");
    }

    #[test]
    fn a_changed_setting_updates_the_value_the_plugin_wrote_before() {
        let mock = project("/review-jvm");
        mock.add_file("pom.xml", POM);
        mock.add_file("src/main/java/demo/App.java", APP);
        mock.set_setting("jvmParams.vmOptions", "\"-Xms2g\"");
        run_command(&mock, APPLY_COMMAND);
        assert!(read_run_toml(&mock).contains("-Xms2g"));

        // `append` must not mistake the plugin's own previous value for a value
        // the configuration already carried: a change in Settings has to win.
        mock.set_setting("jvmParams.vmOptions", "\"-Xms4g\"");
        run_command(&mock, APPLY_COMMAND);

        let text = read_run_toml(&mock);
        let args = text.lines().find(|line| line.starts_with("args = ")).unwrap_or_default();
        assert!(args.contains("-Xms4g"), "the new value is missing:\n{text}");
        assert!(!args.contains("-Xms2g"), "the previous value survived:\n{text}");
    }

    #[test]
    fn a_run_toml_deleted_while_the_ide_is_open_is_rebuilt() {
        let mock = project("/review-jvm");
        mock.add_file("pom.xml", POM);
        mock.add_file("src/main/java/demo/App.java", APP);
        mock.set_setting("jvmParams.vmOptions", "\"-Xmx2g\"");
        // Simulate the activation that follows the deletion: settings are
        // re-read and the file is rebuilt without any command.
        let invocation = mock.invocation();
        let project = invocation.project().expect("a project");
        let defaults = load_defaults();
        apply_quietly(&project, &defaults);
        assert!(read_run_toml(&mock).contains("application:demo.App"));
    }

    #[test]
    fn the_project_settings_layer_wins_over_the_global_one() {
        let mock = project("/review-jvm");
        mock.add_file("pom.xml", POM);
        mock.add_file("src/main/java/demo/App.java", APP);
        // The host answers with the global value in the background…
        mock.set_setting("jvmParams.vmOptions", "\"-Xmx2g\"");
        // …and the project layer, written by the IDE's settings page, must win.
        mock.add_file(
            ".openidea/settings.toml",
            concat!(
                "plugins = { \"muyiluop.jvm-default-parameters\" = { ",
                "\"jvmParams.vmOptions\" = \"-Xmx9g -Dfrom.project=1\", ",
                "\"jvmParams.mode\" = \"append\" } }\n",
            ),
        );

        run_command(&mock, APPLY_COMMAND);
        let text = read_run_toml(&mock);

        assert!(text.contains("-Xmx9g"), "run.toml:\n{text}");
        assert!(text.contains("-Dfrom.project=1"), "run.toml:\n{text}");
        assert!(!text.contains("-Xmx2g"), "the global value leaked in:\n{text}");
    }

    #[test]
    fn a_trailing_option_added_in_the_settings_makes_the_file_stale() {
        let mock = project("/review-jvm");
        mock.add_file(
            ".openidea/run.toml",
            "[[configurations]]\nkind = \"spring-boot\"\nargs = [\"-Xms512M\", \"-cp\", \"${classpath}\", \"demo.App\"]\n",
        );
        let defaults = Defaults {
            vm_options: vec!["-Xms512M".to_string(), "-Dfrom.project=1".to_string()],
            ..Defaults::schema_defaults()
        };
        let invocation = mock.invocation();
        let project = invocation.project().expect("a project");
        assert!(needs_apply(&project, &defaults));
    }

    #[test]
    fn requires_plugin_api_1_24() {
        assert!(api_supports_auto_refresh("1.24.0"));
        assert!(api_supports_auto_refresh("1.25.0"));
        assert!(!api_supports_auto_refresh("1.23.0"));
        assert!(!api_supports_auto_refresh("1.3.0"));
        assert!(!api_supports_auto_refresh("0.1.61"));
    }
}
