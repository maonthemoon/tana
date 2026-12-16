# 自前のWindowsのPCで, 実機の確認のページの項目のうち会社の環境に頼らないものを確かめる(F114).
# ログで判定できるものはCheckし, 見た目は画像(棚の窓の周り)を司令塔が見る.
# 触るのは, 作業用のフォルダー(%USERPROFILE%\sandbox\tana)と, 棚の設定とログ(%APPDATA%\Tana, %LOCALAPPDATA%\Tana)だけ.
# 棚の設定は始めに控えを取り, 終わったら戻す. Manualで開いたマニュアルは, ブラウザーの使っている窓にタブで開くので閉じない(窓を閉じるとほかのタブも閉じるため).
# PowerShell 5.1で動かす. タスクスケジューラーで, ログインしている画面の側に起動させる(tools/own-pc/run.sh).
param(
    [string]$Cases = "M,V,J,R,P,N",
    [string]$Root = (Join-Path $env:USERPROFILE "sandbox\tana"),
    [string]$Out = (Join-Path $env:USERPROFILE ("sandbox\tana\runs\" + (Get-Date -Format "yyyyMMdd-HHmmss")))
)

New-Item -ItemType Directory -Force -Path $Out | Out-Null
$env:E2E_SCREENS = $Out
. (Join-Path $PSScriptRoot "e2e-lib.ps1")
$ErrorActionPreference = "Continue"
[Console]::OutputEncoding = [Text.Encoding]::UTF8

$exe = Join-Path $Root "bin\Tana.exe"
$files = Join-Path $Root "files"
$cfgDir = Join-Path $env:APPDATA "Tana"
$cfg = Join-Path $cfgDir "config.toml"
$log = Join-Path $env:LOCALAPPDATA "Tana\tana.log"
$backup = Join-Path $Out "config-backup"
$utf8 = New-Object System.Text.UTF8Encoding $false
$timePattern = '(?m)^\d{2}:\d{2}:\d{2}\.\d{3} '
$want = @($Cases -split '[,\s]+' | Where-Object { $_ })
function Want([string]$c) { $want -contains $c }
Set-E2ELog $log

function Get-Log {
    for ($i = 0; $i -lt 10; $i++) {
        try {
            if (-not (Test-Path $log)) { return "" }
            $fs = New-Object IO.FileStream($log, [IO.FileMode]::Open, [IO.FileAccess]::Read, ([IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete))
            try { $sr = New-Object IO.StreamReader($fs, [Text.Encoding]::UTF8); return $sr.ReadToEnd() } finally { $fs.Dispose() }
        } catch { Start-Sleep -Milliseconds 100 }
    }
    ""
}
function Get-LogSince([int]$n) { $l = Get-Log; if ($l.Length -gt $n) { $l.Substring($n) } else { "" } }
function Get-Main { Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaWindow" } | Select-Object -First 1 }
function Get-Settings { Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaSettings" } | Select-Object -First 1 }
function Get-LastView([int]$n) {
    $m = [regex]::Matches((Get-LogSince $n), ($timePattern + '(view: left [^\r\n]*)'))
    if ($m.Count) { $m[$m.Count - 1].Groups[1].Value } else { "" }
}

# 棚の窓(と重なる窓)を囲む範囲だけを撮る
function Save-Shot([string]$Name) {
    $ws = @(Get-AppWindows | Where-Object { $_.Width -gt 40 -and $_.Height -gt 20 })
    if ($ws.Count -eq 0) { return (Save-Screen $Name) }
    $v = [E2E]::VirtualScreen(); $m = 16
    $x1 = [Math]::Max($v[0], ($ws | ForEach-Object { $_.X } | Measure-Object -Minimum).Minimum - $m)
    $y1 = [Math]::Max($v[1], ($ws | ForEach-Object { $_.Y } | Measure-Object -Minimum).Minimum - $m)
    $x2 = [Math]::Min($v[0] + $v[2], ($ws | ForEach-Object { $_.X + $_.Width } | Measure-Object -Maximum).Maximum + $m)
    $y2 = [Math]::Min($v[1] + $v[3], ($ws | ForEach-Object { $_.Y + $_.Height } | Measure-Object -Maximum).Maximum + $m)
    $script:ShotNo++
    $path = Join-Path $Out ("{0:D2}_{1}.png" -f $script:ShotNo, ($Name -replace '[\\/:*?"<>|\s]', '_'))
    $bmp = New-Object System.Drawing.Bitmap ([int]($x2 - $x1)), ([int]($y2 - $y1))
    try {
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        try { $g.CopyFromScreen([int]$x1, [int]$y1, 0, 0, $bmp.Size) } finally { $g.Dispose() }
        $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    } finally { $bmp.Dispose() }
    Write-Host "  shot: $path"
    return $path
}

if (-not ("OwnKey" -as [type])) {
    Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class OwnKey {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern IntPtr LoadKeyboardLayout(string id, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    public static bool OpenTrayMenu(uint expectedPid) {
        IntPtr tray = FindWindow("TanaTray", null); uint pid;
        return tray != IntPtr.Zero && GetWindowThreadProcessId(tray, out pid) != 0 && pid == expectedPid
            && PostMessage(tray, 0x8002, IntPtr.Zero, (IntPtr)0x007B);
    }
    // SetForegroundWindowの前にAltを押して離す(押さないと, 使っているブラウザーが前のまま変わらない)
    public static void AltTap() { keybd_event(0x12, 0, 0, UIntPtr.Zero); keybd_event(0x12, 0, 2, UIntPtr.Zero); }
}
"@
}
function Set-ImeOn {
    $hkl = [OwnKey]::LoadKeyboardLayout("00000411", 1)
    [OwnKey]::PostMessage([OwnKey]::GetForegroundWindow(), 0x50, [IntPtr]::Zero, $hkl) | Out-Null
    Start-Sleep -Milliseconds 500
    [E2E]::Press(0x16); Start-Sleep -Milliseconds 500
}
function Set-ImeOff { [E2E]::Press(0x1A); Start-Sleep -Milliseconds 300 }
function Type-Keys([string]$Letters) { foreach ($k in $Letters.ToUpper().ToCharArray()) { [E2E]::Press([byte][char]$k); Start-Sleep -Milliseconds 110 } }
function Focus-Main {
    $w = Get-Main
    if (-not $w) { return $false }
    if ($w.Foreground) { return $true }
    # 前面でない窓にだけAltを押して離す(前面の窓で押すとメニューに入り, 次のキーが効かない)
    [OwnKey]::AltTap(); Start-Sleep -Milliseconds 100; [E2E]::Press($VK.Esc)
    [E2E]::Focus($w.Handle) | Out-Null
    Wait-Until { $x = Get-Main; $x -and $x.Foreground } 3000
}
# 一覧で名前を打って絞り, 先頭の行を選ぶ(Escで絞り込みは消える)
function Select-File([string]$Romaji, [string]$Name) {
    Focus-Main | Out-Null
    [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 300
    $n = (Get-Log).Length
    [E2E]::Type($Romaji)
    $ok = Wait-Until { (Get-LastView $n) -match ([regex]::Escape($Name)) } 4000
    [E2E]::Press($VK.Down); Start-Sleep -Milliseconds 400
    return $ok
}

$script:ShotNo = 0
$hadCfg = Test-Path $cfgDir
try {
    if ($hadCfg) { robocopy $cfgDir $backup /MIR /NFL /NDL /NJH /NJS /NP | Out-Null }
    Get-Process -Name Tana -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$Root*" } | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    New-Item -ItemType Directory -Force -Path $cfgDir | Out-Null
    [IO.File]::WriteAllText($cfg, "[general]`nlanguage = `"en`"`ntheme = `"auto`"`n", $utf8)
    $env:TANA_E2E = "1"
    $env:TANA_HOME_DIR = $files
    Start-App -Exe $exe -ReadyWhen { [bool](Get-Main) } -Ms 8000 | Out-Null
    Check "起動して窓が開く" ([bool](Get-Main))
    Start-Sleep -Seconds 2 # 辞書を読み終えるまで
    Focus-Main | Out-Null
    Save-Shot "S0 起動した窓" | Out-Null

    if (Want "M") {
        Write-Host "== M: トレイのManual"
        $n = (Get-Log).Length
        Check "M トレイのメニューを開く" ([OwnKey]::OpenTrayMenu($script:E2EProc.Id))
        Start-Sleep -Milliseconds 800
        Save-Screen "M1 トレイのメニュー" | Out-Null
        [E2E]::Press($VK.Down); [E2E]::Press($VK.Down); [E2E]::Press($VK.Down); [E2E]::Press($VK.Enter)
        Check "M Manualでdocs\manual.htmlを開く" (Wait-Until { (Get-LogSince $n) -match 'manual: open [^\r\n]*\\docs\\manual\.html' } 5000)
        $browser = $null
        Wait-Until { $script:browser = Get-Process msedge, chrome, firefox -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -like "*マニュアル*" } | Select-Object -First 1; [bool]$script:browser } 8000 | Out-Null
        Check "M マニュアルの題名のブラウザーの窓がある" ([bool]$script:browser)
        if ($script:browser) {
            Write-Host "  $($script:browser.ProcessName): $($script:browser.MainWindowTitle)"
            [OwnKey]::AltTap(); [E2E]::Focus($script:browser.MainWindowHandle) | Out-Null; Start-Sleep -Seconds 1
        }
        Save-Screen "M2 開いたマニュアル" | Out-Null
    }

    if (Want "V") {
        Write-Host "== V: 名前の変更の欄と設定のBox"
        if (Select-File "teian" "提案資料.pptx") {
            [E2E]::Press($VK.F2); Start-Sleep -Milliseconds 700
            Save-Shot "V1 F2の名前の欄" | Out-Null
            [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 300
        } else { Check "V1 提案資料.pptxを選べる" $false }
        foreach ($lang in "en", "ja") {
            [IO.File]::WriteAllText($cfg, "[general]`nlanguage = `"$lang`"`ntheme = `"auto`"`n", $utf8)
            $n = (Get-Log).Length
            Start-Process -FilePath $exe -ArgumentList "--settings" | Out-Null
            $open = Wait-Until { [bool](Get-Settings) -and (Get-LogSince $n) -match 'settings: section General' } 6000
            Check "V2 設定の画面が開く($lang)" $open
            if (-not $open) { continue }
            $s = Get-Settings; [OwnKey]::AltTap(); [E2E]::Focus($s.Handle) | Out-Null; Start-Sleep -Milliseconds 400
            for ($i = 0; $i -lt 6 -and (Get-LogSince $n) -notmatch 'settings: section Box'; $i++) { [E2E]::Press($VK.Tab, $VK.Ctrl); Start-Sleep -Milliseconds 400 }
            Check "V2 Boxの区分に切り替わる($lang)" (Wait-Until { (Get-LogSince $n) -match 'settings: section Box' } 3000)
            Start-Sleep -Milliseconds 500
            Save-Shot "V2 設定のBox_$lang" | Out-Null
            [E2E]::Press($VK.Esc); Wait-Until { -not (Get-Settings) } 3000 | Out-Null
        }
        [IO.File]::WriteAllText($cfg, "[general]`nlanguage = `"en`"`ntheme = `"auto`"`n", $utf8)
    }

    if (Want "J") {
        Write-Host "== J: 日本語入力"
        # J0 日本語入力をオンにしたまま一覧で打つ(ふだん日本語入力をオンにしている人がそのまま打ったとき)
        Focus-Main | Out-Null
        [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 300
        $n = (Get-Log).Length
        Set-ImeOn; Type-Keys "mitsu"; Start-Sleep -Milliseconds 800
        $v = Get-LastView $n
        Write-Host "  $v"
        Check "J0 日本語入力をオンにしたまま一覧で打ってもローマ字で絞り込む(F115)" ($v -match '見積書_A社\.xlsx' -and $v -notmatch '打合せメモ')
        Save-Shot "J0a 一覧で日本語入力のまま打った" | Out-Null
        Save-Screen "J0b 画面全体" | Out-Null
        [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 300; [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 300
        Set-ImeOff
        Write-Host ("  " + (((Get-LogSince $n) -split "`n" | Where-Object { $_ -match "filter|ime|view: left" } | Select-Object -Last 4) -join " / "))
        [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 300
        # J1 パスの欄
        Focus-Main | Out-Null
        [E2E]::Press($VK.L, $VK.Ctrl); Start-Sleep -Milliseconds 500
        [E2E]::Press($VK.A, $VK.Ctrl); Start-Sleep -Milliseconds 200
        Set-ImeOn; Type-Keys "mitumori"; Start-Sleep -Milliseconds 600
        Save-Shot "J1a パスの欄で変換中" | Out-Null
        [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 500; [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 700
        Save-Shot "J1b パスの欄で候補" | Out-Null
        [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 400
        Save-Shot "J1c パスの欄で確定" | Out-Null
        Set-ImeOff
        [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 300
        # J2 絞り込みの欄(aで欄を出し, 欄の中で日本語入力をオンにして続けて打つ)
        Focus-Main | Out-Null
        [E2E]::Press($VK.Esc); [E2E]::Type("a"); Start-Sleep -Milliseconds 500
        # 一覧で打ち始めると日本語入力はオフになる(F115). 欄の中でオンにして続けて打つ(欄が空になると一覧へ戻るので, aは残す)
        Set-ImeOn
        $n = (Get-Log).Length
        Type-Keys "mitumori"; Start-Sleep -Milliseconds 600
        Save-Shot "J2a 絞り込みの欄で変換中" | Out-Null
        [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 700
        [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 600
        Set-ImeOff
        Save-Shot "J2b 絞り込みの欄で確定" | Out-Null
        Write-Host ("  " + (Get-LastView $n))
        [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 300
        # J3 名前の変更の欄
        if (Select-File "giji" "議事録_定例.txt") {
            [E2E]::Press($VK.F2); Start-Sleep -Milliseconds 600
            [E2E]::Press(0x23) # End: 拡張子の前にカーソルがある想定. 見た目で確かめる
            Set-ImeOn; Type-Keys "kakunin"; Start-Sleep -Milliseconds 500
            [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 600
            Save-Shot "J3a 名前の欄で変換" | Out-Null
            $n = (Get-Log).Length
            [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 600
            $early = (Get-LogSince $n) -match 'rename: '
            Check "J3 変換を確定するEnterでは名前を変えない" (-not $early)
            Save-Shot "J3b 変換を確定した" | Out-Null
            Set-ImeOff
            [E2E]::Press($VK.Enter)
            $renamed = Wait-Until { (Get-LogSince $n) -match 'rename: [^\r\n]*議事録_定例\.txt -> ' } 4000
            Check "J3 もう一度Enterで名前が変わる" $renamed
            Write-Host ("  " + ((Get-LogSince $n) -split "`n" | Where-Object { $_ -match 'rename: ' } | Select-Object -Last 1))
            if ($renamed) { [E2E]::Press($VK.Z, $VK.Ctrl); Check "J3 Ctrl+Zで名前を戻す" (Wait-Until { Test-Path (Join-Path $files "議事録_定例.txt") } 4000) }
        } else { Check "J3 議事録_定例.txtを選べる" $false }
    }

    if (Want "R") {
        Write-Host "== R: ローマ字で絞り込み"
        Focus-Main | Out-Null
        [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 300
        $n = (Get-Log).Length
        [E2E]::Type("mitsu")
        Wait-Until { $x = Get-LastView $n; $x -match '見積書_A社' -and $x -notmatch '打合せメモ' } 4000 | Out-Null
        Start-Sleep -Milliseconds 500
        $v = Get-LastView $n
        Write-Host "  $v"
        Check "R mitsuで見積の付くファイルが残る" ($v -match '見積書_A社\.xlsx' -and $v -match '見積依頼\.pdf' -and $v -match '2026見積一覧\.xlsx' -and $v -notmatch '打合せメモ')
        Save-Shot "R mitsuで絞り込み" | Out-Null
        [E2E]::Press($VK.Esc); Start-Sleep -Milliseconds 300
    }

    if (Want "P") {
        Write-Host "== P: Spaceで中身"
        foreach ($f in @(@("mitsumorisho", "見積書_A社.xlsx"), @("irai", "見積依頼.pdf"), @("teian", "提案資料.pptx"))) {
            if (-not (Select-File $f[0] $f[1])) { Check "P $($f[1])を選べる" $false; continue }
            $n = (Get-Log).Length
            $sw = [Diagnostics.Stopwatch]::StartNew()
            [E2E]::Press($VK.Space)
            $shown = Wait-Until { (Get-LogSince $n) -match 'preview: show ' } 8000
            $ms = $sw.ElapsedMilliseconds
            Check "P $($f[1])の中身が出る($ms ms)" $shown
            Start-Sleep -Milliseconds 800
            Save-Shot "P $($f[1])" | Out-Null
            if ($f[1] -like "*.xlsx" -or $f[1] -like "*.pdf") {
                [E2E]::Press($VK.Right); Start-Sleep -Milliseconds 900
                Save-Shot "P $($f[1]) 次のシートかページ" | Out-Null
            }
            [E2E]::Press($VK.Space); Start-Sleep -Milliseconds 500
        }
    }

    if (Want "N") {
        Write-Host "== N: つながらない共有"
        Focus-Main | Out-Null
        [E2E]::Press($VK.L, $VK.Ctrl); Start-Sleep -Milliseconds 500
        [E2E]::Press($VK.A, $VK.Ctrl); [E2E]::Type("\\tana-check-unreachable\share")
        $n = (Get-Log).Length
        $sw = [Diagnostics.Stopwatch]::StartNew()
        [E2E]::Press($VK.Enter); Start-Sleep -Milliseconds 400
        Save-Shot "N1 Enterの直後" | Out-Null
        # 待っている間も窓が動くか: 窓の題名を読めること(応答しない窓はIsHungAppWindowになる)
        $hung = $false
        for ($i = 0; $i -lt 10; $i++) { $w = Get-Main; if (-not $w) { $hung = $true }; Start-Sleep -Milliseconds 200 }
        $reached = Wait-Until { (Get-LogSince $n) -match "Can't reach" } 30000
        $ms = $sw.ElapsedMilliseconds
        Check "N つながらないと出る($ms ms)" $reached
        Check "N 待つ間も窓がある" (-not $hung)
        Save-Shot "N2 つながらない" | Out-Null
        Write-Host ("  " + (((Get-LogSince $n) -split "`n" | Where-Object { $_ -match "net|reach|status|view: left" } | Select-Object -Last 5) -join " / "))
    }

    Check "落ちない" (-not $script:E2EProc.HasExited)
}
catch {
    Check "例外: $_" $false
}
finally {
    Set-ImeOff
    if ($script:E2EProc -and -not $script:E2EProc.HasExited) { $script:E2EProc | Stop-Process -Force }
    Start-Sleep -Milliseconds 500
    Copy-Item $log (Join-Path $Out "tana.log") -ErrorAction SilentlyContinue
    if ($hadCfg) { robocopy $backup $cfgDir /MIR /NFL /NDL /NJH /NJS /NP | Out-Null } else { Remove-Item $cfgDir -Recurse -Force -ErrorAction SilentlyContinue }
}
"done failed=$($script:E2EFailed)" | Set-Content (Join-Path $Out "done.txt")
