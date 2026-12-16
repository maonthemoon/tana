#!/bin/sh
# 自前のWindowsのPC(hikidashiのX62. 棚のF114)で, 標準入力のPowerShellの文を動かす. 引用符の扱いを避けるため, UTF-16LEのBase64で渡す.
# つなぎ先は~/.config/own-pc.env(OWN_PC=ユーザー@Tailscaleの名前, OWN_PC_KEY=鍵). 公開のリポジトリなので名前はここに書かない
. "$HOME/.config/own-pc.env"
script="[Console]::OutputEncoding=[Text.Encoding]::UTF8; \$ProgressPreference='SilentlyContinue'
$(cat)"
enc=$(printf '%s' "$script" | iconv -f UTF-8 -t UTF-16LE | base64 -w0)
exec ssh -i "$OWN_PC_KEY" -o IdentitiesOnly=yes -o ConnectTimeout=10 "$OWN_PC" "powershell -NoProfile -NonInteractive -EncodedCommand $enc"
