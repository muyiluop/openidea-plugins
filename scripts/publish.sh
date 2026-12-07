#!/usr/bin/env bash
# 签名打包 + 重新生成自建市场索引。
#
#   scripts/publish.sh [插件目录] [私钥路径]
#
# 默认：jvm-default-parameters（plugins/ 下的目录名）+ ~/.openidea/keys/muyiluop.key
# Windows 上需要 WSL（openidea-plugin 只在 Linux 二进制里发布）：
#   wsl -e bash scripts/publish.sh
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
plugin=${1:-jvm-default-parameters}
keyfile=${2:-$HOME/.openidea/keys/muyiluop.key}

plugin_dir="$root/plugins/$plugin"
manifest="$plugin_dir/plugin.toml"
[[ -f $manifest ]] || { echo "找不到 $manifest" >&2; exit 1; }
[[ -f $keyfile ]] || { echo "找不到发布者密钥 $keyfile" >&2; exit 1; }

toml_value() { sed -n "s/^$1 *= *\"\\(.*\\)\"/\\1/p" "$manifest" | head -n1; }

id=$(toml_value id)
version=$(toml_value version)
publisher=${id%%.*}
package="$id-$version.oiplugin"

[[ -n $id && -n $version ]] || { echo "plugin.toml 里读不到 id / version" >&2; exit 1; }
[[ $publisher != "$id" ]] || { echo "插件 id 必须是 <发布者>.<名字>，当前是 $id" >&2; exit 1; }
[[ $publisher == "$(basename "$keyfile" .key)" ]] || echo "提示：密钥文件名 $(basename "$keyfile") 与发布者 $publisher 不同，确认一下没拿错密钥"

echo "==> check $id $version"
(cd "$plugin_dir" && openidea-plugin check .)

echo "==> pack（签名：$publisher）"
mkdir -p "$root/release"
(cd "$plugin_dir" && openidea-plugin pack . --key "$keyfile" --publisher "$publisher" \
    --out "$root/release/$package")

echo "==> 自建市场索引"
mkdir -p "$root/market"
cp -f "$root/release/$package" "$root/market/"
(cd "$root" && openidea-plugin index market/ --publisher "$publisher" --name "$publisher" --key "$keyfile")

echo "==> SHA-256（写进 publish/registry/plugins/$id.toml 的 sha256）"
(cd "$root/market" && sha256sum "$package")

cat <<EOF

下一步：
  1. 提交 release/$package 和 market/index.json
  2. 自建市场 URL：https://raw.githubusercontent.com/<owner>/<repo>/refs/heads/main/market/index.json
  3. 上架社区市场：更新 publish/registry/plugins/$id.toml 里的 version / package / sha256，然后给
     https://github.com/l0ng-ai/openidea-plugins 开 PR
EOF
