param([string]$Exe, [string]$Cases = "")

. (Join-Path $PSScriptRoot "e2e-lib.ps1")
Assert-E2EEnvironment
Select-E2ECases $Cases

$testHome = Join-Path $env:TEMP "tana-e2e\home"
$log = Join-Path $env:LOCALAPPDATA "Tana\tana.log"
Set-E2ELog $log
Set-E2ECaseCleanup -Processes @([IO.Path]::GetFileNameWithoutExtension($Exe), "notepad")
$previousHome = $env:TANA_HOME_DIR
$previousE2E = $env:TANA_E2E
$timePattern = '(?m)^\d{2}:\d{2}:\d{2}\.\d{3} '

# 窓がなくても, トレイを持つ窓へ通常の終了要求を送れる.
Add-Type @"
using System;
using System.Runtime.InteropServices;

public static class TanaE2E
{
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr FindWindow(string className, string title);
    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll")]
    private static extern bool PostMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")]
    private static extern bool GetGUIThreadInfo(uint thread, ref GuiThreadInfo info);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr wParam,
        IntPtr lParam, uint flags, uint timeout, out UIntPtr result);

    [StructLayout(LayoutKind.Sequential)]
    private struct GuiThreadInfo
    {
        public uint Size, Flags;
        public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
        public int CaretLeft, CaretTop, CaretRight, CaretBottom;
    }

    public static bool CloseTray(uint expectedPid)
    {
        var tray = FindWindow("TanaTray", null);
        uint pid;
        return tray != IntPtr.Zero && GetWindowThreadProcessId(tray, out pid) != 0
            && pid == expectedPid && PostMessage(tray, 0x0010, IntPtr.Zero, IntPtr.Zero);
    }

    public static IntPtr FocusedControl(IntPtr window)
    {
        uint pid;
        uint thread = GetWindowThreadProcessId(window, out pid);
        var info = new GuiThreadInfo { Size = (uint)Marshal.SizeOf<GuiThreadInfo>() };
        return thread != 0 && GetGUIThreadInfo(thread, ref info) && info.Active == window
            ? info.Focus : IntPtr.Zero;
    }

    public static bool AllTextSelected(IntPtr edit)
    {
        const uint getTextLength = 0x000E, getSelection = 0x00B0, abortIfHung = 0x0002;
        UIntPtr length, selection;
        return SendMessageTimeout(edit, getTextLength, IntPtr.Zero, IntPtr.Zero, abortIfHung, 50, out length) != IntPtr.Zero
            && length != UIntPtr.Zero
            && SendMessageTimeout(edit, getSelection, IntPtr.Zero, IntPtr.Zero, abortIfHung, 50, out selection) != IntPtr.Zero
            && selection.ToUInt64() == (length.ToUInt64() << 16);
    }
}
"@

$reset = {
    $env:TANA_HOME_DIR = $previousHome
    $env:TANA_E2E = $previousE2E
    if ($script:E2EProc -and -not $script:E2EProc.HasExited) {
        $script:E2EProc | Stop-Process -Force -ErrorAction SilentlyContinue
        $script:E2EProc.WaitForExit(5000) | Out-Null
    }
}

function Start-Tana {
    New-Item -ItemType Directory -Force -Path $testHome -ErrorAction Stop | Out-Null
    $env:TANA_HOME_DIR = $testHome
    Start-App -Exe $Exe -ReadyWhen { @(Get-AppWindows).Count -gt 0 }
}

function Focus-TanaWindow($window) {
    [E2E]::Focus($window.Handle) | Out-Null
    Wait-Until {
        @(Get-AppWindows | Where-Object { $_.Handle -eq $window.Handle -and $_.Foreground }).Count -eq 1
    } 5000
}

Invoke-Case "1 起動" {
    $openPattern = $timePattern + 'window: open 1 ' + [regex]::Escape($testHome) + '\r?$'
    $proc = Start-Tana

    $windows = @(Get-AppWindows)
    Check "1 窓が1つ開く" ($windows.Count -eq 1)
    Check "1 開いたフォルダーをログに書く" ((Get-CaseLog) -cmatch $openPattern)
    $startPattern = $timePattern + 'start: Tana \d+\.\d+\.\d+(?:[-+]\S+)? pid=' + $proc.Id + '\r?$'
    Check "1 起動ログに版とプロセスIDを書く" ((Get-CaseLog) -cmatch $startPattern)
    if ($windows.Count -ne 1) { return }

    $window = $windows[0]
    Check "1 窓の題がフォルダー名になる" ($window.Title -ceq (Split-Path -Leaf $testHome))
    Check "1 窓の外枠が900x600前後になる" (
        [Math]::Abs($window.Width - 900) -le 20 -and [Math]::Abs($window.Height - 600) -le 20
    )
    $screen = [E2E]::VirtualScreen()
    Check "1 窓が画面の中に収まる" (
        $window.X -ge $screen[0] -and $window.Y -ge $screen[1] -and
        ($window.X + $window.Width) -le ($screen[0] + $screen[2]) -and
        ($window.Y + $window.Height) -le ($screen[1] + $screen[3])
    )
    $focused = Focus-TanaWindow $window
    Check "1 窓が前面にある" $focused
    Save-Screen "Tana_home" | Out-Null
    if (-not $focused) { return }

    [E2E]::Press($VK.W, $VK.Ctrl)
    $closed = Wait-Until { @(Get-AppWindows).Count -eq 0 } 10000
    Check "1 Ctrl+Wで窓が閉じる" $closed
    Check "1 窓が閉じたことをログに書く" ((Get-CaseLog) -cmatch ($timePattern + 'window: close 1\r?$'))
    if (-not $closed) { return }

    Check "1 トレイ用の窓に終了を送れる" ([TanaE2E]::CloseTray($proc.Id))
    Check "1 プロセスが正常に終わる" (Wait-Until { $proc.HasExited -and $proc.ExitCode -eq 0 } 10000)
    Check "1 終了をログに書く" ((Get-CaseLog) -cmatch ($timePattern + 'exit\r?$'))
} $reset

Invoke-Case "2 起動引数の受け渡し" {
    Start-Tana | Out-Null
    $original = @(Get-AppWindows)
    Check "2 受け渡し前は窓が1つ" ($original.Count -eq 1)
    if ($original.Count -ne 1) { return }

    $other = Join-Path (Split-Path -Parent $testHome) "other folder"
    New-Item -ItemType Directory -Force -Path $other -ErrorAction Stop | Out-Null
    $second = Start-Process -FilePath (Resolve-Path $Exe).Path -ArgumentList ('"{0}"' -f $other) -PassThru
    Check "2 2つ目のプロセスは5秒以内に正常終了する" (
        Wait-Until { $second.HasExited -and $second.ExitCode -eq 0 } 5000
    )

    $otherTitle = Split-Path -Leaf $other
    Check "2 最初のプロセスに別のフォルダーの窓が増えて2つになる" (Wait-Until {
        $windows = @(Get-AppWindows)
        $windows.Count -eq 2 -and
        @($windows | Where-Object { $_.Handle -eq $original[0].Handle -and $_.Title -ceq $original[0].Title }).Count -eq 1 -and
        @($windows | Where-Object { $_.Handle -ne $original[0].Handle -and $_.Title -ceq $otherTitle }).Count -eq 1
    } 10000)
    $handoverPattern = $timePattern + 'handover: ' + [regex]::Escape($other) + '\r?$'
    Check "2 受け渡した引数をログに書く" ((Get-CaseLog) -cmatch $handoverPattern)
} $reset

Invoke-Case "3 窓を増やす 閉じる 開き直す" {
    $proc = Start-Tana
    $original = @(Get-AppWindows)
    Check "3 最初の窓が1つ開く" ($original.Count -eq 1)
    if ($original.Count -ne 1) { return }
    $focused = Focus-TanaWindow $original[0]
    Check "3 最初の窓が前面にある" $focused
    if (-not $focused) { return }

    [E2E]::Press($VK.N, $VK.Ctrl)
    $added = Wait-Until {
        $windows = @(Get-AppWindows)
        $windows.Count -eq 2 -and
        @($windows | Where-Object { $_.Handle -eq $original[0].Handle }).Count -eq 1 -and
        @($windows | Where-Object { $_.Title -ceq $original[0].Title }).Count -eq 2
    } 10000
    Check "3 Ctrl+Nで今のフォルダーの窓が1つ増える" $added
    if (-not $added) { return }

    foreach ($count in @(2, 1)) {
        $window = @(Get-AppWindows)[0]
        $focused = Focus-TanaWindow $window
        Check "3 Ctrl+Wを送る窓が前面にある(残り${count}個)" $focused
        if (-not $focused) { return }
        [E2E]::Press($VK.W, $VK.Ctrl)
        $closed = Wait-Until { @(Get-AppWindows).Count -eq ($count - 1) } 10000
        Check "3 Ctrl+Wで窓が1つ閉じる(残り$($count - 1)個)" $closed
        if (-not $closed) { return }
    }
    Check "3 窓をすべて閉じても最初のプロセスが残る" (-not $proc.HasExited)
    if ($proc.HasExited) { return }

    $second = Start-Process -FilePath (Resolve-Path $Exe).Path -PassThru
    Check "3 引数なしの起動で最初のプロセスに窓が開く" (Wait-Until {
        $windows = @(Get-AppWindows)
        $windows.Count -eq 1 -and $windows[0].Title -ceq (Split-Path -Leaf $testHome)
    } 10000)
    Check "3 起動し直したプロセスは正常に終わる" (
        Wait-Until { $second.HasExited -and $second.ExitCode -eq 0 } 5000
    )
} $reset

function New-ListingFixture([string]$Case) {
    $folder = Join-Path $env:TEMP "tana-e2e\listing-$Case-$PID"
    New-Item -ItemType Directory -Force -Path @(
        (Join-Path $folder "b_folder"), (Join-Path $folder "a_folder")
    ) -ErrorAction Stop | Out-Null
    $dates = [ordered]@{
        "report2.txt" = [datetime]::new(2026, 12, 10)
        "report10.txt" = [datetime]::new(2026, 12, 11)
        "memo.txt" = [datetime]::new(2025, 11, 20)
        "hidden.txt" = [datetime]::new(2025, 11, 19)
    }
    foreach ($name in $dates.Keys) {
        $file = Join-Path $folder $name
        [IO.File]::WriteAllText($file, $name)
        [IO.File]::SetLastWriteTime($file, $dates[$name])
        if ($name -eq "hidden.txt") {
            [IO.File]::SetAttributes($file, [IO.FileAttributes]::Hidden)
        }
    }
    return $folder
}

function Get-ListingView {
    $views = [regex]::Matches((Get-CaseLog), ($timePattern + '(view: [^\r\n]*)\r?$'))
    if ($views.Count -gt 0) { return $views[$views.Count - 1].Groups[1].Value }
    return ""
}

function Start-ListingTana([string]$Folder, [string]$File = "") {
    $env:TANA_HOME_DIR = $Folder
    $env:TANA_E2E = "1"
    $arguments = if ($File) { @('"{0}"' -f (Join-Path $Folder $File)) } else { @() }
    Start-App -Exe $Exe -ArgumentList $arguments -ReadyWhen {
        @(Get-AppWindows).Count -eq 1 -and (Get-ListingView) -cmatch 'rows=.+$'
    } | Out-Null
    Focus-TanaWindow (@(Get-AppWindows)[0])
}

Invoke-Case "4 一覧の並べ替えと隠しファイル" {
    $folder = New-ListingFixture "4"
    $focused = Start-ListingTana $folder
    Check "4 一覧の窓が前面にある" $focused
    if (-not $focused) { return }

    $prefix = '^view: 1 ' + [regex]::Escape($folder)
    $named = ' sort=name-asc top=0 sel= rows=a_folder\|b_folder\|memo\.txt\|report2\.txt\|report10\.txt$'
    $ready = Wait-Until { (Get-ListingView) -cmatch ($prefix + $named) } 10000
    Check "4 名前順でフォルダーが先に並び, 数字は数として比べ, 隠しファイルを出さない" $ready
    if (-not $ready) { return }

    if ($script:E2EProc -and $script:E2EProc.HasExited) {
        $exitCode = [BitConverter]::ToUInt32([BitConverter]::GetBytes([int]$script:E2EProc.ExitCode), 0)
        Check ("4 Tanaのプロセスが消えた(終了コード 0x{0:X8})" -f $exitCode) $false
        return
    }
    [E2E]::Press($VK.S, $VK.Ctrl)
    $dated = ' sort=date-desc top=0 sel= rows=(?:a_folder\|b_folder|b_folder\|a_folder)\|report10\.txt\|report2\.txt\|memo\.txt$'
    $sorted = Wait-Until { (Get-ListingView) -cmatch ($prefix + $dated) } 10000
    Check "4 Ctrl+Sでフォルダーが先のまま, ファイルは更新日時の新しい順に並ぶ" $sorted
    if (-not $sorted) { return }

    [E2E]::Press($VK.H, $VK.Ctrl)
    $withHidden = $dated.TrimEnd('$') + '\|hidden\.txt$'
    Check "4 Ctrl+Hでhidden.txtが一覧に加わる" (
        Wait-Until { (Get-ListingView) -cmatch ($prefix + $withHidden) } 10000
    )
    Save-Screen "Tana_listing" | Out-Null
} $reset

Invoke-Case "5 フォルダーへ入る 上へ戻る 履歴を移動する" {
    $folder = New-ListingFixture "5"
    $focused = Start-ListingTana $folder
    Check "5 一覧の窓が前面にある" $focused
    if (-not $focused) { return }

    $prefix = '^view: 1 ' + [regex]::Escape($folder)
    $inside = $prefix + '\\a_folder sort=name-asc top=0 sel= rows=$'
    $parent = $prefix + ' sort=name-asc top=0 sel='
    [E2E]::Press(0x24) # Home
    $selected = Wait-Until { (Get-ListingView) -cmatch ($parent + 'a_folder rows=a_folder\|') } 10000
    Check "5 Homeで先頭のa_folderを選ぶ" $selected
    if (-not $selected) { return }

    [E2E]::Press($VK.Enter)
    $entered = Wait-Until { (Get-ListingView) -cmatch $inside } 10000
    Check "5 Enterでa_folderに入る" $entered
    if (-not $entered) { return }

    [E2E]::Press($VK.Back)
    $wentUp = Wait-Until { (Get-ListingView) -cmatch ($parent + 'a_folder rows=a_folder\|') } 10000
    Check "5 Backspaceで親に戻り, a_folderを選ぶ" $wentUp
    if (-not $wentUp) { return }

    [E2E]::Press($VK.Left, $VK.Alt)
    $wentBack = Wait-Until { (Get-ListingView) -cmatch $inside } 10000
    Check "5 Alt+←でa_folderに戻る" $wentBack
    if (-not $wentBack) { return }

    [E2E]::Press($VK.Right, $VK.Alt)
    Check "5 Alt+→で元のフォルダーに戻る" (
        Wait-Until { (Get-ListingView) -cmatch ($parent + ' rows=a_folder\|') } 10000
    )
} $reset

Invoke-Case "6 ファイルの引数から選択して既定のソフトで開く" {
    $folder = New-ListingFixture "6"
    $focused = Start-ListingTana $folder "memo.txt"
    Check "6 一覧の窓が前面にある" $focused
    if (-not $focused) { return }

    $prefix = '^view: 1 ' + [regex]::Escape($folder)
    $selected = Wait-Until {
        (Get-ListingView) -cmatch ($prefix + ' sort=name-asc top=0 sel=memo\.txt rows=')
    } 10000
    Check "6 引数で渡したmemo.txtを選ぶ" $selected
    if (-not $selected) { return }

    $before = @(Get-Process notepad -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
    [E2E]::Press($VK.Enter)
    Check "6 Enterでメモ帳のプロセスか窓が開く" (Wait-Until {
        @(Get-Process notepad -ErrorAction SilentlyContinue | Where-Object {
            $before -notcontains $_.Id -or $_.MainWindowTitle -like "*memo*"
        }).Count -gt 0
    } 10000)
} $reset

Invoke-Case "7 パス欄からフォルダーとファイルを開く" {
    $folder = New-ListingFixture "7"
    $focused = Start-ListingTana $folder
    Check "7 一覧の窓が前面にある" $focused
    if (-not $focused) { return }

    $child = Join-Path $folder "a_folder"
    [E2E]::Press($VK.L, $VK.Ctrl)
    [E2E]::Type($child)
    [E2E]::Press($VK.Enter)
    $entered = Wait-Until {
        (Get-ListingView) -cmatch ('^view: 1 ' + [regex]::Escape($child) + ' sort=')
    } 10000
    Check "7 Ctrl+Lでa_folderのパスを入力してEnterを押すと移動する" $entered
    if (-not $entered) { return }

    [E2E]::Press($VK.L, $VK.Ctrl)
    [E2E]::Type((Join-Path $folder "memo.txt"))
    [E2E]::Press($VK.Enter)
    Check "7 memo.txtを入力すると一覧がそのフォルダーに移り, memo.txtを選ぶ" (
        Wait-Until {
            (Get-ListingView) -cmatch ('^view: 1 ' + [regex]::Escape($folder) + ' sort=.* sel=memo\.txt rows=')
        } 10000
    )
    Check "7 メモ帳でmemo.txtが開く" (Wait-Until {
        @(Get-Process notepad -ErrorAction SilentlyContinue | Where-Object {
            $_.MainWindowTitle -like "*memo*"
        }).Count -gt 0
    } 10000)
} $reset

function Get-ListingFilter {
    $filters = [regex]::Matches((Get-CaseLog), ($timePattern + '(filter: [^\r\n]*)\r?$'))
    if ($filters.Count -gt 0) { return $filters[$filters.Count - 1].Groups[1].Value }
    return ""
}

Invoke-Case "8 一覧をローマ字とファイル名で絞り込む" {
    $folder = New-ListingFixture "8"
    $name = "見積_ALPHA社_v3.xlsx"
    [IO.File]::WriteAllText((Join-Path $folder $name), "")
    $total = @(Get-ChildItem -LiteralPath $folder).Count
    $besideExe = Join-Path (Split-Path -Parent (Resolve-Path $Exe).Path) "SKK-JISYO.L"
    $hasDictionary = Test-Path -LiteralPath $besideExe -PathType Leaf
    Check "8 exeと同じフォルダーに辞書がある" $hasDictionary
    if (-not $hasDictionary) { return }

    $focused = Start-ListingTana $folder
    Check "8 一覧の窓が前面にある" $focused
    if (-not $focused) { return }
    $loaded = Wait-Until { (Get-CaseLog) -cmatch ($timePattern + 'dict: [1-9]\d* words\r?$') } 10000
    Check "8 辞書を読み込む" $loaded
    if (-not $loaded) { return }
    $unfiltered = Get-ListingView

    [E2E]::Type("mitsu")
    $matched = Wait-Until {
        (Get-ListingFilter) -ceq ('filter: 1 "mitsu" 1/{0}' -f $total) -and
        (Get-ListingView) -cmatch (' rows=' + [regex]::Escape($name) + '$')
    } 10000
    Check "8 mitsuで見積のファイルだけを出す" $matched
    if (-not $matched) { return }

    [E2E]::Press($VK.Esc)
    $cleared = Wait-Until {
        (Get-ListingFilter) -ceq ('filter: 1 "" {0}/{0}' -f $total) -and
        (Get-ListingView) -ceq $unfiltered
    } 10000
    Check "8 Escで絞り込みを消してすべての行を出す" $cleared
    if (-not $cleared) { return }

    [E2E]::Type("rep")
    Check "8 repでreport2.txtとreport10.txtだけを名前順に出す" (Wait-Until {
        (Get-ListingFilter) -ceq ('filter: 1 "rep" 2/{0}' -f $total) -and
        (Get-ListingView) -cmatch ' rows=report2\.txt\|report10\.txt$'
    } 10000)
} $reset

function Write-FilesInOtherProcess([string]$Folder, [string]$Prefix, [int]$Count) {
    $folderLiteral = $Folder.Replace("'", "''")
    $prefixLiteral = $Prefix.Replace("'", "''")
    $command = @"
`$ErrorActionPreference = 'Stop'
`$start = [Diagnostics.Stopwatch]::GetTimestamp()
for (`$i = 0; `$i -lt $Count; `$i++) {
    `$name = '{0}{1:D3}.txt' -f '$prefixLiteral', `$i
    [IO.File]::Create([IO.Path]::Combine('$folderLiteral', `$name)).Dispose()
}
`$start
"@
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($command))
    $started = & ([Environment]::ProcessPath) -NoProfile -NonInteractive -EncodedCommand $encoded
    if ($LASTEXITCODE -ne 0) { throw "別のPowerShellでファイルを作れませんでした." }
    return [long]$started
}

function Get-ElapsedMilliseconds([long]$Start) {
    ([Diagnostics.Stopwatch]::GetTimestamp() - $Start) * 1000.0 / [Diagnostics.Stopwatch]::Frequency
}

Invoke-Case "9 ファイルが1つ増える" {
    $folder = New-ListingFixture "9"
    $focused = Start-ListingTana $folder
    Check "9 一覧の窓が前面にある" $focused
    if (-not $focused) { return }

    $start = Write-FilesInOtherProcess $folder "added_" 1
    Check "9 別のPowerShellで作ったファイルが2秒以内に一覧に入り, 監視のログが出る" (Wait-Until {
        (Get-ListingView) -cmatch ' rows=(?:[^|]*\|)*added_000\.txt(?:\||$)' -and
        (Get-CaseLog) -cmatch ($timePattern + 'watch: 1 \+1 -0 ~0\r?$') -and
        (Get-ElapsedMilliseconds $start) -le 2000
    } 2000)
} $reset

Invoke-Case "10 まとめて40件増えても選んだ行の高さを保つ" {
    $folder = New-ListingFixture "10"
    # 選んだ行の下にも行を置き, 末尾までスクロールしたときの上限に当たらないようにする.
    foreach ($i in 0..31) {
        [IO.File]::WriteAllText((Join-Path $folder ('zzz_{0:D3}.txt' -f $i)), '')
    }
    $focused = Start-ListingTana $folder "report2.txt"
    Check "10 一覧の窓が前面にある" $focused
    if (-not $focused) { return }

    $selected = Wait-Until { (Get-ListingView) -cmatch ' top=0 sel=report2\.txt rows=' } 10000
    Check "10 追加前にreport2.txtを選ぶ" $selected
    if (-not $selected) { return }

    Write-FilesInOtherProcess $folder "aaa_" 40 | Out-Null
    $allAdded = Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + 'status: 1 77 items · 1 selected\r?$')
    } 10000
    Check "10 aaa_000.txtからaaa_039.txtまで加わって帯が77 itemsになる" $allAdded
    if (-not $allAdded) { return }
    Check "10 report2.txtを選んだまま先頭行が40行進み, 選んだ行の高さを保つ" (Wait-Until {
        (Get-ListingView) -cmatch ' top=40 sel=report2\.txt rows='
    } 10000)
} $reset

Invoke-Case "11 一度に300件増えたら読み直す" {
    $folder = New-ListingFixture "11"
    $focused = Start-ListingTana $folder
    Check "11 一覧の窓が前面にある" $focused
    if (-not $focused) { return }

    Write-FilesInOtherProcess $folder "many_" 300 | Out-Null
    Check "11 watchのrereadが出て全305件が一覧に入る" (Wait-Until {
        $caseLog = Get-CaseLog
        $caseLog -cmatch ($timePattern + 'watch: 1 reread\r?$') -and
        $caseLog -cmatch ($timePattern + 'status: 1 305 items\r?$')
    } 10000)
} $reset

Invoke-Case "12 つながらない共有を開く間もパス欄へ移れる" {
    $folder = New-ListingFixture "12"
    $focused = Start-ListingTana $folder
    Check "12 一覧の窓が前面にある" $focused
    if (-not $focused) { return }

    $window = @(Get-AppWindows)[0]
    [E2E]::Press($VK.L, $VK.Ctrl)
    $addressFocused = Wait-Until {
        $control = [TanaE2E]::FocusedControl($window.Handle)
        $control -ne [IntPtr]::Zero -and $control -ne $window.Handle -and
        [TanaE2E]::AllTextSelected($control)
    } 5000
    Check "12 パス欄に入力できる" $addressFocused
    if (-not $addressFocused) { return }
    $edit = [TanaE2E]::FocusedControl($window.Handle)

    [E2E]::Type('\\192.0.2.1\share')
    $start = [Diagnostics.Stopwatch]::GetTimestamp()
    [E2E]::Press($VK.Enter)
    [E2E]::Press($VK.L, $VK.Ctrl)
    Check "12 接続を待つ間もCtrl+Lでパス欄へ移って文字列を選べる" (Wait-Until {
        [TanaE2E]::FocusedControl($window.Handle) -eq $edit -and
        [TanaE2E]::AllTextSelected($edit) -and (Get-ElapsedMilliseconds $start) -lt 1000
    } 1000)
    Check "12 Enterから3秒以内に帯とログに接続できないことが出る" (Wait-Until {
        $caseLog = Get-CaseLog
        $caseLog -cmatch ($timePattern + "status: 1 Can't reach 192\.0\.2\.1\r?$") -and
        $caseLog -cmatch ($timePattern + 'net: unreachable 192\.0\.2\.1\r?$') -and
        (Get-ElapsedMilliseconds $start) -le 3000
    } 3000)
} $reset

Invoke-Case "13 F5で一覧を読み直す" {
    $folder = New-ListingFixture "13"
    $focused = Start-ListingTana $folder
    Check "13 一覧の窓が前面にある" $focused
    if (-not $focused) { return }

    $listPattern = $timePattern + 'list: 1 ' + [regex]::Escape($folder) + ' 6 items \d+ms\r?$'
    $read = Wait-Until { [regex]::Matches((Get-CaseLog), $listPattern).Count -eq 1 } 10000
    Check "13 初回の読み込みが終わる" $read
    if (-not $read) { return }

    [E2E]::Press($VK.F5)
    Check "13 F5で同じフォルダーをもう一度読む" (Wait-Until {
        [regex]::Matches((Get-CaseLog), $listPattern).Count -eq 2
    } 10000)
} $reset

Complete-E2E -Logs @($log)
