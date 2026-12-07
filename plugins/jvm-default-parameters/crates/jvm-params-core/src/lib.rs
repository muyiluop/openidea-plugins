//! Host-independent logic behind the OpenIDEA "JVM Default Parameters" plugin.
//!
//! The plugin itself is a thin wrapper around this crate: everything that can be
//! unit tested lives here, where it compiles and tests with only `serde_json` and
//! no network or OpenIDEA SDK.
//!
//! One job, three steps:
//!
//! ```text
//! settings ─► Defaults ─► springboot::apps ─► run_toml::entries ─► .openidea/run.toml
//!            (JVM options,                       (same ids as the IDE)      (inject)
//!             program arguments)                                          │
//!                                    project_settings::upsert ─► .openidea/settings.toml
//!                                                (pin the values to this project)
//! ```
//!
//! There is no Spring Boot-specific behaviour beyond *finding* the applications:
//! the parameters themselves are plain JVM options and program arguments, so the
//! plugin works for any JVM application the IDE lists.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod detect;
pub mod merge;
pub mod project_settings;
pub mod run_toml;
pub mod settings;
pub mod shell;
pub mod springboot;

pub use merge::Mode;
pub use settings::{Defaults, SettingsSource};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::{detect, Files, MapReader};

    const BOOT_POM: &str = "<project><build><plugins><plugin>\
        <artifactId>spring-boot-maven-plugin</artifactId></plugin></plugins></build></project>";

    /// The whole chain on a two-module project, twice: the entries carry the JVM
    /// options and the program arguments, and the second pass changes nothing.
    #[test]
    fn applies_the_parameters_to_every_application_and_stays_stable() {
        let reader = MapReader::new()
            .with("pom.xml", "<project><packaging>pom</packaging></project>")
            .with("attach-ai/pom.xml", BOOT_POM)
            .with("attach-dma/pom.xml", BOOT_POM)
            .with(
                "attach-ai/src/main/java/com/attach/ai/AttachAiApplication.java",
                "package com.attach.ai;\n@SpringBootApplication\npublic class AttachAiApplication { public static void main(String[] a) {} }\n",
            )
            .with(
                "attach-dma/src/main/java/com/attach/dma/AttachDmaApplication.java",
                "package com.attach.dma;\n@SpringBootApplication\npublic class AttachDmaApplication { public static void main(String[] a) {} }\n",
            );
        let files = Files {
            poms: vec!["pom.xml".into(), "attach-ai/pom.xml".into(), "attach-dma/pom.xml".into()],
            gradle_builds: Vec::new(),
        };
        let project = detect("/p", &files, &reader);
        let sources = vec![
            "attach-ai/src/main/java/com/attach/ai/AttachAiApplication.java".to_string(),
            "attach-dma/src/main/java/com/attach/dma/AttachDmaApplication.java".to_string(),
        ];
        let apps = springboot::apps(&project, &sources, &reader);
        assert_eq!(apps.len(), 2, "{apps:?}");

        let mut defaults = settings::Defaults::schema_defaults();
        defaults.vm_options = vec!["-Dspring.cloud.nacos.config.namespace=new_dev_local".to_string()];
        defaults.program_args = vec!["--server.port=0".to_string()];
        let entries = run_toml::entries(&apps, &defaults);
        assert_eq!(
            entries[0].args,
            vec![
                "-Dspring.cloud.nacos.config.namespace=new_dev_local",
                "-cp",
                "${classpath}",
                "com.attach.ai.AttachAiApplication",
                "--server.port=0",
            ]
        );

        let (once, changed) = run_toml::upsert("", &entries, &defaults).expect("upsert");
        assert_eq!(changed, 2);
        let (twice, changed) = run_toml::upsert(&once, &entries, &defaults).expect("upsert");
        assert_eq!(changed, 0, "{twice}");
        assert_eq!(once, twice);
    }

    #[test]
    fn the_plugin_never_asks_for_process_capabilities() {
        // The plugin only writes files; launching is the IDE's job.
        let manifest = include_str!("../../../plugin.toml");
        assert!(!manifest.contains("process:"), "{manifest}");
    }
}
