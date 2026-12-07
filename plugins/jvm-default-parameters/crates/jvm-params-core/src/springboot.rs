//! Spring Boot applications, detected exactly the way the IDE detects them.
//!
//! The IDE materialises one launch configuration per `@SpringBootApplication` main
//! class: `java -cp ${classpath} <class>` in the owning module, id
//! `application:<module>:<class>` (or `application:<class>` for the build at the
//! project root), name = simple class name — see
//! `crates/ide-run/src/detect.rs::spring_boot_apps` upstream. Those configurations
//! carry no VM options and a plugin cannot edit them, so the way to give them
//! parameters is to save configurations with the **same id** in
//! `.openidea/run.toml`: the host lists saved configurations and drops the
//! detected one whose id is already saved.
//!
//! The rules below are a line-by-line port of the upstream `spring_boot_classes`
//! and `spring_boot_class`, so an id the plugin writes is an id the IDE lists:
//! per module, breadth-first over `src/main/{java,kotlin}`, the shallowest package
//! that declares an application class wins, 400 source files per module, 256 KiB
//! per file.

use crate::detect::{self, Reader};

/// Source files read per module, as upstream does.
const SCAN_BUDGET: usize = 400;

/// Largest source file that is read, as upstream does.
const MAX_SOURCE: usize = 256 * 1024;

/// The main source roots of a module.
const MAIN_TREES: [&str; 2] = ["src/main/java/", "src/main/kotlin/"];

/// One detected Spring Boot application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    /// `application:<module>:<class>`, the id the IDE gives the same application.
    pub id: String,
    /// The simple class name, which is what the IDE names the configuration.
    pub name: String,
    /// Owning module, relative to the project root; empty for the root build.
    pub module: String,
    /// Binary name of the main class.
    pub main_class: String,
}

/// Source files considered for detection: project-relative paths below
/// `src/main/java` or `src/main/kotlin`.
pub fn source_globs() -> Vec<&'static str> {
    vec!["**/src/main/java/**/*.java", "**/src/main/kotlin/**/*.kt"]
}

/// Spring Boot applications of `project`, reading the sources in `sources`
/// through `reader`.
pub fn apps(project: &detect::Project, sources: &[String], reader: &dyn Reader) -> Vec<App> {
    let mut out = Vec::new();
    for module in project.modules.iter().filter(|module| module.spring_boot) {
        let dir = module.dir.trim_end_matches('/');
        let mut candidates: Vec<(usize, &String)> = sources
            .iter()
            .filter_map(|source| depth_in_main_tree(source, dir).map(|depth| (depth, source)))
            .collect();
        candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));

        // Level by level, like upstream: the application class sits in the root
        // package of the code it scans, so the shallowest package that declares
        // one wins and deeper packages are never even read.
        let mut found: Vec<String> = Vec::new();
        let mut budget = SCAN_BUDGET;
        let mut index = 0;
        while index < candidates.len() && found.is_empty() && budget > 0 {
            let depth = candidates[index].0;
            while index < candidates.len() && candidates[index].0 == depth && budget > 0 {
                let source = candidates[index].1;
                index += 1;
                budget -= 1;
                let Some(text) = reader.read(source) else {
                    continue;
                };
                if text.len() > MAX_SOURCE {
                    continue;
                }
                if let Some(class) = main_class(&text, source) {
                    found.push(class);
                }
            }
        }
        found.sort();
        found.dedup();
        for class in found {
            out.push(app(dir, &class));
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

fn app(module: &str, class: &str) -> App {
    let name = class.rsplit(['.', '$']).next().unwrap_or(class).to_owned();
    let id = if module.is_empty() {
        format!("application:{class}")
    } else {
        format!("application:{}:{class}", module.replace('\\', "/"))
    };
    App { id, name, module: module.to_owned(), main_class: class.to_owned() }
}

/// The directory depth below the module's main source tree, or `None` when
/// `source` is outside that module's main sources.
fn depth_in_main_tree(source: &str, module: &str) -> Option<usize> {
    let source = source.replace('\\', "/");
    let prefix = if module.is_empty() {
        String::new()
    } else {
        format!("{}/", module.trim_matches('/'))
    };
    let rest = source.strip_prefix(&prefix)?;
    MAIN_TREES
        .iter()
        .find_map(|tree| rest.strip_prefix(tree))
        .map(|rest| rest.matches('/').count())
}

/// The binary name of the `@SpringBootApplication` main class declared in
/// `source`, mirroring `spring_boot_class` upstream.
pub fn main_class(source: &str, path: &str) -> Option<String> {
    let code: Vec<&str> = source
        .lines()
        .map(|line| line.split("//").next().unwrap_or_default())
        .collect();
    let code = code.join("\n");
    // Upstream requires the annotation first, for Java and Kotlin alike: a plain
    // `fun main` in an application module is not a Spring Boot launch target.
    let at = code.find("@SpringBootApplication")?;
    let package = code
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix("package "))
        .map(|rest| rest.trim_end_matches(';').trim().to_owned())
        .filter(|package| !package.is_empty());
    let qualify = |name: &str| match &package {
        Some(package) => format!("{package}.{name}"),
        None => name.to_owned(),
    };

    if path.ends_with(".kt") {
        // A top-level `fun main` compiles into the file facade (`AppKt`, or the
        // name given by `@file:JvmName`).
        if code.lines().any(|line| line.starts_with("fun main(")) {
            let facade = code
                .lines()
                .find_map(|line| line.trim().strip_prefix("@file:JvmName(")?.split('"').nth(1).map(str::to_owned))
                .unwrap_or_else(|| {
                    let stem = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".kt");
                    let mut chars = stem.chars();
                    let upper: String = chars
                        .next()
                        .map(|c| c.to_uppercase().chain(chars).collect())
                        .unwrap_or_default();
                    format!("{upper}Kt")
                });
            return Some(qualify(&facade));
        }
        if !code.contains("fun main(") {
            return None;
        }
    } else if !code.contains("void main(") {
        return None;
    }

    let class: String = code[at..]
        .split_whitespace()
        .skip_while(|token| *token != "class")
        .nth(1)?
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
        .collect();
    if class.is_empty() {
        return None;
    }
    Some(qualify(&class))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::{detect, Files, MapReader};

    const BOOT_POM: &str = "<project><build><plugins><plugin>\
        <artifactId>spring-boot-maven-plugin</artifactId></plugin></plugins></build></project>";

    fn project(reader: &MapReader, files: Files) -> detect::Project {
        detect("D:\\work\\app", &files, reader)
    }

    fn files(poms: &[&str]) -> Files {
        Files {
            poms: poms.iter().map(|p| p.to_string()).collect(),
            gradle_builds: Vec::new(),
        }
    }

    #[test]
    fn finds_an_application_in_a_module() {
        let reader = MapReader::new()
            .with("pom.xml", "<project><packaging>pom</packaging></project>")
            .with("attach-dma/pom.xml", BOOT_POM)
            .with(
                "attach-dma/src/main/java/com/attach/dma/AttachDmaApplication.java",
                "package com.attach.dma;\n\n@SpringBootApplication\npublic class AttachDmaApplication {\n    public static void main(String[] args) {}\n}\n",
            )
            .with(
                "attach-dma/src/main/java/com/attach/dma/service/DmaService.java",
                "package com.attach.dma.service;\n\n@SpringBootApplication\npublic class DmaService {\n    public static void main(String[] args) {}\n}\n",
            );
        let project = project(&reader, files(&["pom.xml", "attach-dma/pom.xml"]));
        let sources = vec![
            "attach-dma/src/main/java/com/attach/dma/AttachDmaApplication.java".to_string(),
            "attach-dma/src/main/java/com/attach/dma/service/DmaService.java".to_string(),
        ];
        let apps = apps(&project, &sources, &reader);
        assert_eq!(apps.len(), 1, "only the shallowest package counts: {apps:?}");
        assert_eq!(apps[0].id, "application:attach-dma:com.attach.dma.AttachDmaApplication");
        assert_eq!(apps[0].name, "AttachDmaApplication");
        assert_eq!(apps[0].module, "attach-dma");
    }

    #[test]
    fn ignores_modules_without_the_plugin() {
        let reader = MapReader::new()
            .with("pom.xml", "<project><artifactId>parent</artifactId></project>")
            .with("attach-dma/pom.xml", "<project><artifactId>attach-dma</artifactId></project>")
            .with(
                "attach-dma/src/main/java/a/App.java",
                "package a;\n@SpringBootApplication\npublic class App { public static void main(String[] a) {} }\n",
            );
        let project = project(&reader, files(&["pom.xml", "attach-dma/pom.xml"]));
        let sources = vec!["attach-dma/src/main/java/a/App.java".to_string()];
        assert!(apps(&project, &sources, &reader).is_empty());
    }

    #[test]
    fn root_build_ids_have_no_module() {
        let reader = MapReader::new()
            .with("pom.xml", BOOT_POM)
            .with(
                "src/main/java/demo/App.java",
                "package demo;\n@SpringBootApplication\npublic class App { public static void main(String[] a) {} }\n",
            );
        let project = project(&reader, files(&["pom.xml"]));
        let sources = vec!["src/main/java/demo/App.java".to_string()];
        let apps = apps(&project, &sources, &reader);
        assert_eq!(apps.len(), 1, "{apps:?}");
        assert_eq!(apps[0].id, "application:demo.App");
        assert_eq!(apps[0].module, "");
    }

    #[test]
    fn gradle_modules_are_detected_too() {
        let reader = MapReader::new()
            .with("gradle-app/build.gradle.kts", "plugins {\n    id(\"org.springframework.boot\") version \"3.3.0\"\n}\n")
            .with(
                "gradle-app/src/main/kotlin/demo/ShopApplication.kt",
                "package demo\n\n@SpringBootApplication\nclass ShopApplication {\n    companion object {\n        @JvmStatic\n        fun main(args: Array<String>) { runApplication<ShopApplication>(*args) }\n    }\n}\n",
            );
        let files = Files {
            poms: Vec::new(),
            gradle_builds: vec!["gradle-app/build.gradle.kts".to_string()],
        };
        let project = project(&reader, files);
        let sources = vec!["gradle-app/src/main/kotlin/demo/ShopApplication.kt".to_string()];
        let apps = apps(&project, &sources, &reader);
        assert_eq!(apps.len(), 1, "{apps:?}");
        assert_eq!(apps[0].id, "application:gradle-app:demo.ShopApplication");
    }

    #[test]
    fn kotlin_top_level_main_uses_the_file_facade() {
        let src = "package demo\n\n@SpringBootApplication\nclass App\n\nfun main(args: Array<String>) {}\n";
        assert_eq!(main_class(src, "src/main/kotlin/demo/Shop.kt").as_deref(), Some("demo.ShopKt"));
        let src = "package demo\n@file:JvmName(\"Runner\")\n@SpringBootApplication\nclass App\nfun main() {}\n";
        assert_eq!(main_class(src, "src/main/kotlin/demo/Run.kt").as_deref(), Some("demo.Runner"));
    }

    #[test]
    fn a_kotlin_main_without_the_annotation_is_not_an_application() {
        // Upstream requires `@SpringBootApplication` for Kotlin as well.
        let src = "package demo\n\nfun main(args: Array<String>) { println(args.size) }\n";
        assert_eq!(main_class(src, "src/main/kotlin/demo/tools/Report.kt"), None);
    }

    #[test]
    fn a_class_without_main_is_not_an_application() {
        let src = "package a;\n@SpringBootApplication\npublic class App { void run() {} }\n";
        assert_eq!(main_class(src, "src/main/java/a/App.java"), None);
    }

    #[test]
    fn a_file_outside_the_main_trees_belongs_to_no_module() {
        assert_eq!(depth_in_main_tree("attach-ai/src/test/java/a/App.java", "attach-ai"), None);
        assert_eq!(depth_in_main_tree("attach-ai/src/main/java/a/App.java", "attach-dma"), None);
        assert_eq!(depth_in_main_tree("src/main/java/a/App.java", ""), Some(1));
        assert_eq!(depth_in_main_tree("m/src/main/kotlin/a/b/App.kt", "m"), Some(2));
    }
}
