# JVM Default Parameters（OpenIDEA 插件）

给 IDE 为项目列出的**每个 JVM 启动配置**统一加上 JVM 参数（`-Xmx`、`-D`、`-XX`…）和程序参数，
不用再一个个手动编辑启动配置。参数与 Spring 无关：只要是 JVM 应用，`-Dspring.profiles.active=dev`
这类值直接写在 VM options 或程序参数里就行，插件不认识任何框架概念。

> 插件 id：`muyiluop.jvm-default-parameters` · 插件 API `^1.24`（OpenIDEA v0.1.61 及以上；更早的 IDE 用 0.8.0）

> 安装时会校验 `engines.openidea`：低于 0.1.61 的 IDE 会直接拒绝安装本版本（用开发链接方式加载时，
> 插件启动也会提示并停止工作）。旧版本 IDE 请在设置 › 插件里安装 0.8.0。

## 它解决什么问题

多模块 / 微服务工程里，IDE 会自动为每个 `@SpringBootApplication` 主类生成启动项
（`java -cp ${classpath} <主类>`），但这些自动生成项**没有 VM 参数**入口，也不能被插件直接编辑。
本插件把这些启动项以 **相同 id** 写进项目里的 `.openidea/run.toml`——宿主对同 id 的规则是
「保存的配置赢」，于是你在运行对话框里点开的还是原来那条，但命令行已经带上了你的参数。

## 快速开始

1. `Settings › Plugins › JVM Default Parameters` 里填 `VM options`（例如
   `-Dspring.cloud.nacos.config.namespace=dev`）和/或 `程序参数`。
2. 插件会自动把参数写进 `.openidea/run.toml`：IDE 启动、文件被删除/被改写、设置页点「应用」、
   构建文件变化时都会重新应用；写完后还会让 IDE 重新列一遍运行配置，已打开的
   Run 对话框/服务面板会直接刷新。
3. 打开运行对话框，直接启动即可。也可以随时手动执行 **JVM 参数：刷新启动配置**。
   如果某次改完设置没有自动生效（旧版本 IDE 偶尔会漏事件，或插件刚更新还没重启），
   执行 **JVM 参数：刷新启动配置**（命令面板 / Run Anything，可绑定快捷键）即可立即重写
   `run.toml`。

只想看会写什么：执行 **JVM 参数：预览**（不写任何文件）。

## 它写了什么

| 文件 | 作用 |
| --- | --- |
| `.openidea/run.toml` | 为每个检测到的启动类保存一条与 IDE 同 id 的配置，命令行带上你的参数 |

这个文件是**派生缓存**：插件在 IDE 启动、`run.toml` 被删除或被改写、设置/构建文件变化时自动重建，
所以 `git clean`、切分支、或 IDE 自己的配置编辑器覆盖都不会让参数永久丢失。

文件顶部有一行 `# jvm-default-parameters: {…}`，记录插件上次写进去的参数。它让「把 `-Xms512M`
改成 `-Xms256M`」能真正改动已生成的配置：合并时先替换插件自己的旧值，再写当前值；你在
运行配置里手动改过的值不匹配这行记录，仍然保留。没有这行记录的旧文件会在第一次应用时
按当前设置接管一次（只动设置里配置的键）。

生成的一条长这样（和 IDE 自己的导入器写法一致，`${classpath}` 由 IDE 启动前解析）：

```toml
[[configurations]]
id = "application:attach-dma:com.attach.dma.AttachDmaApplication"
name = "AttachDmaApplication"
kind = "spring-boot"
module = "attach-dma"
command = "java"
debug-adapter = "java-debug"
args = ["-Dspring.cloud.nacos.config.namespace=dev", "-cp", "${classpath}", "com.attach.dma.AttachDmaApplication", "--server.port=8081"]
```

* 只处理检测到的应用，**不动**你手写在该文件里的其它配置；
* 同名的 `env`、`cwd`、`before-launch` 等字段原样保留，**只改需要改的那一行**：
  注释、键的顺序、空行都不动，所以一次 Apply 的 diff 通常只有 `args` 一行；
* 幂等：重复执行不会重复追加，第二次运行零改动。

### 清理：删除已不存在的应用留下的配置

模块改名/删除、主类移动之后，插件之前写下的配置会留在 `run.toml` 里，点开就启动失败。
`jvmParams.pruneStale`（默认开）会在每次 Apply 时删掉这类表，**判定条件很窄**，必须同时满足：

* `id` 以 `application:` 开头，且不在本次检测到的应用里；
* 表本身是插件写的形态：`kind = "spring-boot"`、`command = "java"`、
  `debug-adapter = "java-debug"`，且 `args` 里有 `-cp` 和 `${classpath}`。

你自己写的配置（其它 id、其它 kind、手改过的命令行）不会被删。删除的 id 会写进报告。

## 合并规则

* **append（默认）**：配置里已有的值一个不动，只补它没有的开关。`-Xmx4g` 不会被 `-Xmx2g` 覆盖，
  但缺的 `-Dnacos.namespace` 会补上；程序参数按选项名去重，不会重复。
* **override**：同名开关（`-Xmx`、`-Dkey`、`-XX:Name`、`-javaagent:path`）用你的值替换，位置不变。
* 两种模式都**幂等**，也都保持配置里原有的参数顺序。

## 设置项

| 键 | 默认 | 说明 |
| --- | --- | --- |
| `jvmParams.enabled` | `true` | 总开关 |
| `jvmParams.vmOptions` | 空 | 加到每个配置上的 JVM 参数（多行文本框，一行一个或写在一行，可带引号） |
| `jvmParams.programArgs` | 空 | 加在主类之后的程序参数（多行文本框） |
| `jvmParams.mode` | `append` | `append` / `override` |
| `jvmParams.pruneStale` | `true` | 删除已不存在的应用留下的旧配置（见“清理”） |

设置页只有这 5 项，代码里不再有「看不见也改不到」的隐藏键。

## 作用域

OpenIDEA 0.1.61 起，插件设置页在打开工程时按**项目级**保存到 `.openidea/settings.toml`，
所以不同工程可以各配一套参数。更早的 IDE 只写全局设置，那时所有工程共用一份值。

插件读设置时**先读项目层**（自己解析 `.openidea/settings.toml` 的 `[plugins."…"]` 表或 IDE 写的
内联 `plugins = { … }` 表），项目层没有的键才回退到全局。这样后台自动应用（没有窗口、宿主只返回
全局值）也能拿到项目自己的参数。

本插件不再改写 `settings.toml`：写它的项目层是 IDE 自己的职责，插件之前那套「追加 `[plugins."…"]` 表」
的做法在 IDE 已经写入内联 `plugins = { … }` 时会把文件写坏（非法 TOML），0.9.0 起已移除。

## 多语言

界面文字（命令标题、设置项标题/说明）由宿主按 `locales/<语言>.json` 的对照表翻译：
`zh.json`（简体）、`zh-CN.json`。运行时的提示与报告由 `src/text.rs` 按 `host::locale()` 输出中英文。
要加语言：复制 `locales/zh.json` 改名翻译，键必须与 `plugin.toml` / `settings.schema.json` 的英文原文逐字一致。

## 能力

* `project.read`（必需）：读 `pom.xml` / `build.gradle{,.kts}` / 源码。
* `events`（必需）：接收 `files-changed`（`run.toml` 被删除/覆盖、构建文件变化）和
  `settings-changed`（设置页保存后立即重扫），两者都会触发自动重建。
* `project.write`（可选）：写 `.openidea/run.toml`。第一次执行时 IDE 会问一次。

没有 `process:*` 能力 —— 本插件不启动任何进程，只写文件。

## 已知限制

* **检测范围跟随 IDE**：宿主目前只把「构建里用了 Spring Boot 插件的模块」里的
  `@SpringBootApplication` 主类列成 `java -cp` 启动项，所以插件也只覆盖这些；面向的是所有 JVM 应用的
  参数注入，而不是 Spring 特有行为。
* 检测规则（模块判定、最浅包优先、每模块 400 个源文件预算、Kotlin `fun main` 的文件 facade）与宿主
  `crates/ide-run/src/detect.rs` 保持一致，id 才能对上；改检测逻辑时要两边一起改。
* 宿主的 `Project::find_files` 返回**绝对路径**（SDK 文档即如此），插件在 `find()` 里先按
  `project.root()` 归一化成项目相对路径（`/` 分隔，Windows 盘符大小写/反斜杠都兼容），检测、主类匹配、
  读取都用这一套路径。
* 清理只在扫描可信时执行：设置开着、没有读取失败/达到上限、且检测到至少一个模块。扫描不完整时旧配置
  原样保留，报告里会说明原因；一次改写绝不会把非空的 `run.toml` 变成空文件。
* 设置页改完参数点「应用」即生效（`settings-changed` 事件触发重扫），不需要再执行命令；
  新增模块 / 新增启动类同理。
* 删除模块或改主类后，旧的 `application:*` 配置由 `pruneStale` 自动清理（判定条件见“清理”一节）；关掉它则会保留，需要手工删。
* `.openidea/run.toml` 里如果有跨多行的 `args` 数组、重复 id 或无法识别的表头，插件会**拒绝写入**并报错，
  宁可不动也不写坏文件。

## 安装

### 用现成的插件包

**A. 插件市场索引（能收到更新）**：`设置 › 插件` → 齿轮菜单 → **插件仓库…** → 「插件市场索引 URL：」填

```text
https://raw.githubusercontent.com/muyiluop/openidea-plugins/refs/heads/main/market/index.json
```

然后在 **插件市场** 标签页里安装。留空恢复默认官方市场。

**B. 插件包文件**：下载 `release/muyiluop.jvm-default-parameters-0.8.0.oiplugin`，
`设置 › 插件` → 齿轮菜单 → **从插件包文件安装…**（已签名，对话框会显示发布者 `muyiluop`）。

**C. 解压 zip**：

1. 下载仓库根目录的 `release/muyiluop.jvm-default-parameters-0.8.0.zip`。
2. 解压到插件目录（得到一个 `muyiluop.jvm-default-parameters` 文件夹）：

   ```text
   Windows: %APPDATA%\ai.l0ng.openidea\plugins\
   macOS:   ~/Library/Application Support/ai.l0ng.openidea/plugins/
   Linux:   ~/.local/share/ai.l0ng.openidea/plugins/
   ```

3. IDE 里 `Settings › Plugins` 点 **Reload**，允许 `project.read`（和 `project.write`）。
4. 分享就把 zip 原样发出去。

### 从源码构建

```bash
cargo install --locked --git https://github.com/l0ng-ai/openidea ide-host --bin openidea-plugin
rustup target add wasm32-wasip2

cd jvm-default-parameters        # 仓库里的插件目录
cargo test                       # 核心逻辑（crates/jvm-params-core，82 个测试，无需 SDK）
openidea-plugin build            # → dist/plugin.wasm
openidea-plugin link             # 链进插件目录，然后 Settings › Plugins › Reload
```

本机实测：SDK `tag = "v0.1.39"`，`wasm32-wasip2` 组件 325,763 字节；`crates/jvm-params-core`
`cargo test` 82 passed，另有 3 个跑在 SDK `MockHost` 上的命令级测试。打包（脚本在仓库根目录，对任意插件目录通用）：

```powershell
pwsh -File scripts/package.ps1 -Plugin jvm-default-parameters  # 测试 + 构建 + 打包
pwsh -File scripts/package.ps1 -UseExistingWasm                 # 已有 dist/plugin.wasm 时只重打包
```

## 结构

```text
jvm-default-parameters/
  plugin.toml              清单（API 1.3，两个命令，project.read/write）
  settings.schema.json     设置界面（6 项）
  locales/                 中英文对照表
src/lib.rs               SDK 适配层：读设置 → 扫描 → 自动/手动写 run.toml
  src/text.rs              运行时中英文字
  crates/jvm-params-core/  可离线测试的核心逻辑
    detect.rs              模块与 Spring Boot 插件判定（对齐宿主）
    springboot.rs          @SpringBootApplication 主类检测（对齐宿主）
    run_toml.rs            .openidea/run.toml 的读写与合并
project_settings.rs    （保留的历史代码，0.9.0 起不再调用）
    settings.rs            6 个设置项
    merge.rs / shell.rs    命令行参数解析与合并
  dist/plugin.wasm         构建产物（忽略提交）
```

## License

MIT

## 发布

签名包与市场索引怎么生成、怎么上架社区市场，见仓库根目录的 [docs/publishing.md](../docs/publishing.md)：
`wsl -e bash scripts/publish.sh` 一条命令产出 `release/<id>-<version>.oiplugin` 并刷新 `market/index.json`。
