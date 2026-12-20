#!/usr/bin/env bash
# VOC 服务器自动更新（第 98-110 项）：由 systemd 定时器每天跑一次（`sudo voc auto-update on` 打开，默认关）。
#   1. 看 GitHub 上有没有新版本；没有就结束；
#   2. 只升同一个协议版本的（新版本和现在的客户端照样互通）；协议变了不自动升，日志里写一句，等管理员手动 `sudo voc upgrade`；
#   3. 有人在线就等，等到没人再升（最多等 6 小时，还有人就今天不升了）；
#   4. 下载、按 GitHub 公布的 SHA-256 校验，和 `voc upgrade` 一样（get.sh）。
set -euo pipefail

BIN=/usr/local/bin/voc-server
LIB=/usr/local/lib/voc
ONLINE=/var/lib/voc/voc-codes.online.txt
REPO="XYMYSWL/VOC"

log() { echo "[voc 自动更新] $*"; }

command -v curl >/dev/null 2>&1 || { log "没有 curl，跳过"; exit 0; }
CUR="$(timeout 3 "$BIN" --version 2>/dev/null | awk '/^voc-server /{print $2}' || true)"
PROTO="$(timeout 3 "$BIN" --protocol 2>/dev/null || true)"
[ -n "$CUR" ] && [ -n "$PROTO" ] || { log "读不到现在的版本，跳过"; exit 0; }

TAG="$(curl -fsSL --connect-timeout 15 "https://api.github.com/repos/$REPO/releases/latest" 2>/dev/null | grep -o '"tag_name": *"[^"]*"' | head -1 | sed 's/.*"\([^"]*\)"$/\1/' || true)"
[ -n "$TAG" ] || { log "连不上 GitHub，明天再看"; exit 0; }
if [ "$TAG" = "v$CUR" ]; then
    log "已经是最新版 $CUR"
    exit 0
fi

# 有人在线（在线名单 15 秒内更新过、而且不是空的）就等，最多 6 小时
for _ in $(seq 72); do
    if [ ! -s "$ONLINE" ]; then break; fi
    age=$(( $(date +%s) - $(stat -c %Y "$ONLINE" 2>/dev/null || echo 0) ))
    [ "$age" -gt 15 ] && break
    sleep 300
done
if [ -s "$ONLINE" ] && [ $(( $(date +%s) - $(stat -c %Y "$ONLINE" 2>/dev/null || echo 0) )) -le 15 ]; then
    log "等了 6 小时一直有人在线，今天不升了"
    exit 0
fi

log "$CUR → $TAG"
VOC_VERSION="$TAG" VOC_REQUIRE_PROTOCOL="$PROTO" exec bash "$LIB/get.sh" --upgrade
