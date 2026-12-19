//! The text the plugin writes itself, in the IDE's language.
//!
//! Text that comes from the manifest or the settings schema is translated by the
//! host from `locales/<tag>.json`; text the plugin builds (notifications, the
//! report a command returns, errors) has to be translated here, so these strings
//! follow `host::locale()`: Chinese for `zh`, `zh-CN`, `zh-Hans`, … and English
//! for everything else.

use openidea_plugin::host;

/// The strings of one command run, in the IDE's language.
#[derive(Debug, Clone, Copy)]
pub struct Text {
    zh: bool,
}

impl Text {
    /// Reads the IDE's language once per command.
    pub fn new() -> Self {
        let locale = host::locale().to_ascii_lowercase();
        Self { zh: locale.starts_with("zh") }
    }

    /// The notification title. The host does not translate a title the plugin
    /// passes to `host::notify`, so it is translated here.
    pub fn title(&self) -> &'static str {
        if self.zh {
            "JVM 默认参数"
        } else {
            "JVM Default Parameters"
        }
    }

    /// No project is open.
    pub fn open_a_project(&self) -> String {
        if self.zh {
            "请先打开一个项目".to_string()
        } else {
            "open a project first".to_string()
        }
    }

    /// The IDE is older than the plugin API this version needs.
    pub fn needs_newer_ide(&self, version: &str) -> String {
        if self.zh {
            format!(
                "本版本需要 OpenIDEA 0.1.61 及以上（插件 API 1.24），当前是 {version}。请在 Settings › Plugins 里改装 0.8.0（兼容旧版），或升级 IDE"
            )
        } else {
            format!(
                "this version needs OpenIDEA 0.1.61 or newer (plugin API 1.24); this IDE is {version}. Install 0.8.0 from Settings › Plugins for older IDEs, or update the IDE"
            )
        }
    }

    /// The master switch is off.
    pub fn disabled(&self) -> String {
        if self.zh {
            "插件已在 Settings › Plugins › JVM 默认参数 里关闭".to_string()
        } else {
            "JVM Default Parameters is disabled in Settings › Plugins".to_string()
        }
    }

    /// Nothing to inject yet.
    pub fn no_parameters(&self) -> String {
        if self.zh {
            "还没有配置参数：请在 Settings › Plugins › JVM 默认参数 里填写 VM options 或程序参数".to_string()
        } else {
            "no parameters configured yet: set the VM options or the program arguments in Settings › Plugins › JVM Default Parameters".to_string()
        }
    }

    /// Stale configurations were removed.
    pub fn pruned(&self, ids: &[String]) -> String {
        let list = ids.join(", ");
        if self.zh {
            format!("已删除 {} 条指向已不存在应用的旧配置：{list}", ids.len())
        } else {
            format!("removed {} stale configuration(s) of applications that are gone: {list}", ids.len())
        }
    }

    /// Stale configurations were kept because the scan cannot be trusted.
    pub fn skipped_prune(&self) -> String {
        if self.zh {
            "本次没有清理旧配置：没有读到任何构建文件，或扫描时有限制/读取失败。为避免误删，清理只在扫描完整时执行；确认项目正常后可再执行一次"
                .to_string()
        } else {
            "stale configurations were left alone: no build file was read, or the scan hit a limit / failed to read something. Pruning only runs on a complete scan, so that it cannot delete configurations by mistake; run the command again once the project looks right"
                .to_string()
        }
    }

    /// How many applications were found and how many tables changed.
    pub fn saved(&self, total: usize, changed: usize) -> String {
        if self.zh {
            format!(".openidea/run.toml：发现 {total} 个启动类，改写了 {changed} 条配置")
        } else {
            format!(".openidea/run.toml: {total} application(s) found, {changed} configuration(s) written")
        }
    }

    /// The values that will be injected.
    pub fn parameters(&self, vm: &str, program: &str, mode: &str) -> String {
        let vm = if vm.is_empty() { "—" } else { vm };
        let program = if program.is_empty() { "—" } else { program };
        if self.zh {
            format!("参数：VM = {vm} · 程序 = {program} · 合并方式 = {mode}")
        } else {
            format!("parameters: VM = {vm} · program = {program} · mode = {mode}")
        }
    }

    /// The heading of the application list.
    pub fn applications(&self, count: usize) -> String {
        if self.zh {
            format!("{count} 个启动类（id 与 IDE 自动识别的一致，写进去即可覆盖它们）：")
        } else {
            format!("{count} application(s) (same ids as the IDE detects — saving them replaces those entries):")
        }
    }

    /// Nothing was found.
    pub fn no_applications(&self) -> String {
        if self.zh {
            "没有检测到 Spring Boot 启动类：只有 build 里用了 Spring Boot 插件的模块才会被 IDE 列出来".to_string()
        } else {
            "no Spring Boot application found: the IDE only lists modules whose build applies the Spring Boot plugin"
                .to_string()
        }
    }

    /// The preview footer.
    pub fn preview_note(&self) -> String {
        if self.zh {
            "（预览：没有写任何文件）".to_string()
        } else {
            "(preview: nothing was written)".to_string()
        }
    }

    /// What to do after writing.
    pub fn next(&self) -> String {
        if self.zh {
            "下一步：打开运行对话框即可看到这些配置；若列表还是旧的，重新打开项目或重启 IDE".to_string()
        } else {
            "next: open the run dialog — the configurations are listed right away; reopen the project or restart the IDE if the list is stale"
                .to_string()
        }
    }

    /// A file or a glob that could not be handled.
    pub fn failed(&self, what: &str) -> String {
        if self.zh {
            format!("失败：{what}")
        } else {
            format!("failed: {what}")
        }
    }

    /// A hint appended after the failures.
    pub fn hint(&self, what: &str) -> String {
        if self.zh {
            format!("提示：{what}")
        } else {
            format!("hint: {what}")
        }
    }

    /// A `find_files` limit was reached: the list may be incomplete.
    pub fn truncated(&self, glob: &str, limit: u32) -> String {
        if self.zh {
            format!("{glob} 达到了 {limit} 条上限，可能存在漏检的模块")
        } else {
            format!("{glob} reached the limit of {limit} paths, some modules may be missing")
        }
    }

    /// The `project.write` capability is missing.
    pub fn need_write_capability(&self) -> String {
        if self.zh {
            "在 Settings › Plugins 里给本插件开启可选的 `project.write` 权限，才能写文件".to_string()
        } else {
            "allow the optional `project.write` capability for this plugin in Settings › Plugins to write files"
                .to_string()
        }
    }

    /// The summary notification after a successful run.
    pub fn done(&self, saved: usize) -> String {
        if self.zh {
            format!("已写入 {saved} 条运行配置")
        } else {
            format!("{saved} run configuration(s) written")
        }
    }

    /// Nothing was detected, so nothing could be written.
    pub fn no_applications_found(&self, found: usize, modules: usize) -> String {
        if self.zh {
            format!(
                "没有可写入的启动配置：检测到 {modules} 个模块、{found} 个 Spring Boot 启动类。请确认是 Maven/Gradle 工程，且模块的 build 里用了 Spring Boot 插件"
            )
        } else {
            format!(
                "nothing to write: {modules} module(s) and {found} Spring Boot application(s) found. Check that the project builds with Maven or Gradle and that the modules apply the Spring Boot plugin"
            )
        }
    }

    /// The values were already in the file.
    pub fn already_applied(&self) -> String {
        if self.zh {
            "运行配置已是最新，本次没有改动".to_string()
        } else {
            "the run configurations were already up to date; nothing changed".to_string()
        }
    }

    /// Some files failed while the rest went through.
    pub fn partially_done(&self, saved: usize, failures: usize) -> String {
        if self.zh {
            format!("已写入 {saved} 条运行配置，但有 {failures} 个错误")
        } else {
            format!("{saved} run configuration(s) written, with {failures} failure(s)")
        }
    }

    /// The preview notification.
    pub fn would_save(&self, count: usize) -> String {
        if self.zh {
            format!("会在 .openidea/run.toml 里写入 {count} 条运行配置")
        } else {
            format!("{count} application(s) would be saved in .openidea/run.toml")
        }
    }
}

impl Default for Text {
    fn default() -> Self {
        Self::new()
    }
}
