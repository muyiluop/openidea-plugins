//! Which modules of the project apply the Spring Boot plugin.
//!
//! A launch configuration the IDE detects is tied to a module: its id is
//! `application:<module-relative-path>:<main class>`, so the plugin has to agree
//! with the IDE on what a module is and whether it applies Spring Boot. The rules
//! below mirror `crates/ide-run/src/detect.rs::applies_spring_boot`:
//!
//! * the module directory holds a `pom.xml` that names `spring-boot-maven-plugin`
//!   and does not declare `<packaging>pom</packaging>`, or
//! * it holds a Gradle build that applies the Spring Boot plugin
//!   (`id("org.springframework.boot")` / `id 'org.springframework.boot'`, and not
//!   `apply false`).
//!
//! A module is simply the directory of a build file, relative to the project
//! root (`""` for the root build). Everything the plugin reads comes through
//! [`Reader`], so the whole detection is unit-testable without a file system.

use std::collections::BTreeMap;

/// The build files the plugin found in the project, as project-relative paths.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Files {
    pub poms: Vec<String>,
    pub gradle_builds: Vec<String>,
}

impl Files {
    /// The same files with project-relative, `/`-separated paths.
    ///
    /// `Project::find_files` returns **absolute** paths (the SDK documents "as
    /// absolute paths", and the host reports them that way in every released
    /// version). Detection needs project-relative paths instead: the module of a
    /// build file *is* its directory, and a module id has to match the host's, so
    /// an absolute path would turn `/proj/attach-dma/pom.xml` into the module
    /// `/proj/attach-dma` and never match a source file. Paths that are already
    /// relative — a test [`Reader`], or a host that changes its mind — are kept.
    pub fn relative_to(&self, root: &str) -> Files {
        Files {
            poms: self.poms.iter().filter_map(|path| relative_path(root, path)).collect(),
            gradle_builds: self
                .gradle_builds
                .iter()
                .filter_map(|path| relative_path(root, path))
                .collect(),
        }
    }
}

/// `path` relative to the project `root`, `/`-separated; `None` when the path is
/// absolute but not below `root` (nothing inside a project should be, so such an
/// entry is dropped instead of being mistaken for a module directory).
///
/// Comparison is ASCII case-insensitive because Windows reports `C:\…` and
/// `c:\…` interchangeably; `/` and `\` are treated alike for the same reason.
pub fn relative_path(root: &str, path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    let root = root.replace('\\', "/");
    let root = root.trim_end_matches('/');
    if root.is_empty() {
        return Some(path.trim_start_matches('/').to_string());
    }
    let path_lower = path.to_ascii_lowercase();
    let root_lower = root.to_ascii_lowercase();
    if path_lower == root_lower {
        return Some(String::new());
    }
    if path_lower.starts_with(&root_lower) && path_lower.as_bytes().get(root.len()) == Some(&b'/') {
        return Some(path[root.len() + 1..].to_string());
    }
    if path.starts_with('/') || (path.as_bytes().get(1) == Some(&b':') && path.as_bytes().get(2) == Some(&b'/')) {
        return None;
    }
    Some(path.trim_start_matches("./").trim_start_matches('/').to_string())
}

/// One module of the build: a directory with a build file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    /// Relative to the project root, `/`-separated; empty for the root build.
    pub dir: String,
    /// Whether the module's own build applies the Spring Boot plugin.
    pub spring_boot: bool,
}

/// What the plugin knows about the project's modules.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Project {
    /// Absolute root of the project, as the host reported it.
    pub root: String,
    /// Modules in directory order.
    pub modules: Vec<Module>,
}

impl Project {
    /// Whether any module applies the Spring Boot plugin.
    pub fn has_spring_boot(&self) -> bool {
        self.modules.iter().any(|module| module.spring_boot)
    }
}

/// Reads a project-relative path; the host lets unsaved editor contents win.
pub trait Reader {
    fn read(&self, relative_path: &str) -> Option<String>;
}

/// The modules of `files`, reading the build files through `reader`.
pub fn detect(root: &str, files: &Files, reader: &dyn Reader) -> Project {
    let mut modules: BTreeMap<String, Module> = BTreeMap::new();

    for pom in &files.poms {
        let dir = parent_dir(pom);
        let spring_boot = reader
            .read(pom)
            .is_some_and(|text| pom_applies_spring_boot(&text));
        merge(&mut modules, dir, spring_boot);
    }
    for build in &files.gradle_builds {
        let dir = parent_dir(build);
        let spring_boot = reader
            .read(build)
            .is_some_and(|text| gradle_applies_spring_boot(&text));
        merge(&mut modules, dir, spring_boot);
    }

    Project {
        root: root.to_string(),
        modules: modules.into_values().collect(),
    }
}

/// Adds a build file to its module; the Spring Boot flag is sticky.
fn merge(modules: &mut BTreeMap<String, Module>, dir: String, spring_boot: bool) {
    match modules.get_mut(&dir) {
        Some(module) => module.spring_boot |= spring_boot,
        None => {
            modules.insert(dir.clone(), Module { dir, spring_boot });
        }
    }
}

/// The directory of a build file, relative to the project root.
fn parent_dir(path: &str) -> String {
    let path = path.replace('\\', "/");
    match path.rsplit_once('/') {
        Some((dir, _)) => dir.trim_matches('/').to_string(),
        None => String::new(),
    }
}

/// Whether a `pom.xml` applies the Spring Boot plugin, as the IDE decides it.
pub fn pom_applies_spring_boot(contents: &str) -> bool {
    contents.contains("spring-boot-maven-plugin") && !contents.contains("<packaging>pom</packaging>")
}

/// Whether a Gradle build applies the Spring Boot plugin, as the IDE decides it:
/// the plugin id, not a dependency coordinate, and not `apply false`.
pub fn gradle_applies_spring_boot(contents: &str) -> bool {
    contents.lines().any(|line| {
        let line = line.split("//").next().unwrap_or_default();
        ["org.springframework.boot\"", "org.springframework.boot'"]
            .iter()
            .any(|plugin| line.contains(plugin))
            && !line.contains("apply false")
    })
}

/// A [`Reader`] over an in-memory map, for tests.
#[derive(Debug, Default)]
pub struct MapReader {
    files: BTreeMap<String, String>,
}

impl MapReader {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a file, normalizing `\` to `/` in the path.
    pub fn with(mut self, path: &str, contents: &str) -> Self {
        self.files.insert(normalize(path), contents.to_string());
        self
    }
}

impl Reader for MapReader {
    fn read(&self, relative_path: &str) -> Option<String> {
        self.files.get(&normalize(relative_path)).cloned()
    }
}

fn normalize(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches('/').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(poms: &[&str], gradle: &[&str]) -> Files {
        Files {
            poms: poms.iter().map(|p| p.to_string()).collect(),
            gradle_builds: gradle.iter().map(|p| p.to_string()).collect(),
        }
    }

    const BOOT_POM: &str = "<project><build><plugins><plugin>\
        <artifactId>spring-boot-maven-plugin</artifactId></plugin></plugins></build></project>";

    #[test]
    fn module_dirs_come_from_the_build_file_paths() {
        let reader = MapReader::new()
            .with("pom.xml", "<project><artifactId>parent</artifactId></project>")
            .with("attach-dma/pom.xml", BOOT_POM)
            .with("nested/deep/pom.xml", BOOT_POM);
        let project = detect("/p", &files(&["pom.xml", "attach-dma/pom.xml", "nested/deep/pom.xml"], &[]), &reader);
        let dirs: Vec<&str> = project.modules.iter().map(|m| m.dir.as_str()).collect();
        assert_eq!(dirs, ["", "attach-dma", "nested/deep"]);
        assert!(!project.modules[0].spring_boot);
        assert!(project.modules[1].spring_boot);
        assert!(project.has_spring_boot());
    }

    #[test]
    fn a_parent_pom_is_not_a_spring_boot_module() {
        assert!(!pom_applies_spring_boot(
            "<project><packaging>pom</packaging><build><plugins><plugin>\
             <artifactId>spring-boot-maven-plugin</artifactId></plugin></plugins></build></project>"
        ));
        assert!(pom_applies_spring_boot(BOOT_POM));
        assert!(!pom_applies_spring_boot("<project><artifactId>lib</artifactId></project>"));
    }

    #[test]
    fn a_spring_boot_starter_dependency_does_not_make_a_module_an_application() {
        // The IDE looks at the plugin, not at the dependencies.
        assert!(!pom_applies_spring_boot(
            "<project><dependencies><dependency>\
             <artifactId>spring-boot-starter-web</artifactId></dependency></dependencies></project>"
        ));
    }

    #[test]
    fn gradle_needs_the_plugin_id() {
        assert!(gradle_applies_spring_boot(
            "plugins {\n    id(\"org.springframework.boot\") version \"3.3.0\"\n}\n"
        ));
        assert!(gradle_applies_spring_boot("apply plugin: 'org.springframework.boot'\n"));
        assert!(!gradle_applies_spring_boot(
            "plugins {\n    id(\"org.springframework.boot\") version \"3.3.0\" apply false\n}\n"
        ));
        assert!(!gradle_applies_spring_boot(
            "dependencies {\n    implementation(\"org.springframework.boot:spring-boot-starter-web\")\n}\n"
        ));
        assert!(!gradle_applies_spring_boot("// id(\"org.springframework.boot\")\n"));
    }

    #[test]
    fn gradle_kotlin_dsl_uses_the_single_quoted_form_too() {
        assert!(gradle_applies_spring_boot("plugins {\n    id 'org.springframework.boot' version '3.3.0'\n}\n"));
    }

    #[test]
    fn a_directory_with_both_build_files_counts_once() {
        let reader = MapReader::new()
            .with("pom.xml", "<project><artifactId>a</artifactId></project>")
            .with("build.gradle", "plugins { id(\"org.springframework.boot\") }\n");
        let project = detect("/p", &files(&["pom.xml"], &["build.gradle"]), &reader);
        assert_eq!(project.modules.len(), 1);
        assert!(project.modules[0].spring_boot);
    }

    #[test]
    fn unreadable_build_files_contribute_nothing() {
        let reader = MapReader::new();
        let project = detect("/p", &files(&["pom.xml", "a/pom.xml"], &["build.gradle"]), &reader);
        assert_eq!(project.modules.len(), 2, "the root build is counted once");
        assert!(project.modules.iter().all(|m| !m.spring_boot));
    }

    #[test]
    fn absolute_paths_are_made_relative_to_the_project_root() {
        assert_eq!(relative_path("/proj", "/proj/pom.xml").as_deref(), Some("pom.xml"));
        assert_eq!(relative_path("/proj", "/proj/a/pom.xml").as_deref(), Some("a/pom.xml"));
        assert_eq!(relative_path("/proj/", "/proj/a/b/build.gradle").as_deref(), Some("a/b/build.gradle"));
        assert_eq!(relative_path("/proj", "/proj").as_deref(), Some(""));
        // Windows: drive letter case and separators are not significant.
        assert_eq!(relative_path(r"C:\work\proj", r"C:\work\proj\app\pom.xml").as_deref(), Some("app/pom.xml"));
        assert_eq!(relative_path(r"c:/work/proj/", r"C:\work\proj\pom.xml").as_deref(), Some("pom.xml"));
        // A path below another root, or outside the project, is dropped.
        assert_eq!(relative_path("/proj", "/other/pom.xml"), None);
        assert_eq!(relative_path("/proj", r"D:\elsewhere\pom.xml"), None);
        // Already-relative paths (a test reader) and `./` prefixes are kept usable.
        assert_eq!(relative_path("/proj", "a/pom.xml").as_deref(), Some("a/pom.xml"));
        assert_eq!(relative_path("/proj", "./a/pom.xml").as_deref(), Some("a/pom.xml"));
    }

    #[test]
    fn absolute_build_paths_detect_the_same_modules_as_relative_ones() {
        // The host hands `find_files` results over as absolute paths; detection
        // after `relative_to` has to agree with the relative control.
        let reader = MapReader::new().with("pom.xml", "<project/>").with("attach-dma/pom.xml", BOOT_POM);
        let relative = files(&["pom.xml", "attach-dma/pom.xml"], &[]);
        let absolute = files(&["/proj/pom.xml", "/proj/attach-dma/pom.xml"], &[]).relative_to("/proj");
        assert_eq!(absolute, relative);
        let detected = detect("/proj", &absolute, &reader);
        let dirs: Vec<&str> = detected.modules.iter().map(|m| m.dir.as_str()).collect();
        assert_eq!(dirs, ["", "attach-dma"]);
        assert!(detected.modules[1].spring_boot);
    }

    #[test]
    fn absolute_source_paths_never_reach_a_module_so_they_are_made_relative() {
        // What the bug looked like: without normalization, a source at
        // `/proj/src/main/java/demo/App.java` cannot start with the module prefix
        // `src/main/java/`, so a module that applies Spring Boot detects nothing.
        let source = "package demo;\n\
            @SpringBootApplication\n\
            public class App { public static void main(String[] args) {} }\n";
        let reader = MapReader::new().with("pom.xml", BOOT_POM).with("src/main/java/demo/App.java", source);
        let detected = detect("/proj", &files(&["/proj/pom.xml"], &[]).relative_to("/proj"), &reader);

        let absolute = vec!["/proj/src/main/java/demo/App.java".to_string()];
        assert!(crate::springboot::apps(&detected, &absolute, &reader).is_empty());
        let relative: Vec<String> =
            absolute.iter().filter_map(|path| relative_path("/proj", path)).collect();
        let apps = crate::springboot::apps(&detected, &relative, &reader);
        assert_eq!(apps.iter().map(|app| app.id.as_str()).collect::<Vec<_>>(), ["application:demo.App"]);
    }
}
