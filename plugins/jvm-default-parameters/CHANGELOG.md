# Changelog

## 0.9.1 — 设置「应用」后立即生效，改参数会真正落盘，设置页可手动刷新

0.9.0 的自愈有两个问题：改了设置/在新工程里点「应用」后 `run.toml` 不一定重建；
而且 `append` 合并不会更新**插件自己上次写的值**，把 `-Xms512M` 改成 `-Xms256M` 后
文件纹丝不动（实测复现）。

原因一：IDE 保存插件设置走的是设置存储，不是文件系统，只发 `settings-changed`、没有
`files-changed`。插件既没有声明 `on-event:settings-changed`，也没有订阅它，所以「应用」
根本不会唤醒插件；打开一次 `settings.toml` 触发 `editor-focused`，才碰巧生效。
原因二：`append` 的语义是「不覆盖配置已有的值」，而插件上一轮写进去的值也被算成“已有”，
于是改值、删参数都推不进文件。

这一版：

* **订阅设置变化**：`activation` 加 `on-event:settings-changed`，`activate` 里订阅
  `EventKind::SettingsChanged`（API 1.4，`events` 能力）。宿主只在本插件的 schema 键变化时
  送达，不会因为别的设置空跑；设置变化时强制重扫，`mode`/`pruneStale` 这类文本看不出的
  变化也能生效。
* **让“改参数”真正落盘**：`run.toml` 顶部写一行 `# jvm-default-parameters: {…}`，记录上次
  应用的 VM/程序参数；下次合并先把这些「自己的旧值」替换成新值（或删掉已经不在设置里的），
  再按 append/override 规则合并。用户手动改过的值不匹配这条记录，仍然保留。没有这行记录的
  0.9.0 文件做一次迁移：插件生成的 `application:*` 表里，设置中配置的键按当前值接管一次，
  其它参数（用户自己加的 `-D`、程序参数）不动。
* **手动刷新入口**：`jvm-params.apply-run-files` 改名为「刷新启动配置」，可在命令面板
  （或 Run Anything）里执行，也可以绑定快捷键；它不依赖事件，插件刚更新没重启时也能用。
  设置页保持**单层**：IDE 0.1.63 只允许在设置子页上放动作按钮，而子页会让插件节点多出一层、
  且节点本身变成空白页，代价不值得，所以这个入口放在命令里。
* **没有任何后台定时器**：不引入轮询，也移除了 0.9.0 的 `on-schedule:60`。自动重建只依赖
  真实事件（启动、`files-changed`、`editor-focused`、`settings-changed`）；事件漏掉时用按钮。
* 测试：插件 crate **11 passed**（设置变化后 args 更新、缺失 `run.toml` 重建、项目层优先、
  清理过期配置等）；核心 crate **91 passed**（记录行、改值替换、用户值保留、删除参数等）。

## 0.9.0 — 自动自愈的派生缓存，多行设置框

针对「写进 `.openidea/run.toml` 的配置被清理/覆盖就失效」的问题，这一版把该文件明确降级为**派生缓存**：

* **自动重建**：`activation` 增加 `on-startup-finished`、`on-event:files-changed`、`on-event:editor-focused`。
  IDE 启动、`run.toml` 被删除或被改写（包括 IDE 自己的运行配置编辑器整表保存）、`pom.xml` /
  `build.gradle(.kts)` / 项目设置变化时，插件重新扫描并写入；重复执行零改动，写入前仍然做
  「非空文件不会被写成空」的保护。
* **工程句柄从事件路径反查**：后台激活没有窗口，`host::projects()` 在部分时机返回空，
  导致「删掉 run.toml / 改设置」都不会重建。现在订阅 `files-changed`、`editor-focused`、`scheduled`，
  用事件里的文件路径经 `host::project_of(path)` 拿到工程句柄，再加 `on-schedule:60` 兜底；
  每个事件只做一次廉价的 `run.toml` 检查，缺文件或缺少任一配置项才重新扫描。
* **判断过期要看全部参数**：之前只比较第一个 VM 参数，`-Xms512M` 相同而后面参数不同（全局 vs 项目）
  会被误判为最新；现在所有 VM/程序参数都必须出现在文件里，否则重建。
* **写完让 IDE 重新加载运行配置**：插件写 `run.toml` 时 IDE 前端不会自动发现（它只在文件系统事件或
  「运行配置已变化」事件后重读）。现在声明 `[[contributes.runConfigurations]]` 并在写入后调用
  `host::refresh_run_configurations`，IDE 会重列配置并通知前端，已打开的 Run 对话框/服务面板直接生效，
  不需要再进一次设置或重启工程。为此插件 API 提升到 **^1.24**（OpenIDEA 0.1.61+）。
* **修正设置项翻译**：`pruneStale` 的英文说明与 `locales/zh*.json` 的键差了一个词，界面上回退成了英文。
* **版本门槛**：`engines.openidea = "^1.24"`（需要 OpenIDEA 0.1.61+），低版本 IDE 会在安装时直接拒绝；
  运行时再检查一次 `Context.api_version`，用开发链接方式加载到旧 IDE 时给出警告并停止工作，避免
  「装上了但不管用」。
* **新增 `events` 必需能力**：只用来接收 `files-changed`，不订阅其它事件。
* **移除 `pinToProject`**：0.1.61 的 IDE 自己按项目保存插件设置；旧实现往 `.openidea/settings.toml`
  追加 `[plugins."…"]` 表，而 IDE 写的是内联 `plugins = { … }`，叠加后是非法 TOML（已用 tomllib 复现
  `Cannot declare … twice`）。这一版彻底不再写 `settings.toml`。
* **设置框支持多行**：`vmOptions` / `programArgs` 改为多行文本框，参数一行一个或写在一行都可以
  （拆分逻辑本来就按空白切分，含换行）。
* **参数按项目生效**：后台自动应用没有窗口，宿主的 `settings.get` 只会返回**全局**值，于是生成的
  `run.toml` 用的是全局参数。现在插件先读项目自己的 `.openidea/settings.toml`
  （`[plugins."<id>"]` 与 IDE 的内联 `plugins = { … }` 两种写法都支持），缺的键才回退到全局，
  所以在设置页里按项目填的参数会被真正用上。
* **0 条结果不再假装成功**：通知改为 Warning，并说明检测到多少模块/启动类；配置已经是最新时提示
  「本次没有改动」。
* 测试：SDK `MockHost` 上 4 个公开用例，含「运行中删除 `run.toml` 后自动重建」；核心 crate 82 passed。

## 0.8.0 — 修掉「宿主给的是绝对路径」导致的检测失效与误删配置

社区市场审阅（[l0ng-ai/openidea-plugins#529](https://github.com/l0ng-ai/openidea-plugins/pull/529)）指出的 P2：
`Project::find_files` 在 SDK v0.1.39 和 v0.1.58 上都返回**绝对路径**，而检测与 `Reader` 按项目相对路径
工作，于是任何真实 IDE 里的扫描都得不到应用。

* **路径统一归一化**：`find()` 把每个路径按 `project.root()` 转成 `/` 分隔的项目相对路径
  （`detect::relative_path`，Windows 盘符大小写/分隔符都兼容，项目外的绝对路径直接丢弃），检测、
  主类匹配、文件读取从此都用同一套路径。`/review-jvm/pom.xml` → `pom.xml`（根构建的模块名仍为空）。
* **清理只在扫描可信时执行**（`run_toml::prune_allowed`）：设置开着、没有任何读取失败/达到上限的
  `problem`、且确实检测到至少一个模块。一个构建文件都没读到的扫描更可能是失败，而不是“所有应用都被删了”，
  这种时候宁可留着旧配置。
* **不再可能写出空文件**：如果一次改写会让 `run.toml` 变空而原文件非空，直接报错而不写——已安装用户的
  启动配置不会因为一次失败的扫描被清空。
* 报告里会说清楚这次为什么没清理（`skipped_prune`，中英双语）。
* 测试补齐：绝对路径检测、`Files::relative_to`、`prune_allowed`，以及在 SDK `MockHost` 上用**绝对路径**
  跑的两个公开命令（preview / apply）和「扫描失败不删除已有配置」的用例。核心 crate **82 passed**。

## 0.7.0 — 只改需要改的那一行，并清掉已不存在应用的配置

延续 0.6.0 的收缩，处理审查报告里剩下的两项（P2-3 僵尸配置、P2-6 表内重排/丢注释）：

* **最小 diff**：合并一条已有配置时改为**就地改行**——只替换 `id`/`name`/`kind`/`module`/`command`/
  `debug-adapter`/`args` 这几行里值有变化的，表内其它行（`env`、`working-directory`、手写注释、
  空行、键的顺序）原样保留。行尾的行内注释也会跟着保留。以前是整表重建，一次 Apply 的 diff 是整张表。
* **清理僵尸配置**：新增 `jvmParams.pruneStale`（默认开）。模块改名/删除后，之前写下的
  `application:*` 配置会被删除，避免运行对话框里留着点开即失败的条目。判定条件很窄
  （`application:` 前缀 + 插件写入的 `kind`/`command`/`debug-adapter` + `args` 含 `-cp`/`${classpath}`），
  用户自己写的配置不动；删了哪些 id 会写进报告。
* **CRLF 文件保持 CRLF**：`run.toml` 读入时统一按 LF 处理、写回时还原文件本身的换行风格，
  第二次执行字节相等（以前 CRLF 文件会被混进 LF 行）。
* **表头/前导注释保留原位**：文件开头的注释属于第一张表，不再被挪动或加空行。
* 打包脚本增加一致性检查：`locales/zh-CN.json` 必须与 `zh.json` 完全一致，防止两份翻译漂移。
* 真实工程复核（water-server）：`changed=0`、`pruned=0`、字节数与 0.6.0 写出的完全一致 —— 清理逻辑
  没有误伤。核心 crate **78 passed**，clippy 0 warning，wasm 320,319 字节。

## 0.6.0 — 砍掉 Spring 耦合与 IntelliJ/VS Code 补丁，只留「JVM 参数 + 程序参数」

按实际需求收缩：插件只做一件事——把 JVM 参数和程序参数加到 IDE 列出的每个启动配置上。

* **移除 `springProfiles` 设置**：需要改 profile 就写进 VM options
  （`-Dspring.profiles.active=dev`）或程序参数（`--spring.profiles.active=dev`），插件不再认识
  Spring 概念，对任意 JVM 项目通用。
* **删除 IntelliJ / VS Code 配置文件补丁**（`patch.rs`、`jetbrains.rs`、`vscode.rs`、`jsonc.rs`，
  约 1,227 行）：本插件服务的是 OpenIDEA 自己的运行对话框，改 `.idea/workspace.xml`、
  `*.run.xml`、`.vscode/launch.json` 既不是运行树的数据源，又会重排/丢注释甚至写坏文件
  （旧实现里还有「插入 VM option 后按过期偏移写 PROGRAM_PARAMETERS」的损坏性缺陷）。
* **删除未使用的 `plan.rs` 与 `provider.rs`**（约 790 行）：`plan` 只被旧 Preview 和永不编译的
  API 1.4 provider 使用；`api14` feature 一并去掉，Cargo.toml 只剩一个 SDK 依赖。
* **检测逻辑重写为宿主的等价实现**：`detect.rs` 只判定「哪些目录是模块、模块是否应用 Spring Boot 插件」
  （`spring-boot-maven-plugin` 且非 `packaging=pom`，或 Gradle 插件 id 且非 `apply false`），
  `springboot.rs` 逐条对齐宿主 `spring_boot_classes`/`spring_boot_class`：最浅包优先、每模块 400 个
  源文件、Kotlin `fun main` 需要 `@SpringBootApplication`。修掉了旧实现的两类偏差：
  依赖里出现 `spring-boot-starter` 就当成应用（会给宿主不列的模块写孤儿配置）、
  Kotlin 顶层 `fun main` 不要求注解（会把 CLI 入口当成应用）。
* **设置项收敛到 5 个**（`enabled` / `vmOptions` / `programArgs` / `mode` / `pinToProject`），
  删掉 11 个「代码里读、界面里改不到」的旧键（`javaExecutable`、`provider.*`、`platform`、
  `jarSearchDirs`…），并加测试断言「读的键必须都在 schema 里」。
* **固定到本项目只写数据键**：`enabled` / `pinToProject` 不再写进项目层，避免「全局关掉也关不掉本工程」
  的自我锁定。
* **写入更安全**：`run_toml::upsert` 改为可失败——遇到跨行 `args` 数组、重复 id、无法识别的表头时
  拒绝写入并报错，不再把用户文件写成非法 TOML；`settings.toml` 的表头匹配容忍空格/单引号/行尾注释，
  CRLF 文件读入时统一行尾（旧实现每写一次会多一个 `\r`）。
* **Preview 与 Apply 一致**：两个命令共用一次扫描，Preview 直接列出 `run_toml::entries()` 的真实结果
  （旧 Preview 打印的是 0.1 时代的 provider/策略清单），且不再重复扫描构建文件。
* **错误与截断可见**：`find_files` 的错误、达到上限的 glob 都会出现在报告里（旧实现静默吞掉，
  「没检测到」和「读失败」无法区分）；部分失败改为 Warning 通知。
* **本地化收口**：错误串、预览正文、通知标题都走 `src/text.rs`，中文 IDE 下不再中英混排。
* 体量：核心 crate 由 4,560 行降到 **2,304 行**，wasm 由 381,007 字节降到 **313,365 字节**；
  `crates/jvm-params-core` 单测 **73 passed**（随删除的旧功能减少，覆盖面集中到现有 7 个模块）。

### 升级注意

- `.openidea/run.toml` 里由 0.5.0 写过的配置**继续有效**，只是不再写 `--spring.profiles.active=`
  （如果你原来用它，改成 VM options 里的 `-Dspring.profiles.active=…`）。
- `.idea/workspace.xml`、`*.run.xml`、`.vscode/launch.json` 不再被修改。
- `.openidea/settings.toml` 里旧版本写入的 `"jvmParams.springProfiles"`、`"jvmParams.enabled"`、
  `"jvmParams.pinToProject"` 会自动消失（下次 Apply 重写该表），无需手工清理。

## 0.5.0 — 中英双语 + 默认锁定到本项目

* **界面文字支持多语言（默认中文 + 英文）**：按宿主文档 §Translations 的机制，包里新增
  `locales/<语言>.json`（英文原文 → 译文），提供 `zh.json`、`zh-CN.json`；`plugin.toml` 与
  `settings.schema.json` 的标题/说明改回英文原文作为翻译键。命令标题、设置页标题、设置项
  标题与说明随 IDE 语言切换。打包脚本顺带把 `locales/` 打进 zip。
* **运行时文字也分中英**：新增 `src/text.rs`，按 `host::locale()`（`zh*` → 中文）生成提示与
  报告，覆盖“已写入 N 条配置”“已改写 xxx.xml”“未能写入”等句子。
* **默认固定到本项目**：插件设置页在 IDE 里**只能以 Global 打开**（`SettingsDialog.tsx`：
  `defaultScope` 只对内置页面生效，插件页拿不到），在设置页里填的值默认是全局的，容易误改所有工程。
  现在执行命令时会把生效值写进 `<项目>/.openidea/settings.toml` 的
  `[plugins."muyiluop.jvm-default-parameters"]` 表（宿主的插件设置读取路径
  `crates/ide-host/src/plugins/api.rs::plugin_settings` 优先取项目层），之后改全局值不再影响本项目。
  新增设置 `jvmParams.pinToProject`（默认 `true`）可关掉。
* 新增 `crates/jvm-params-core/src/project_settings.rs`：只在 TOML 里重写插件自己那张表，
  别的表/注释原样保留，CRLF 感知，幂等，带 8 个单元测试。
* `crates/jvm-params-core` 单元测试 **99 passed**；wasm 组件 381,007 字节（SDK `tag = "v0.1.39"`，API 1.3）。

## 0.4.0 — 参数终于真的到了「自动识别出来的启动配置」上

0.3.0 改的是 `.idea/workspace.xml`，但那不是 IDE 左侧运行树的数据源：那些 Spring Boot 条目是
`crates/ide-run/src/detect.rs` 每次列目录时**现生成**的（`java -cp ${classpath} <MainClass>`，
不带任何 VM 参数），`workspace.xml` 只被「导入 IntelliJ 配置」时读一次。所以 0.3.0 对用户看到的
条目无效。

* **改为写 `.openidea/run.toml`**：宿主 `crates/ide-host/src/ops/run.rs::detected_and_saved` 用
  「保存的 id 存在就丢掉检测到的那个」的规则合并，因此写入同 id 的配置即覆盖生成项、参数生效。
  配置形态与 IDE 自己的 JetBrains 导入器一致：
  `java <VM 参数> -cp ${classpath} <主类> [--spring.profiles.active=…] <程序参数>`，
  `${classpath}` 由前端 `resolveJvmApplication` 在启动前解析。
* 新增 `crates/jvm-params-core/src/springboot.rs`：按宿主的规则扫描 Spring Boot 应用
  （`src/main/{java,kotlin}`、pom 含 `spring-boot-maven-plugin` 且非 `<packaging>pom</packaging>`、
  或 gradle 引了 `org.springframework.boot` 插件；按包深度 BFS 取最浅层带 `main` 的类），
  生成与 IDE 完全一致的 id `application:<模块目录>:<主类>`。
* 新增 `crates/jvm-params-core/src/run_toml.rs`：增量写入 —— 保留你手写的表、保留配置自带的
  `env` / `cwd` / `before-launch` 等字段，只合并命令行；append / override 两种合并语义、幂等。
* 用真实工程（`D:\workspace\water\water-server`，Maven 多模块，29 个 Spring Boot 模块）验证：
  检测到 **18 个应用**，与 IDE 运行树同名同 id，写入 18 条配置、第二次 0 改动。
* 命令仍是两个：`JVM Parameters: Apply to All Launch Configurations`（写 run.toml + 补丁配置文件）
  和 `JVM Parameters: Preview`（只报告）。能力不变：`project.read` 必需、`project.write` 可选。
* `crates/jvm-params-core` 单元测试 91 passed；wasm 组件 368,521 字节（SDK `tag = "v0.1.39"`，API 1.3）。`upsert` 的幂等性在真实 18 条配置上实测修好（表间空行的归属问题曾让第二次写入误报 `changed=17`），并补了回归测试。
* 顺带确认 `find_files` 的实现（`globset` + `literal_separator(true)`），凡是 `**/pom.xml`
  `**/src/main/java/**/*.java` 这类通配都实测匹配（含根目录文件）。

## 0.3.0 — 简化：一条命令、一次配置、全项目生效

针对反馈「插件做得复杂了，需求就是给自动识别出来的启动服务统一加 JVM/程序参数」重做：

* **能改到 IDE 自己识别的配置了**。这些配置存在 `.idea/workspace.xml` 里，而 `.idea/` 通常在
  `.gitignore` 中，`find_files` 会跳过它——0.2.0 因此报告"没有可改的文件"。现在按**字面路径**
  读写 `workspace.xml`（宿主的 `read_file`/`write_file` 只在根目录内限制，不受 gitignore 影响）。
  用真实的 52 KB `workspace.xml`（20 个 Spring Boot 配置）验证：一次写入 19 个配置，第二次 0 改动。
* **插件瘦身**：命令只留两个——`JVM Parameters: Apply to All Launch Configurations`（主功能）和
  `JVM Parameters: Preview`。删掉 `jvm-params.run`（终端里另起一套启动）、所有 `process:*` 能力和
  `Launch` / `Run dialog` 两组设置项，能力只剩 `project.read`（必需）+ `project.write`（可选）。
* 设置项收敛为 5 个：`enabled` / `vmOptions` / `programArgs` / `springProfiles` / `mode`。
* 写入后提示 `File › Reload Project`，因为 IDE 运行时会把 `workspace.xml` 留在内存里。
* 插入的 `<option>` 自动对齐原文件的缩进与换行（CRLF/LF），补丁保持幂等。
* 打包：`release/muyiluop.jvm-default-parameters-0.3.0.zip`（wasm 组件 296,290 字节，SDK `tag = "v0.1.39"`，API 1.3）。

## 0.2.0

改为 **plugin API 1.3**（当前已发布的 IDE v0.1.39 报告的就是 1.3.0），因此可以真正安装加载。
0.1.0 用了只在 `main` 上存在的 API 1.4，安装时被 IDE 拒绝（
`engines.openidea "^1.4" does not match this IDE's plugin API 1.3.0`）。

* 新增命令 `jvm-params.run`：按启动计划（`bootJar` / `springBootMaven` / `springBootGradle`）在 IDE 终端里
  直接启动，命令行就是最终 argv，不经过 shell，不需要先改任何文件。
* `jvm-params.apply-run-files` 保留为主功能（相当于 JVM Default Options）：写回 `.run/*.run.xml`、
  `.idea/runConfigurations/*.xml`、`.vscode/launch.json`。
* `jvm-params.preview` 改为返回文本（API 1.3 没有输出面板写入接口），并附一条通知。
* 能力调整：`required = ["project.read"]`，其余（`project.write` 与各 `process:*`）改为**可选能力**，
  用到时 IDE 才提示批准。
* `runConfigurations` 提供者移入 `src/provider.rs`，由 cargo feature `api14` 控制；
  IDE 与 SDK 升到 API 1.4 后一个 feature 就能打开。
* 打包：`release/muyiluop.jvm-default-parameters-0.2.0.zip`（124,816 字节，wasm 组件 300,385 字节，
  用 SDK `tag = "v0.1.39"` 构建）。
* 插件 id 用作者自己的命名空间：`muyiluop.jvm-default-parameters`（`l0ng` 是 IDE 作者的手柄/包名，与本插件无关）。

## 0.1.0

首个版本（**不可用**，见 0.2.0 的说明）。

* 动态运行配置提供者（`contributes.runConfigurations`，API 1.4）：为 Maven / Gradle 项目生成
  `bootJar`、`springBootMaven`、`springBootGradle` 三种启动方式，注入设置里的 JVM 参数与程序参数。
* 命令 `jvm-params.preview`：预览解析后的参数、策略与完整命令行。
* 命令 `jvm-params.apply-run-files`：把参数就地补写到 `.run/*.run.xml`、
  `.idea/runConfigurations/*.xml`、`.vscode/launch.json`（`append` 只补缺失项，`override` 原位替换）。
* 设置面板：`jvmParams.*` 扁平键，含合并模式、JVM/程序参数、`--spring.profiles.active`、
  Java 可执行文件、jar 搜索目录、提供者开关与数量上限。
* Maven 多模块支持：模块级 `pom.xml` 逐一生成配置，`-pl <模块> -am` 精准构建。
* 打包：`scripts/package.ps1` / `package.sh` 产出运行时布局的 zip。
