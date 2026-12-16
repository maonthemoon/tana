#!/bin/sh
# 自前のWindowsのPC(F114. hikidashiのX62と同じPC)で, tests/e2e/own-check.ps1をログインしている画面の側で動かし, 結果を持ってくる.
#   tools/own-pc/run.sh [-Cases M,V,J,R,P,N]   結果は$OWN_WORK(既定~/.cache/tana-own-pc)のruns/<日時>
# 送るもの: bin/Tana.exe, bin/SKK-JISYO.L, docs/manual.html, 見本のファイル(make-fixtures.py), スクリプト. 置き場所は%USERPROFILE%\sandbox\tana だけ.
# つなぎ先は~/.config/own-pc.env(OWN_PC=ユーザー@名前, OWN_PC_KEY=鍵). 公開のリポジトリなので名前はここに書かない.
set -eu
S=$(cd "$(dirname "$0")" && pwd); R=$(cd "$S/../.." && pwd); W="${OWN_WORK:-$HOME/.cache/tana-own-pc}"
ARGS="$*"
. "$HOME/.config/own-pc.env"; KEY="-i $OWN_PC_KEY -o IdentitiesOnly=yes"
H="$OWN_PC"
rm -rf "$W/up"; mkdir -p "$W/up/tools" "$W/up/files"
for f in e2e-lib.ps1 own-check.ps1; do printf '\357\273\277' | cat - "$R/tests/e2e/$f" > "$W/up/tools/$f"; done
uv run -q "$S/make-fixtures.py" "$W/up/files" > /dev/null
"$S/winps.sh" <<'PS' | grep -v CLIXML
$r = "$env:USERPROFILE\sandbox\tana"
Get-Process -Name Tana -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$r*" } | Stop-Process -Force
Remove-Item "$r\files" -Recurse -Force -ErrorAction SilentlyContinue
foreach ($d in "bin", "docs", "tools", "files", "runs") { New-Item -ItemType Directory -Force -Path "$r\$d" | Out-Null }
"ready"
PS
scp -q $KEY "$R/bin/Tana.exe" "$R/bin/SKK-JISYO.L" "${H}:sandbox/tana/bin/"
scp -q $KEY "$R/docs/manual.html" "${H}:sandbox/tana/docs/"
scp -q $KEY "$W/up/tools/e2e-lib.ps1" "$W/up/tools/own-check.ps1" "${H}:sandbox/tana/tools/"
scp -q $KEY "$W/up/files/"* "${H}:sandbox/tana/files/"
TAG=$(date +%Y%m%d-%H%M%S)
"$S/winps.sh" <<PS | grep -v CLIXML
\$t = "\$env:USERPROFILE\sandbox\tana\tools"
\$out = "\$env:USERPROFILE\sandbox\tana\runs\\$TAG"
\$me = [Security.Principal.WindowsIdentity]::GetCurrent().Name
\$a = New-ScheduledTaskAction -Execute "powershell.exe" -Argument "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -Command \`"& '\$t\own-check.ps1' $ARGS -Out '\$out' *> '\$t\own-check-$TAG.log'\`"" -WorkingDirectory \$t
\$p = New-ScheduledTaskPrincipal -UserId \$me -LogonType Interactive -RunLevel Limited
\$s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Minutes 30) -MultipleInstances IgnoreNew
Register-ScheduledTask -TaskName tana-own -Action \$a -Principal \$p -Settings \$s -Force | Out-Null
Start-ScheduledTask -TaskName tana-own
"started $TAG"
PS
i=0
until "$S/winps.sh" <<PS 2>/dev/null | grep -q yes
if (Test-Path "\$env:USERPROFILE\sandbox\tana\runs\\$TAG\done.txt") { "yes" } elseif ((Get-ScheduledTask -TaskName tana-own).State -ne "Running" -and $i -gt 3) { "yes" } else { "no" }
PS
do i=$((i+1)); [ $i -gt 80 ] && { echo timeout; break; }; sleep 15; done
mkdir -p "$W/runs"
scp -q -r $KEY "${H}:sandbox/tana/runs/$TAG" "$W/runs/" || true
scp -q $KEY "${H}:sandbox/tana/tools/own-check-$TAG.log" "$W/runs/$TAG/" || true
echo "$W/runs/$TAG"
