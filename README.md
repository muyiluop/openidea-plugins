# openidea-plugins

我写的 [OpenIDEA](https://github.com/l0ng-ai/openidea) 插件集合。**一个插件一个目录**（`plugins/<目录名>/`），
各自独立构建、签名、发版，互不影响。

| 插件 | 作用 | 版本 | 安装 |
| --- | --- | --- | --- |
| [jvm-default-parameters](plugins/jvm-default-parameters/) | 给 IDE 列出的 JVM 启动配置统一追加 JVM 参数和程序参数：写进项目 `.openidea/run.toml`，直接覆盖自动识别出来的启动项，不用一个个手改；不绑定 Spring（profile 等写进参数即可），界面中英双语，参数默认锁定到本项目、只改需要改的那一行、自动清理已删除模块的旧配置 | 0.7.0 | [插件市场索引](#安装) · [.oiplugin](release/muyiluop.jvm-default-parameters-0.7.0.oiplugin) · [zip](release/muyiluop.jvm-default-parameters-0.7.0.zip) |

## 安装

**方式一：插件市场索引（推荐，能收到更新）**

`设置 › 插件` → 齿轮菜单 → **插件仓库…** → 「插件市场索引 URL：」填本仓库的自建市场索引：

```text
https://raw.githubusercontent.com/muyiluop/openidea-plugins/refs/heads/main/market/index.json
```

之后在 **插件市场** 标签页里安装，有新版本会提示更新。留空恢复默认官方市场。见 [docs/publishing.md](docs/publishing.md)。

**方式二：插件包文件**

1. 下载 `release/<插件 id>-<版本>.oiplugin`。
2. `设置 › 插件` → 齿轮菜单 → **从插件包文件安装…**（已签名，对话框会显示发布者 `muyiluop`）。
3. 按提示允许插件声明的能力。

**方式三：解压 zip**

1. 下载 `release/<插件 id>-<版本>.zip`。
2. 解压到 OpenIDEA 的插件目录，得到一个以插件 id 命名的文件夹：

   ```text
   Windows: %APPDATA%\ai.l0ng.openidea\plugins\
   macOS:   ~/Library/Application Support/ai.l0ng.openidea/plugins/
   Linux:   ~/.local/share/ai.l0ng.openidea/plugins/
   ```

3. IDE 里 `Settings › Plugins` 点 **Reload**，按提示允许插件声明的能力。

## 仓库结构

```text
plugins/<目录>/           一个子目录一个插件：plugin.toml、settings.schema.json、src/、crates/*-core/
release/                  各插件当前版本的 .oiplugin（签名包）与 .zip（解压即用），提交进仓库
market/                   自建插件市场：index.json + 插件包，静态托管即可（见 docs/publishing.md）
publish/registry/         上架官方社区市场（l0ng-ai/openidea-plugins）要提交的 publishers/ plugins/ 文件
scripts/                  package.ps1 / package.sh / publish.sh，对任意插件目录通用
docs/                     发布与分发说明、审查报告、宿主 API 笔记（docs/research/）
LICENSE                   MIT
```

每个插件目录里都有自己的 `Cargo.toml`（带一个空的 `[workspace]` 表把它和上层隔开）和
`crates/*-core`（不依赖 SDK、可以离线 `cargo test` 的核心逻辑）。**仓库根目录故意不放 `Cargo.toml`**，
否则几个插件会被并进同一个 workspace 而互相牵连。

提交历史整理成一个快照；每个版本改了什么，见各插件目录下的 `CHANGELOG.md`。

## 构建 & 打包

```powershell
pwsh -File scripts/package.ps1 -Plugin jvm-default-parameters   # 测试 → 构建 wasm → 打包 zip
pwsh -File scripts/package.ps1 -UseExistingWasm                 # 已有 dist/plugin.wasm 时只重打包
```

只有一个插件时 `-Plugin` 可以省略。POSIX 下等价的是 `./scripts/package.sh jvm-default-parameters`。

产物有两份：`plugins/<目录>/dist/<id>-<version>.zip`（构建产物，忽略提交）和
`release/<id>-<version>.zip`（提交进仓库，方便从 GitHub 直接下载）。

## 发版（签名 + 市场索引）

```powershell
wsl -e bash scripts/publish.sh jvm-default-parameters /mnt/c/Users/attach/.openidea/keys/muyiluop.key
```

依次做：`check` → `pack` 出签名包 `release/<id>-<version>.oiplugin` → 重新生成 `market/index.json` →
打印 SHA-256（填进 `publish/registry/plugins/<id>.toml`）。发布者私钥放在仓库外
（`%USERPROFILE%\.openidea\keys\muyiluop.key`），**不要提交**。两种分发方式（自建市场 / 上架社区市场）
的完整说明见 [docs/publishing.md](docs/publishing.md)。

多插件时 tag 按插件命名（`jvm-default-parameters-v0.7.0`），避免两个插件的 `v*` 撞车；一个仓库放多个插件
是社区市场的常态做法，插件 id 与仓库无关，以后真要拆仓库也不影响已安装用户。

## 新增一个插件

```powershell
mkdir plugins/my-plugin
cd plugins/my-plugin
openidea-plugin new          # 生成模板，或者手写 plugin.toml + Cargo.toml
```

要点：

* `plugin.toml` 的 `id` 用「作者名.插件名」命名空间（例如 `muyiluop.my-plugin`），这个 id 会被
  宿主写进 `plugin:<id>:<local>` 的运行配置 id 和设置存储里，改了会破坏用户已有的配置。
* `Cargo.toml` 里保留空的 `[workspace]` 表，`crate-type = ["cdylib", "rlib"]`。
* SDK 依赖写 `openidea-plugin = { git = "https://github.com/l0ng-ai/openidea", tag = "vX.Y.Z" }`，
  tag 要选和 IDE 插件 API 对得上的版本（插件 API 1.3 对应 `v0.1.39`）。
* 能脱离 SDK 的逻辑放进 `crates/<name>-core`，这样 `cargo test --offline` 就能跑。
* 加进 `market/` 与 `publish/registry/` 之后再跑一次 `scripts/publish.sh`，市场里就会多出这个插件。

## 为什么每个插件自己一个 workspace

OpenIDEA 的插件 crate 依赖 `openidea-plugin`（git 依赖 + `wasm32-wasip2` 目标），官方仓库也是
`sdk/`、`plugins/` 各自独立成 workspace。放在一个 `[workspace]` 里会共享 `Cargo.lock`、
feature 解析和 target 目录，插件之间会互相拖累；分开之后每个目录都能单独 `check`、单独发版。
