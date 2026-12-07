# 发布与分发

三种把插件交到别人手上的办法，从轻到重：

| 方式 | 用户怎么拿到 | 谁审核 | 适合 |
| --- | --- | --- | --- |
| 发 zip（现在就在用） | 解压到插件目录 / 设置 › 插件 › **从插件包文件安装…** | 无 | 自己、少数同事 |
| **自建插件市场** | 设置 › 插件 › 齿轮 › **插件仓库…** 填索引 URL，之后在市场里点安装、点更新 | 无（只验证你自己签的名） | 团队内部、不想等审核 |
| **社区市场**（[l0ng-ai/openidea-plugins](https://github.com/l0ng-ai/openidea-plugins) PR） | 默认的 **插件市场** 标签页，所有人可见、可搜、有分类 | 维护者人工看源码 + CI 校验 | 给所有人用 |

两条正式路子都要同一个东西：**用发布者密钥签名的 `.oiplugin` 包**。区别只在于「谁把你的包和公钥写进索引」。

---

## 0. 一次性准备

### 发布者密钥

发布者 id 拥有 `id` 前缀：`muyiluop` 只能签 `muyiluop.*`。本插件 id 是 `muyiluop.jvm-default-parameters`，所以发布者就是 `muyiluop`。

```sh
openidea-plugin keygen ~/.openidea/keys/muyiluop.key   # 只做一次，已生成
```

* 私钥位置：**`C:\Users\attach\.openidea\keys\muyiluop.key`**（刻意放在仓库外，别提交、别外发；拿到它的人能以你的名义发版）。
* 公钥：写在 [`publish/registry/publishers/muyiluop.toml`](../publish/registry/publishers/muyiluop.toml) 里，44 字符 base64，与 `market/index.json` 里注册的一致。
* 丢了私钥也能继续：生成新密钥 → 用旧密钥给新密钥**背书**（`openidea-plugin endorse`），用户更新时不会被要求确认签名者变更。旧密钥完全丢失就只能让索引吊销它。

### 命令行工具

每个 release 只附 Linux x64 二进制；Windows 上先装进 WSL（本机已装好，`openidea-plugin --version` → `0.1.58 (plugin API 1.21.0)`）：

```powershell
wsl -e bash -lc "curl -fL -o /tmp/oip.gz https://github.com/l0ng-ai/openidea/releases/download/v0.1.58/openidea-plugin-linux-x86_64.gz && gunzip -f /tmp/oip.gz && sudo install -m 755 /tmp/oip /usr/local/bin/openidea-plugin"
```

或者 `cargo install --locked --git https://github.com/l0ng-ai/openidea --tag v0.1.58 ide-host --bin openidea-plugin`（要编译整个 ide-host，慢）。

---

## 1. 每次发版：签名打包

```powershell
wsl -e bash scripts/publish.sh
```

脚本做的事（也可以手动一步步跑）：

```sh
cd plugins/jvm-default-parameters
openidea-plugin check .                      # 按安装时的规则校验清单 + 组件
openidea-plugin pack . \
  --key ~/.openidea/keys/muyiluop.key \
  --publisher muyiluop \
  --out ../../release/muyiluop.jvm-default-parameters-0.7.0.oiplugin
cd ../../market && cp ../release/*.oiplugin .
openidea-plugin index market/ --publisher muyiluop --name muyiluop \
  --key ~/.openidea/keys/muyiluop.key
sha256sum market/muyiluop.jvm-default-parameters-0.7.0.oiplugin
```

产物：

* `release/<id>-<version>.oiplugin` —— 签名包（zip，多一个 `SIGNATURE.json`），提交进仓库。
* `market/index.json` —— 自建市场的索引，提交进仓库。
* 一行 SHA-256 —— 提交社区市场 PR 时要用。

`pack` 会拒绝 id 前缀与 `--publisher` 不符的插件，也会在 `check` 失败时停下；签名覆盖「插件 id + 版本 + 包内容摘要（BLAKE3）」，签名后改任何文件都会失效。

---

## 2. 方案 A：自建插件市场（推荐先做）

市场是**纯静态**的：一个 `index.json` + 旁边的插件包，不需要服务端。

### 托管

`market/` 已经在仓库里，任选一种访问方式：

| 托管 | 索引 URL |
| --- | --- |
| 仓库原始文件（零配置，5 分钟 CDN 缓存） | `https://raw.githubusercontent.com/muyiluop/openidea-plugins/refs/heads/main/market/index.json` |
| GitHub Pages（`main` 分支 `/market` 作为站点根，需在仓库设置里开一次） | `https://muyiluop.github.io/openidea-plugins/index.json` |
| 自己的静态服务器 / 对象存储 | `https://…/index.json` |

索引里的 `download` 是**相对路径**，所以整个目录搬到哪都还能用。

### 让 IDE 用上

**设置 › 插件** → 齿轮菜单 → **插件仓库…** → 「插件市场索引 URL：」填上面的地址 → 之后 **插件市场** 标签页列出的就是你的索引。留空恢复默认。

注意：

* IDE **只读一个索引**。想同时看到官方插件，就把官方索引合并进来：

  ```sh
  openidea-plugin merge market/index.json \
    https://github.com/l0ng-ai/openidea/releases/latest/download/plugins-index.json --keep muyiluop
  ```

  这个命令用官方索引的发布者替换掉你索引里除 `muyiluop` 之外的所有条目，并把下载地址改成绝对 URL。
* `openidea.*` 的官方插件由 release 内置的官方公钥校验，不看你索引里写了什么，合并不会破坏它们。
* 索引地址也可以填**本地文件夹路径**（`…\market`），拿来做离线演示。
* 以后换域名/换主机：在旧索引里加 `"moved": "<新地址>"`，已发布的 IDE 会自己跟过去。

### 用户侧效果

市场里点安装 → 下载包 → 用索引里的摘要（BLAKE3）和发布者公钥校验 → 弹授权对话框（显示「已签名，发布者 muyiluop」）。你发新版本后，用户当天就能收到「有更新」的提示，可以**全部更新**；只要签名密钥没换，更新不需要重新确认。

---

## 3. 方案 B：上架社区市场

前提条件（登记仓库的规则，见[审核规则与安全](https://openidea.sh/zh/plugins/publishing/policy)）：

* 公开的源码仓库 + 开源许可证（本仓库 MIT ✔）
* 包必须由该源码构建；不能有混淆/压缩过的非源码代码
* README 说明插件做什么，以及**为什么需要每一项网络/进程类高风险能力**（本插件只有 `project.read` + 可选 `project.write`，[README](../plugins/jvm-default-parameters/README.md) 的「能力」一节已写明 ✔）
* 包由发布者密钥签名（已在做）

### 步骤

1. 在 GitHub 上给这个版本建一个 release（tag 用 `jvm-default-parameters-v0.7.0`），把 `release/muyiluop.jvm-default-parameters-0.7.0.oiplugin` 作为附件上传；记下它的 SHA-256。

   > 仓库里已经有这个 release 和附件，登记文件里的 `package` 就指向它：附件不会被覆盖，下载次数也会显示在市场上。想省掉 release，用 `raw.githubusercontent.com` 的固定地址也可以，SHA-256 一样能锁住内容。

2. fork [l0ng-ai/openidea-plugins](https://github.com/l0ng-ai/openidea-plugins)，把两个文件放进去（内容已备好，在 [`publish/registry/`](../publish/registry/)）：

   * `publishers/muyiluop.toml`（首次上架才需要）
   * `plugins/muyiluop.jvm-default-parameters.toml`

   ```toml
   # publishers/muyiluop.toml
   name = "muyiluop"
   owners = ["muyiluop"]
   keys = ["<公钥>"]
   revoked-keys = []

   # plugins/muyiluop.jvm-default-parameters.toml
   repository = "https://github.com/muyiluop/openidea-plugins/tree/main/plugins/jvm-default-parameters"
   suggest = ["pom.xml", "build.gradle", "build.gradle.kts"]   # 「建议为本项目安装」出现于这些文件存在的工程

   [[versions]]
   version = "0.7.0"
   package = "https://github.com/muyiluop/openidea-plugins/releases/download/jvm-default-parameters-v0.7.0/muyiluop.jvm-default-parameters-0.7.0.oiplugin"
   sha256 = "运行 scripts/publish.sh 打印的 SHA-256"
   ```

3. 开 PR。CI 会：下载包 → 校验 SHA-256 → 用**最新 release** 跑 `openidea-plugin check` → 用公钥验签 → 发布它自己的 `index.json`。
4. OpenIDEA 的 `plugins-index.yml` 工作流在**一小时内**把社区索引合并进 release 的 `plugins-index.json`；IDE 每天拉一次（也可以 设置 › 插件 齿轮菜单 → **重新扫描插件** 立刻拉）。
5. 维护者人工看源码和申请的能力（首次上架、新插件）。之后**发新版本**就是再开一个 PR，加一张 `[[versions]]` 表。

### 规矩

* **保留旧版本的 `[[versions]]`**：每张表都记录了它需要的插件 API（`engines.openidea` 收窄到组件实际构建的 API）。旧 IDE 会装它能加载的最新版本；索引对每种 API 要求只保留最新的一条，所以某一版确定没人要了可以删。
* 删掉整个插件文件 = 下架（已安装的副本继续可用）。
* 新 release 下 check 失败会开 issue，30 天内没有修复版本就下架。
* 换签名密钥：先把新公钥加进 `keys`（旧的不删），再用旧密钥背书：

  ```sh
  openidea-plugin endorse "<新公钥>" --key ~/.openidea/keys/muyiluop.key --publisher muyiluop
  ```

  把打印出的背书填进 `[endorsements]`。
* 吊销（版本或密钥）由维护者做，owner 开 issue 申请。

---

## 4. 以后加插件：一个仓库还是多个仓库

插件 id 是 `<发布者>.<名字>`，发布者绑的是**你**（一把 Ed25519 公钥），不是仓库。所以一个仓库里放多少个插件都合法，登记时每个插件一个文件，`repository` 各指各的。

社区登记仓库的现状（340 个社区插件、123 个发布者）：41 个发布者有不止一个插件，其中 **22 个把两个以上插件放在同一个仓库**，最多的一个仓库（`aritti`）有 135 个插件，`repository` 甚至指到 `…/openidea-plugins/tree/main/plugins/ddev` 这种子目录。**monorepo 是主流做法，不是将就。**

留在同一个仓库要守三条约定（本仓库已就绪）：

1. **tag 按插件命名**：`jvm-default-parameters-v0.7.0`，别用裸 `v0.7.0`——两个插件各发各的版时 `v*` 会撞车。
2. **脚本按目录跑**：`package.ps1 -Plugin <目录>`、`publish.sh <目录>` 都不认识具体插件，多插件时循环即可：

   ```sh
   for d in plugins/*/; do [ -f "$d/plugin.toml" ] && bash scripts/publish.sh "$(basename "$d")" "$HOME/.openidea/keys/muyiluop.key"; done
   ```

3. **`release/` 只留各插件的当前版本**：一个 `.oiplugin` 约 130 KB，别把每个历史版本都提交进 git；历史版本挂 GitHub Releases。

什么时候值得拆成独立仓库？等某个插件**开始被独立维护**：自己的 issue 列表、外部贡献者、独立发版节奏、需要仓库级权限或下载量统计。拆的成本很低——`git subtree split -P plugins/jvm-default-parameters -b split` 保留提交历史；插件 id 不变，已安装用户完全无感，登记仓库里只是把 `repository` 改一下（包没变，SHA-256 不用动）。

反过来，过早拆开的代价是立即出现的：构建脚本、`docs/research/` 的 API 笔记、LICENSE、发版流程、市场索引各来一份，改一次 API 要跑 N 个仓库。

## 5. 速查

```sh
openidea-plugin check <插件目录>            # 校验清单/组件（安装时同一套规则）
openidea-plugin check <包.oiplugin>          # 校验已签名的包
openidea-plugin pack . --key K --publisher P # 签名打包
openidea-plugin index DIR --publisher P --name N --key K [--download-base URL] [--previous-key OLD]
openidea-plugin merge A.json B.json --keep P # 把别的索引并进来
openidea-plugin keygen F                     # 新建密钥（不覆盖已有文件）
openidea-plugin endorse "<新公钥>" --key 旧密钥 --publisher P
openidea-plugin link / links / unlink        # 开发期把目录链进 IDE
openidea-plugin new / build                  # 模板与构建
```

## 6. 本仓库的约定

| 路径 | 内容 | 提交 |
| --- | --- | --- |
| `plugins/<目录>/` | 插件源码，一个子目录一个插件 | ✔ |
| `release/*.zip` | 解压即用的插件目录（给不用市场的人） | ✔ |
| `release/*.oiplugin` | 签名包（自建市场 + 社区市场 PR 用它） | ✔ |
| `market/index.json`、`market/*.oiplugin` | 自建市场索引与包 | ✔ |
| `publish/registry/` | 社区市场 PR 要提交的两个文件，改版本时同步 | ✔ |
| `docs/` | 发布说明、审查报告、宿主 API 笔记 | ✔ |
| `.openidea/keys/*.key`（仓库外） | 发布者私钥 | **绝不** |
