#!/data/data/com.termux/files/usr/bin/bash
# 把工作区的 page/ 同步到 magpie 插件部署点。
# 用法： bash scripts/sync-page.sh            （默认部署点）
#        bash scripts/sync-page.sh /path/page  （自定义）
set -u
SRC="$(cd "$(dirname "$0")/.." && pwd)/page"
DST="${1:-/data/data/com.termux/files/home/poxian-local/page}"
if [ ! -d "$DST" ]; then
  echo "目标目录不存在：$DST" >&2
  echo "找不到部署点时：把 $SRC 整个目录拷到插件目录下同名 page/ 即可" >&2
  exit 2
fi
for f in index.html skin.css app.js health.js keys.js versions.js agents.js icon.svg; do
  cp -f "$SRC/$f" "$DST/$f" || exit 1
done
chmod 644 "$DST"/* 
echo "已同步 $(ls "$DST" | wc -l) 个文件 → $DST"
for f in index.html skin.css; do
  a=$(sha256sum "$SRC/$f" | cut -d' ' -f1)
  b=$(sha256sum "$DST/$f" | cut -d' ' -f1)
  [ "$a" = "$b" ] && echo "  ✓ $f $a" || { echo "  ✗ $f 不一致"; exit 1; }
done
