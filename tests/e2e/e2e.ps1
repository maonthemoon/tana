param([string]$Exe, [string]$Cases = "")

. (Join-Path $PSScriptRoot "e2e-lib.ps1")
Assert-E2EEnvironment
Select-E2ECases $Cases

$testHome = Join-Path $env:TEMP "tana-e2e\home"
$log = Join-Path $env:LOCALAPPDATA "Tana\tana.log"
$pocketHandoverLog = Join-Path $env:TEMP "tana-e2e\pocket-handover-$PID\appdata\Tana\tana.log"
Set-E2ELog $log
Set-E2ECaseCleanup -Processes @([IO.Path]::GetFileNameWithoutExtension($Exe), "notepad")
$previousHome = $env:TANA_HOME_DIR
$previousE2E = $env:TANA_E2E
$timePattern = '(?m)^\d{2}:\d{2}:\d{2}\.\d{3} '

# 窓がなくても, トレイを持つ窓へ通常の終了要求を送れる.
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Threading;

public static class TanaE2E
{
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr FindWindow(string className, string title);
    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll")]
    private static extern bool PostMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")]
    public static extern bool IsWindow(IntPtr window);
    [DllImport("user32.dll")]
    public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")]
    private static extern bool GetGUIThreadInfo(uint thread, ref GuiThreadInfo info);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassName(IntPtr window, System.Text.StringBuilder className, int size);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr wParam,
        IntPtr lParam, uint flags, uint timeout, out UIntPtr result);
    [DllImport("user32.dll")]
    public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")]
    private static extern bool ClientToScreen(IntPtr window, ref Point point);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern uint SendInput(uint count, Input[] inputs, int size);

    [StructLayout(LayoutKind.Sequential)]
    private struct Point { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)]
    private struct MouseInput { public int X, Y; public uint Data, Flags, Time; public IntPtr Extra; }
    [StructLayout(LayoutKind.Sequential)]
    private struct KeyInput { public ushort Key, Scan; public uint Flags, Time; public IntPtr Extra; }
    [StructLayout(LayoutKind.Explicit)]
    private struct InputData
    {
        [FieldOffset(0)] public MouseInput Mouse;
        [FieldOffset(0)] public KeyInput Key;
    }
    [StructLayout(LayoutKind.Sequential)]
    private struct Input { public uint Type; public InputData Data; }

    public static int[] ListPoint(IntPtr window, int row)
    {
        int dpi = (int)GetDpiForWindow(window);
        int top = (64 * dpi + 48) / 96, height = (28 * dpi + 48) / 96;
        // 引数なしで開いた窓は左にFavoritesの欄(170px. F72)が出て一覧が右へずれるので, 欄があってもなくても一覧の中になる横の位置にする.
        var point = new Point { X = (250 * dpi + 48) / 96, Y = top + row * height + height / 2 };
        if (dpi == 0 || !ClientToScreen(window, ref point)) throw new InvalidOperationException("ListPoint");
        return new[] { point.X, point.Y };
    }

    private static void Send(Input input)
    {
        if (SendInput(1, new[] { input }, Marshal.SizeOf<Input>()) != 1)
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
    }

    public static void SetCtrl(bool held)
    {
        var input = new Input { Type = 1 };
        input.Data.Key = new KeyInput { Key = 0x11, Flags = held ? 0u : 2u };
        Send(input);
    }

    public static void DragFile(int[] from, int[] to, int[] screen)
    {
        const uint move = 0xC001, leftDown = 2, leftUp = 4;
        var mouse = new Input();
        try
        {
            for (int step = 0; step <= 20; step++)
            {
                int x = from[0] + (to[0] - from[0]) * step / 20;
                int y = from[1] + (to[1] - from[1]) * step / 20;
                mouse.Data.Mouse = new MouseInput {
                    X = (int)(((x - screen[0]) * 65536L + 32768) / screen[2]),
                    Y = (int)(((y - screen[1]) * 65536L + 32768) / screen[3]),
                    Flags = step == 0 ? move | leftDown : move,
                };
                Send(mouse);
                if (step < 20) Thread.Sleep(25); // 途中の移動を別々の入力として送る.
            }
        }
        finally
        {
            mouse.Data.Mouse.Flags = leftUp;
            Send(mouse);
        }
    }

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

    // トレイのアイコンを右クリックしたときと同じ知らせ(WM_TRAY = WM_APP + 2, WM_CONTEXTMENU)を送る.
    public static bool OpenTrayMenu(uint expectedPid)
    {
        var tray = FindWindow("TanaTray", null);
        uint pid;
        return tray != IntPtr.Zero && GetWindowThreadProcessId(tray, out pid) != 0
            && pid == expectedPid && PostMessage(tray, 0x8002, IntPtr.Zero, (IntPtr)0x007B);
    }

    public static IntPtr FocusedControl(IntPtr window)
    {
        uint pid;
        uint thread = GetWindowThreadProcessId(window, out pid);
        var info = new GuiThreadInfo { Size = (uint)Marshal.SizeOf<GuiThreadInfo>() };
        return thread != 0 && GetGUIThreadInfo(thread, ref info) && info.Active == window
            ? info.Focus : IntPtr.Zero;
    }

    public static string FocusedControlClass(IntPtr window)
    {
        var focus = FocusedControl(window);
        var name = new System.Text.StringBuilder(64);
        return focus != IntPtr.Zero && GetClassName(focus, name, name.Capacity) > 0 ? name.ToString() : "";
    }

    public static bool ContextMenuOpen(IntPtr window)
    {
        const uint inMenuMode = 0x0004, popupMenuMode = 0x0010;
        uint pid;
        uint thread = GetWindowThreadProcessId(window, out pid);
        var info = new GuiThreadInfo { Size = (uint)Marshal.SizeOf<GuiThreadInfo>() };
        return thread != 0 && GetGUIThreadInfo(thread, ref info) && info.MenuOwner == window
            && (info.Flags & (inMenuMode | popupMenuMode)) != 0;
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

    public static bool PrefixSelected(IntPtr edit, uint textLength, uint prefixLength)
    {
        const uint getTextLength = 0x000E, getSelection = 0x00B0, abortIfHung = 0x0002;
        UIntPtr length, selection;
        return SendMessageTimeout(edit, getTextLength, IntPtr.Zero, IntPtr.Zero, abortIfHung, 50, out length) != IntPtr.Zero
            && length.ToUInt64() == textLength
            && SendMessageTimeout(edit, getSelection, IntPtr.Zero, IntPtr.Zero, abortIfHung, 50, out selection) != IntPtr.Zero
            && selection.ToUInt64() == ((ulong)prefixLength << 16);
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

# ログの今の長さと, そこから後のログ. ログは足すだけなので, 全体の長さで位置を覚える.
# 読んだ瞬間に空や短く見えることがある(T3のe2eで Substring が範囲外になった)ので, そのときは空として扱い, Wait-Until に読み直させる.
function Get-LogEnd {
    for ($i = 0; $i -lt 20; $i++) {
        $l = [string](Get-E2EFullLog)
        if ($l.Length -gt 0) { return $l.Length }
        Start-Sleep -Milliseconds 50
    }
    return 0
}
function Get-LogFrom([int]$Offset) {
    $l = [string](Get-E2EFullLog)
    if ($l.Length -ge $Offset) { $l.Substring($Offset) } else { "" }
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

function Get-ListingView([ValidateSet("left", "right")][string]$Pane = "left") {
    $views = [regex]::Matches((Get-CaseLog), ($timePattern + "(view: $Pane [^\r\n]*)\r?$"))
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

    $prefix = '^view: left 1 ' + [regex]::Escape($folder)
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

    $prefix = '^view: left 1 ' + [regex]::Escape($folder)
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

    $prefix = '^view: left 1 ' + [regex]::Escape($folder)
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
        (Get-ListingView) -cmatch ('^view: left 1 ' + [regex]::Escape($child) + ' sort=')
    } 10000
    Check "7 Ctrl+Lでa_folderのパスを入力してEnterを押すと移動する" $entered
    if (-not $entered) { return }

    [E2E]::Press($VK.L, $VK.Ctrl)
    [E2E]::Type((Join-Path $folder "memo.txt"))
    [E2E]::Press($VK.Enter)
    Check "7 memo.txtを入力すると一覧がそのフォルダーに移り, memo.txtを選ぶ" (
        Wait-Until {
            (Get-ListingView) -cmatch ('^view: left 1 ' + [regex]::Escape($folder) + ' sort=.* sel=memo\.txt rows=')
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

# -Burstのときは, 先にフォルダーの外(同じドライブ)に作っておき, 名前の付け替えで一度に入れる.
# ファイルを作る速さはマシンによって違い, 300件を作る間に150msに256件を超えないことがあるため
# (2つ目の計画のe2eで, mainでも +140, +160 に分かれてケース11が落ちた).
function Write-FilesInOtherProcess([string]$Folder, [string]$Prefix, [int]$Count, [switch]$Burst) {
    $folderLiteral = $Folder.Replace("'", "''")
    $prefixLiteral = $Prefix.Replace("'", "''")
    $burstLiteral = if ($Burst) { '$true' } else { '$false' }
    $command = @"
`$ErrorActionPreference = 'Stop'
`$burst = $burstLiteral
`$target = '$folderLiteral'
`$stage = `$target.TrimEnd('\') + '-stage'
`$names = for (`$i = 0; `$i -lt $Count; `$i++) { '{0}{1:D3}.txt' -f '$prefixLiteral', `$i }
if (`$burst) {
    [IO.Directory]::CreateDirectory(`$stage) | Out-Null
    foreach (`$name in `$names) { [IO.File]::Create([IO.Path]::Combine(`$stage, `$name)).Dispose() }
    Add-Type -TypeDefinition @'
using System.Diagnostics;
using System.IO;

public static class TanaE2EBurst
{
    public static double MoveFiles(string stage, string target, string[] names)
    {
        var elapsed = Stopwatch.StartNew();
        foreach (string name in names)
        {
            File.Move(Path.Combine(stage, name), Path.Combine(target, name));
        }
        return elapsed.Elapsed.TotalMilliseconds;
    }
}
'@
}
`$start = [Diagnostics.Stopwatch]::GetTimestamp()
`$start
if (`$burst) {
    [TanaE2EBurst]::MoveFiles(`$stage, `$target, [string[]]`$names)
    [IO.Directory]::Delete(`$stage)
} else {
    foreach (`$name in `$names) { [IO.File]::Create([IO.Path]::Combine(`$target, `$name)).Dispose() }
}
"@
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($command))
    $result = @(& ([Environment]::ProcessPath) -NoProfile -NonInteractive -EncodedCommand $encoded)
    if ($LASTEXITCODE -ne 0) { throw "別のPowerShellでファイルを作れませんでした." }
    if ($Burst) {
        $milliseconds = 0.0
        $validMilliseconds = $result.Count -gt 1 -and [double]::TryParse([string]$result[1], [Globalization.NumberStyles]::Float,
            [Globalization.CultureInfo]::InvariantCulture, [ref]$milliseconds) -and $milliseconds -ge 0
        if (-not $validMilliseconds) { throw "ファイル移動時間を数値で取得できませんでした." }
        $script:lastBurstMilliseconds = $milliseconds
        Write-Host ("11 moved {0} files in {1} ms" -f $Count, $milliseconds.ToString([Globalization.CultureInfo]::InvariantCulture))
    }
    return [long]$result[0]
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

Invoke-Case "11 一度に300件増えても全部一覧に出る" {
    $folder = New-ListingFixture "11"
    $focused = Start-ListingTana $folder
    Check "11 一覧の窓が前面にある" $focused
    if (-not $focused) { return }

    $script:lastBurstMilliseconds = $null
    Write-FilesInOtherProcess $folder "many_" 300 -Burst | Out-Null
    $moveTimeValid = $null -ne $script:lastBurstMilliseconds -and $script:lastBurstMilliseconds -ge 0
    Check "11 300件を動かしたミリ秒が出る" $moveTimeValid
    if (-not $moveTimeValid) { return }
    $allListed = Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + 'status: 1 305 items\r?$')
    } 10000
    Check "11 10秒以内に全305件が一覧に出る" $allListed
    $watchReread = (Get-CaseLog) -cmatch ($timePattern + 'watch: 1 reread\r?$')
    Write-Host ("11 watchのreread: {0}" -f $watchReread)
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

function New-TransferFixture([string]$Case, [switch]$EmptySubfolder) {
    $folder = Join-Path $env:TEMP "tana-e2e\transfer-$Case-$PID"
    $src = Join-Path $folder "src"
    $dst = Join-Path $folder "dst"
    $dst2 = Join-Path $folder "dst2"
    New-Item -ItemType Directory -Force -Path @((Join-Path $src "sub"), $dst, $dst2) -ErrorAction Stop | Out-Null
    [IO.File]::WriteAllText((Join-Path $src "a.txt"), "source a")
    [IO.File]::WriteAllText((Join-Path $src "b.txt"), "source b")
    if (-not $EmptySubfolder) {
        [IO.File]::WriteAllText((Join-Path $src "sub\c.txt"), "source c")
    }
    return @{ Src = $src; Dst = $dst; Dst2 = $dst2 }
}

function Open-TransferFolder([string]$Folder, $Window) {
    [E2E]::Press($VK.L, $VK.Ctrl)
    if (-not (Wait-Until {
        $focused = [TanaE2E]::FocusedControl($Window.Handle)
        $focused -ne [IntPtr]::Zero -and $focused -ne $Window.Handle -and [TanaE2E]::AllTextSelected($focused)
    } 5000)) { return $false }
    [E2E]::Type($Folder)
    [E2E]::Press($VK.Enter)
    $pattern = '^view: left 1 ' + [regex]::Escape($Folder) + ' sort='
    Wait-Until {
        (Get-ListingView) -cmatch $pattern -and [TanaE2E]::FocusedControl($Window.Handle) -eq $Window.Handle
    } 10000
}

Invoke-Case "14 コピーして貼る 切り取って貼る" {
    $fixture = New-TransferFixture "14"
    $focused = Start-ListingTana $fixture.Src
    Check "14 一覧の窓が前面にある" $focused
    if (-not $focused) { return }
    $window = @(Get-AppWindows)[0]

    [E2E]::Press($VK.A, $VK.Ctrl)
    [E2E]::Press($VK.C, $VK.Ctrl)
    $copied = Wait-Until { (Get-CaseLog) -cmatch ($timePattern + 'clip: set copy 3\r?$') } 10000
    Check "14 srcで3件をコピーする" $copied
    if (-not $copied) { return }

    $opened = Open-TransferFolder $fixture.Dst $window
    Check "14 空のdstを開く" $opened
    if (-not $opened) { return }
    [E2E]::Press($VK.V, $VK.Ctrl)
    $copyDone = 'op: done \d+ copy ok=3 replaced=0 skipped=0 failed=0 canceled=0\r?$'
    $received = Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + $copyDone) -and (Get-ListingView) -cmatch ' rows=sub\|a\.txt\|b\.txt$'
    } 10000
    Check "14 3件のコピーが終わりdstの一覧に3件出る" $received
    if (-not $received) { return }
    foreach ($file in @("a.txt", "b.txt", "sub\c.txt")) {
        $original = Join-Path $fixture.Src $file
        $copy = Join-Path $fixture.Dst $file
        Check "14 srcとdstに$fileが同じ内容で残る" (
            (Test-Path -LiteralPath $original -PathType Leaf) -and (Test-Path -LiteralPath $copy -PathType Leaf) -and
            [IO.File]::ReadAllText($original) -ceq [IO.File]::ReadAllText($copy)
        )
    }

    [E2E]::Press(0x24) # Homeでsubを選び, 1つ下のa.txtへ移る.
    [E2E]::Press($VK.Down)
    $selected = Wait-Until { (Get-ListingView) -cmatch ' sel=a\.txt rows=' } 5000
    Check "14 dstでa.txtを選ぶ" $selected
    if (-not $selected) { return }
    [E2E]::Press($VK.C, $VK.Ctrl)
    $copied = Wait-Until { (Get-CaseLog) -cmatch ($timePattern + 'clip: set copy 1\r?$') } 10000
    Check "14 dstのa.txtをコピーする" $copied
    if (-not $copied) { return }
    [E2E]::Press($VK.V, $VK.Ctrl)
    $duplicate = Join-Path $fixture.Dst "a (2).txt"
    $duplicated = Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + 'op: done \d+ copy ok=1 replaced=0 skipped=0 failed=0 canceled=0\r?$') -and
        (Test-Path -LiteralPath $duplicate -PathType Leaf)
    } 10000
    Check "14 同じフォルダーに貼ると確認画面なしでa (2).txtができる" (
        $duplicated -and [IO.File]::ReadAllText($duplicate) -ceq "source a" -and (Get-CaseLog) -cnotmatch ($timePattern + 'dialog: conflict ')
    )
    if (-not $duplicated) { return }

    $opened = Open-TransferFolder $fixture.Src $window
    $ready = $opened -and (Wait-Until { (Get-ListingView) -cmatch ' rows=sub\|a\.txt\|b\.txt$' } 10000)
    Check "14 srcへ戻り3件が表示される" $ready
    if (-not $ready) { return }
    [E2E]::Press(0x23) # End
    $selected = Wait-Until { (Get-ListingView) -cmatch ' sel=b\.txt rows=' } 5000
    Check "14 srcでb.txtを選ぶ" $selected
    if (-not $selected) { return }
    [E2E]::Press($VK.X, $VK.Ctrl)
    $cut = Wait-Until { (Get-CaseLog) -cmatch ($timePattern + 'clip: set cut 1\r?$') } 10000
    Check "14 b.txtを切り取る" $cut
    if (-not $cut) { return }

    $opened = Open-TransferFolder $fixture.Dst2 $window
    Check "14 空のdst2を開く" $opened
    if (-not $opened) { return }
    [E2E]::Press($VK.V, $VK.Ctrl)
    $source = Join-Path $fixture.Src "b.txt"
    $target = Join-Path $fixture.Dst2 "b.txt"
    $moved = Wait-Until {
        $caseLog = Get-CaseLog
        $caseLog -cmatch ($timePattern + 'op: done \d+ move ok=1 replaced=0 skipped=0 failed=0 canceled=0\r?$') -and
        $caseLog -cmatch ($timePattern + 'status: 1 Moved 1 item to dst2\r?$') -and
        -not (Test-Path -LiteralPath $source) -and (Test-Path -LiteralPath $target -PathType Leaf) -and
        [IO.File]::ReadAllText($target) -ceq "source b"
    } 10000
    Check "14 b.txtがsrcから消えてdst2へ移る" $moved
    if (-not $moved) { return }
    [E2E]::Press($VK.V, $VK.Ctrl)
    Check "14 切り取りを貼り終えるとクリップボードが空になる" (Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + 'clip: empty\r?$')
    } 10000)
} $reset

Invoke-Case "15 パスとしてコピー" {
    $fixture = New-TransferFixture "15"
    $focused = Start-ListingTana $fixture.Src
    Check "15 一覧の窓が前面にある" $focused
    if (-not $focused) { return }

    [E2E]::Press(0x24) # Home
    [E2E]::Press($VK.Down)
    $selected = Wait-Until { (Get-ListingView) -cmatch ' sel=a\.txt rows=' } 5000
    Check "15 a.txtを選ぶ" $selected
    if (-not $selected) { return }
    [E2E]::Press($VK.C, $VK.Ctrl, $VK.Shift)
    $expected = Join-Path $fixture.Src "a.txt"
    Check "15 Ctrl+Shift+Cでa.txtのフルパス1行がクリップボードに入る" (Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + 'clip: path 1\r?$') -and (Get-Clipboard -Raw) -ceq $expected
    } 10000)
} $reset

function Get-TransferTree([string]$Folder) {
    $entries = Get-ChildItem -LiteralPath $Folder -Recurse -Force -ErrorAction Stop | Sort-Object FullName
    ($entries | ForEach-Object {
        $relative = [IO.Path]::GetRelativePath($Folder, $_.FullName)
        if ($_.PSIsContainer) { "$relative\" }
        else { $relative + " " + (Get-FileHash -LiteralPath $_.FullName -ErrorAction Stop).Hash }
    }) -join "`n"
}

Invoke-Case "16 同じ名前のファイル" {
    # 3件目を空のsubにすると, 貼り直しても同名になるのはa.txtとb.txtの2件.
    $fixture = New-TransferFixture "16" -EmptySubfolder
    $year = [DateTime]::Now.Year
    foreach ($name in @("a.txt", "b.txt")) {
        $source = Join-Path $fixture.Src $name
        $target = Join-Path $fixture.Dst $name
        [IO.File]::WriteAllText($target, "old $name")
        [IO.File]::SetLastWriteTime($source, [datetime]::new($year, 12, 8))
        [IO.File]::SetLastWriteTime($target, [datetime]::new($year, 12, 7))
    }
    $focused = Start-ListingTana $fixture.Src
    Check "16 一覧の窓が前面にある" $focused
    if (-not $focused) { return }
    $window = @(Get-AppWindows)[0]
    [E2E]::Press($VK.A, $VK.Ctrl)
    [E2E]::Press($VK.C, $VK.Ctrl)
    $copied = Wait-Until { (Get-CaseLog) -cmatch ($timePattern + 'clip: set copy 3\r?$') } 10000
    Check "16 srcで3件をコピーする" $copied
    if (-not $copied) { return }
    $opened = Open-TransferFolder $fixture.Dst $window
    Check "16 同名の2件があるdstを開く" $opened
    if (-not $opened) { return }

    $dialogTitle = "2 files already exist"
    $conflictPattern = $timePattern + 'dialog: conflict (\d+) 2\r?$'
    foreach ($choice in @("keep", "replace", "skip", "cancel")) {
        $offset = Get-LogEnd
        $before = Get-TransferTree $fixture.Dst
        [E2E]::Press($VK.V, $VK.Ctrl)
        $dialog = Wait-Until {
            (Get-LogFrom $offset) -cmatch $conflictPattern -and
            @(Get-AppWindows | Where-Object { $_.Title -ceq $dialogTitle -and $_.Foreground }).Count -eq 1
        } 10000
        Check "16 $choice の前に同名2件の画面が前面に出る" $dialog
        if (-not $dialog) { return }
        $id = [regex]::Match((Get-LogFrom $offset), $conflictPattern).Groups[1].Value

        switch ($choice) {
            "keep" {
                Save-Screen "16_conflict" | Out-Null
                [E2E]::Press($VK.K, $VK.Alt)
                $result = 'replaced=0 skipped=0 failed=0 canceled=0'
            }
            "replace" {
                [E2E]::Press($VK.R, $VK.Alt)
                $result = 'replaced=2 skipped=0 failed=0 canceled=0'
            }
            "skip" {
                [E2E]::Press($VK.S, $VK.Alt)
                $result = 'replaced=0 skipped=2 failed=0 canceled=0'
            }
            "cancel" {
                [E2E]::Press($VK.Esc)
                $result = 'replaced=0 skipped=0 failed=0 canceled=1'
            }
        }
        $resolved = Wait-Until {
            $caseLog = (Get-LogFrom $offset)
            $caseLog -cmatch ($timePattern + "op: resolve $id $choice\r?$") -and
            $caseLog -cmatch ($timePattern + "op: done $id copy ok=\d+ $result\r?$") -and
            [TanaE2E]::FocusedControl($window.Handle) -eq $window.Handle -and
            @(Get-AppWindows | Where-Object { $_.Title -ceq $dialogTitle }).Count -eq 0
        } 10000
        Check "16 $choice を選ぶと指定の件数で操作が終わる" $resolved
        if (-not $resolved) { return }

        if ($choice -eq "keep") {
            $a = Join-Path $fixture.Dst "a (2).txt"
            $b = Join-Path $fixture.Dst "b (2).txt"
            Check "16 Alt+Kでa (2).txtとb (2).txtができ, 元のa.txtとb.txtが残る" (
                (Test-Path -LiteralPath $a -PathType Leaf) -and (Test-Path -LiteralPath $b -PathType Leaf) -and
                [IO.File]::ReadAllText($a) -ceq "source a" -and [IO.File]::ReadAllText($b) -ceq "source b" -and
                [IO.File]::ReadAllText((Join-Path $fixture.Dst "a.txt")) -ceq "old a.txt" -and
                [IO.File]::ReadAllText((Join-Path $fixture.Dst "b.txt")) -ceq "old b.txt"
            )
        } elseif ($choice -eq "replace") {
            Check "16 Alt+Rでa.txtとb.txtがsrcの内容になる" (
                [IO.File]::ReadAllText((Join-Path $fixture.Dst "a.txt")) -ceq "source a" -and
                [IO.File]::ReadAllText((Join-Path $fixture.Dst "b.txt")) -ceq "source b"
            )
        } else {
            Check "16 $choice の前後でdstの名前と内容に変化がない" ((Get-TransferTree $fixture.Dst) -ceq $before)
        }
    }
} $reset

$progressFixture = Join-Path $env:TEMP "tana-e2e\transfer-17-$PID"
Invoke-Case "17 進み具合の知らせと取り消し" {
    $src = Join-Path $progressFixture "src"
    $dst = Join-Path $progressFixture "dst"
    $big = Join-Path $src "big"
    New-Item -ItemType Directory -Force -Path @($big, $dst) -ErrorAction Stop | Out-Null
    for ($i = 1; $i -le 4; $i++) {
        fsutil file createnew (Join-Path $big "$i.bin") 1073741824 | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "fsutil file createnewで$i.binを作れません" }
    }
    [IO.File]::WriteAllText((Join-Path $src "small.txt"), "small")
    $focused = Start-ListingTana $src
    Check "17 一覧の窓が前面にある" $focused
    if (-not $focused) { return }
    $window = @(Get-AppWindows)[0]
    [E2E]::Press(0x24) # Home
    $selected = Wait-Until { (Get-ListingView) -cmatch ' sel=big rows=' } 5000
    Check "17 1GBのファイルが4つ入ったbigを選ぶ" $selected
    if (-not $selected) { return }
    [E2E]::Press($VK.C, $VK.Ctrl)
    $clipPattern = $timePattern + 'clip: set copy 1\r?$'
    $copied = Wait-Until { (Get-CaseLog) -cmatch $clipPattern } 10000
    Check "17 bigをコピーする" $copied
    if (-not $copied) { return }
    $opened = Open-TransferFolder $dst $window
    Check "17 空のdstを開く" $opened
    if (-not $opened) { return }

    [E2E]::Press($VK.V, $VK.Ctrl)
    $toastPattern = $timePattern + 'toast: show (\d+) cancel=(-?\d+),(-?\d+),(-?\d+),(-?\d+)\r?$'
    $shown = Wait-Until { (Get-CaseLog) -cmatch $toastPattern } 10000
    Check "17 bigを貼ると進み具合の知らせが出る" $shown
    if (-not $shown) { return }
    $toast = [regex]::Match((Get-CaseLog), $toastPattern)
    $id = $toast.Groups[1].Value
    $left = [int]$toast.Groups[2].Value
    $top = [int]$toast.Groups[3].Value
    $right = [int]$toast.Groups[4].Value
    $bottom = [int]$toast.Groups[5].Value
    $hasButton = $left -lt $right -and $top -lt $bottom
    Check "17 Cancelの座標が取れる" $hasButton
    if (-not $hasButton) { return }
    Save-Screen "17_progress" | Out-Null
    [E2E]::Click([int](($left + $right) / 2), [int](($top + $bottom) / 2), $false)

    $canceled = Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + "op: done $id copy ok=\d+ replaced=\d+ skipped=\d+ failed=\d+ canceled=1\r?$")
    } 30000
    Check "17 Cancelをクリックするとbigのコピーが取り消される" $canceled
    if (-not $canceled) { return }
    Check "17 dstに書きかけの一時ファイルが残らない" (
        @(Get-ChildItem -LiteralPath $dst -Recurse -Force -ErrorAction Stop | Where-Object {
            $_.Name -like '.tana-*.tmp' -or (-not $_.PSIsContainer -and $_.Extension -eq '.bin' -and $_.Length -ne 1073741824)
        }).Count -eq 0
    )
    $hidden = Wait-Until { (Get-CaseLog) -cmatch ($timePattern + "toast: hide $id\r?$") } 10000
    Check "17 取り消した操作の知らせが消える" $hidden
    if (-not $hidden) { return }

    $opened = Open-TransferFolder $src $window
    $ready = $opened -and (Wait-Until { (Get-ListingView) -cmatch ' rows=big\|small\.txt$' } 10000)
    Check "17 srcへ戻りsmall.txtが表示される" $ready
    if (-not $ready) { return }
    [E2E]::Press(0x23) # End
    $selected = Wait-Until { (Get-ListingView) -cmatch ' sel=small\.txt rows=' } 5000
    Check "17 small.txtを選ぶ" $selected
    if (-not $selected) { return }
    [E2E]::Press($VK.C, $VK.Ctrl)
    $copied = Wait-Until { [regex]::Matches((Get-CaseLog), $clipPattern).Count -eq 2 } 10000
    Check "17 small.txtをコピーする" $copied
    if (-not $copied) { return }
    $opened = Open-TransferFolder $dst $window
    Check "17 small.txtを貼るdstを開く" $opened
    if (-not $opened) { return }
    $offset = Get-LogEnd
    [E2E]::Press($VK.V, $VK.Ctrl)
    $small = Join-Path $dst "small.txt"
    $finished = Wait-Until {
        (Get-LogFrom $offset) -cmatch ($timePattern + 'op: done \d+ copy ok=1 replaced=0 skipped=0 failed=0 canceled=0\r?$') -and
        (Test-Path -LiteralPath $small -PathType Leaf) -and [IO.File]::ReadAllText($small) -ceq "small"
    } 10000
    Check "17 小さいファイル1つのコピーが終わる" $finished
    if (-not $finished) { return }
    $shown = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'toast: show ') } 600
    Check "17 小さいファイル1つのコピーでは知らせが出ない" (-not $shown)
} {
    & $reset
    if (Test-Path -LiteralPath $progressFixture) {
        Remove-Item -LiteralPath $progressFixture -Force -Recurse -ErrorAction Stop
    }
}

function New-NameFixture([string]$Case) {
    $folder = Join-Path $env:TEMP "tana-e2e\fileops-$Case-$PID"
    New-Item -ItemType Directory -Force -Path $folder -ErrorAction Stop | Out-Null
    return $folder
}

function Wait-NameEdit($Window, [uint32]$Length, [uint32]$Prefix) {
    Wait-Until {
        $edit = [TanaE2E]::FocusedControl($Window.Handle)
        $edit -ne [IntPtr]::Zero -and $edit -ne $Window.Handle -and
        [TanaE2E]::PrefixSelected($edit, $Length, $Prefix)
    } 10000
}

Invoke-Case "18 名前の変更" {
    $folder = New-NameFixture "18"
    $memo = Join-Path $folder "memo.txt"
    $notes = Join-Path $folder "notes.txt"
    [IO.File]::WriteAllText($memo, "memo")
    $selected = (Start-ListingTana $folder "memo.txt") -and
        (Wait-Until { (Get-ListingView) -cmatch ' sel=memo\.txt rows=' })
    Check "18 memo.txtを選んだ状態で一覧が出る" $selected
    if (-not $selected) { return }
    $window = @(Get-AppWindows)[0]

    [E2E]::Press($VK.F2)
    $editing = Wait-NameEdit $window 8 4
    Check "18 F2で名前欄が開き拡張子の手前まで選ばれる" $editing
    if (-not $editing) { return }
    Save-Screen "18_rename_memo" | Out-Null
    [E2E]::Type("notes")
    [E2E]::Press($VK.Enter)
    $renameLine = $timePattern + 'rename: ' + [regex]::Escape($memo) + ' -> notes\.txt\r?$'
    $renamed = Wait-Until {
        (Get-CaseLog) -cmatch $renameLine -and (Get-ListingView) -cmatch ' sel=notes\.txt rows=notes\.txt$' -and
        (Test-Path -LiteralPath $notes -PathType Leaf) -and -not (Test-Path -LiteralPath $memo)
    }
    Check "18 Enterでnotes.txtになり一覧で選ばれる" $renamed
    if (-not $renamed) { return }

    [E2E]::Press($VK.F2)
    $editing = Wait-NameEdit $window 9 5
    Check "18 notes.txtの名前欄が開く" $editing
    if (-not $editing) { return }
    $edit = [TanaE2E]::FocusedControl($window.Handle)
    [E2E]::Type("a:b")
    [E2E]::Press($VK.Enter)
    $reason = [regex]::Escape('A name can''t contain \ / : * ? " < > |')
    $rejected = Wait-Until {
        $lines = Get-CaseLog
        $lines -cmatch ($timePattern + "rename: fail $reason\r?$") -and
        $lines -cmatch ($timePattern + "status: 1 $reason\r?$") -and
        [TanaE2E]::FocusedControl($window.Handle) -eq $edit
    }
    Check "18 a:bは帯に理由が出て名前と入力欄が残る" (
        $rejected -and (Get-ListingView) -cmatch ' sel=notes\.txt rows=notes\.txt$' -and
        (Test-Path -LiteralPath $notes -PathType Leaf)
    )
    if (-not $rejected) { return }
    [E2E]::Press($VK.Esc)
    Check "18 Escで名前を変えずに編集を閉じる" (Wait-Until {
        [TanaE2E]::FocusedControl($window.Handle) -eq $window.Handle -and
        (Get-ListingView) -cmatch ' sel=notes\.txt rows=notes\.txt$'
    })
} $reset

Invoke-Case "19 新しいフォルダー" {
    $folder = New-NameFixture "19"
    [IO.File]::WriteAllText((Join-Path $folder "memo.txt"), "memo")
    $focused = Start-ListingTana $folder
    Check "19 一覧の窓が前面にある" $focused
    if (-not $focused) { return }
    $window = @(Get-AppWindows)[0]
    $newFolder = Join-Path $folder "New folder"
    $proj = Join-Path $folder "proj"

    [E2E]::Press($VK.N, $VK.Ctrl, $VK.Shift)
    $created = (Wait-NameEdit $window 10 10) -and
        (Test-Path -LiteralPath $newFolder -PathType Container) -and
        (Get-ListingView) -cmatch ' sel=New folder rows=' -and
        (Get-CaseLog) -cmatch ($timePattern + 'newfolder: ' + [regex]::Escape($newFolder) + '\r?$')
    Check "19 New folderができて名前全体を編集できる" $created
    if (-not $created) { return }
    [E2E]::Type("proj")
    [E2E]::Press($VK.Enter)
    $renamed = Wait-Until {
        (Get-ListingView) -cmatch ' sel=proj rows=' -and (Test-Path -LiteralPath $proj -PathType Container) -and
        -not (Test-Path -LiteralPath $newFolder)
    }
    Check "19 Enterでprojに変わる" $renamed
    if (-not $renamed) { return }

    foreach ($name in @("New folder", "New folder (2)")) {
        [E2E]::Press($VK.N, $VK.Ctrl, $VK.Shift)
        $made = (Wait-NameEdit $window $name.Length $name.Length) -and
            (Test-Path -LiteralPath (Join-Path $folder $name) -PathType Container)
        Check "19 $name ができて名前全体を編集できる" $made
        if (-not $made) { return }
        [E2E]::Press($VK.Enter)
        $closed = Wait-Until { [TanaE2E]::FocusedControl($window.Handle) -eq $window.Handle }
        Check "19 Enterで元の名前のまま編集が閉じる" $closed
        if (-not $closed) { return }
    }
    Check "19 New folderとNew folder (2)が両方残る" (
        (Test-Path -LiteralPath $newFolder -PathType Container) -and
        (Test-Path -LiteralPath (Join-Path $folder "New folder (2)") -PathType Container)
    )
} $reset

Invoke-Case "20 ごみ箱へ" {
    $folder = New-NameFixture "20"
    $notes = Join-Path $folder "notes.txt"
    foreach ($name in @("a.txt", "notes.txt", "tail.txt")) {
        [IO.File]::WriteAllText((Join-Path $folder $name), $name)
    }
    $selected = (Start-ListingTana $folder "notes.txt") -and
        (Wait-Until { (Get-ListingView) -cmatch ' sel=notes\.txt rows=a\.txt\|notes\.txt\|tail\.txt$' })
    Check "20 notes.txtを選んだ状態で一覧が出る" $selected
    if (-not $selected) { return }
    $recycleLine = $timePattern + 'recycle: 1 items ok=1 failed=0\r?$'
    [E2E]::Press($VK.Delete)
    $recycled = Wait-Until {
        -not (Test-Path -LiteralPath $notes) -and
        (Get-CaseLog) -cmatch $recycleLine -and
        (Get-CaseLog) -cmatch ($timePattern + 'status: 1 Moved 1 item to the Recycle Bin\r?$') -and
        (Get-ListingView) -cmatch ' sel=tail\.txt rows=a\.txt\|tail\.txt$'
    }
    Check "20 Delでnotes.txtがごみ箱へ移り次の行を選ぶ" $recycled
    if (-not $recycled) { return }
    $before = (Get-CaseLog).Length
    $a = Join-Path $folder "a.txt"
    $tail = Join-Path $folder "tail.txt"
    $bothPresentBeforeShiftDelete = (Test-Path -LiteralPath $a -PathType Leaf) -and
        (Test-Path -LiteralPath $tail -PathType Leaf)
    [E2E]::Press($VK.Delete, $VK.Shift)
    [E2E]::Press(0x24) # Homeで次の入力まで処理されたことを確かめる.
    $handled = Wait-Until { (Get-ListingView) -cmatch ' sel=a\.txt rows=a\.txt\|tail\.txt$' }
    $unexpected = Wait-Until {
        -not (Test-Path -LiteralPath $a -PathType Leaf) -or
        -not (Test-Path -LiteralPath $tail -PathType Leaf) -or
        ((Get-CaseLog).Substring($before) -cmatch ($timePattern + 'recycle: '))
    } 1500
    Check "20 Shift+Delではファイルが残りごみ箱のログも増えない" (
        $bothPresentBeforeShiftDelete -and $handled -and -not $unexpected -and
        (Test-Path -LiteralPath $a -PathType Leaf) -and
        (Test-Path -LiteralPath $tail -PathType Leaf) -and
        -not ((Get-CaseLog).Substring($before) -cmatch ($timePattern + 'recycle: '))
    )
} $reset

Invoke-Case "21 元に戻す" {
    # ケース20と同じ操作をここでも行い, 21だけでも実行できるようにする.
    $fixture = New-TransferFixture "21"
    $memo = Join-Path $fixture.Src "memo.txt"
    $notes = Join-Path $fixture.Src "notes.txt"
    $target = Join-Path $fixture.Dst "memo.txt"
    [IO.File]::WriteAllText($memo, "memo")
    $selected = (Start-ListingTana $fixture.Src "memo.txt") -and
        (Wait-Until { (Get-ListingView) -cmatch ' sel=memo\.txt rows=' })
    Check "21 一覧でmemo.txtが選ばれる" $selected
    if (-not $selected) { return }
    $window = @(Get-AppWindows)[0]
    [E2E]::Press($VK.F2)
    $editing = Wait-NameEdit $window 8 4
    Check "21 memo.txtを編集できる" $editing
    if (-not $editing) { return }
    [E2E]::Type("notes")
    [E2E]::Press($VK.Enter)
    $renamed = Wait-Until {
        (Get-ListingView) -cmatch ' sel=notes\.txt rows=' -and (Test-Path -LiteralPath $notes -PathType Leaf)
    }
    Check "21 notes.txtに名前を変える" $renamed
    if (-not $renamed) { return }
    [E2E]::Press($VK.Delete)
    $recycled = Wait-Until {
        -not (Test-Path -LiteralPath $notes) -and
        (Get-CaseLog) -cmatch ($timePattern + 'status: 1 Moved 1 item to the Recycle Bin\r?$')
    }
    Check "21 notes.txtをごみ箱へ移す" $recycled
    if (-not $recycled) { return }

    [E2E]::Press($VK.Z, $VK.Ctrl)
    $restored = Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + 'undo: recycle \d+\r?$') -and
        (Get-CaseLog) -cmatch ($timePattern + 'status: 1 Undid: restored notes\.txt from the Recycle Bin\r?$') -and
        (Test-Path -LiteralPath $notes -PathType Leaf)
    }
    Check "21 Ctrl+Zでごみ箱からnotes.txtが戻る" $restored
    if (-not $restored) { return }
    [E2E]::Press($VK.Z, $VK.Ctrl)
    $restored = Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + 'undo: rename \d+\r?$') -and
        (Get-CaseLog) -cmatch ($timePattern + 'status: 1 Undid: renamed notes\.txt back to memo\.txt\r?$') -and
        (Get-ListingView) -cmatch ' rows=sub\|a\.txt\|b\.txt\|memo\.txt$' -and
        (Test-Path -LiteralPath $memo -PathType Leaf) -and -not (Test-Path -LiteralPath $notes)
    }
    Check "21 次のCtrl+Zでmemo.txtに戻る" $restored
    if (-not $restored) { return }

    [E2E]::Press(0x23) # End
    $selected = Wait-Until { (Get-ListingView) -cmatch ' sel=memo\.txt rows=' }
    Check "21 srcのmemo.txtを選ぶ" $selected
    if (-not $selected) { return }
    [E2E]::Press($VK.X, $VK.Ctrl)
    $cut = Wait-Until { (Get-CaseLog) -cmatch ($timePattern + 'clip: set cut 1\r?$') }
    Check "21 memo.txtを切り取る" $cut
    if (-not $cut) { return }
    $opened = Open-TransferFolder $fixture.Dst $window
    Check "21 dstを開く" $opened
    if (-not $opened) { return }
    [E2E]::Press($VK.V, $VK.Ctrl)
    $moved = Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + 'status: 1 Moved 1 item to dst\r?$') -and
        (Test-Path -LiteralPath $target -PathType Leaf) -and -not (Test-Path -LiteralPath $memo)
    }
    Check "21 貼り付けでmemo.txtがdstに移る" $moved
    if (-not $moved) { return }
    $moveId = [regex]::Match((Get-CaseLog), ($timePattern + 'op: done (\d+) move ok=1 ')).Groups[1].Value
    [E2E]::Press($VK.Z, $VK.Ctrl)
    $restored = Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + "undo: move $moveId\r?$") -and
        (Get-CaseLog) -cmatch ($timePattern + 'status: 1 Undid: moved memo\.txt back to src\r?$') -and
        (Test-Path -LiteralPath $memo -PathType Leaf) -and -not (Test-Path -LiteralPath $target)
    }
    Check "21 Ctrl+Zで移動元のsrcに戻る" $restored
    if (-not $restored) { return }

    $opened = Open-TransferFolder $fixture.Src $window
    $ready = $opened -and (Wait-Until { (Get-ListingView) -cmatch ' rows=sub\|a\.txt\|b\.txt\|memo\.txt$' })
    Check "21 srcを開き直すとmemo.txtが出る" $ready
    if (-not $ready) { return }
    [E2E]::Press(0x23)
    $selected = Wait-Until { (Get-ListingView) -cmatch ' sel=memo\.txt rows=' }
    Check "21 コピーするmemo.txtを選ぶ" $selected
    if (-not $selected) { return }
    [E2E]::Press($VK.C, $VK.Ctrl)
    $copied = Wait-Until { (Get-CaseLog) -cmatch ($timePattern + 'clip: set copy 1\r?$') }
    Check "21 memo.txtをコピーする" $copied
    if (-not $copied) { return }
    $opened = Open-TransferFolder $fixture.Dst $window
    Check "21 コピー先のdstを開く" $opened
    if (-not $opened) { return }
    [E2E]::Press($VK.V, $VK.Ctrl)
    $pasted = Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + 'status: 1 Copied 1 item to dst\r?$') -and
        (Test-Path -LiteralPath $target -PathType Leaf) -and (Test-Path -LiteralPath $memo -PathType Leaf)
    }
    Check "21 貼り付けでsrcとdstにmemo.txtがある" $pasted
    if (-not $pasted) { return }
    $copyId = [regex]::Match((Get-CaseLog), ($timePattern + 'op: done (\d+) copy ok=1 ')).Groups[1].Value
    [E2E]::Press($VK.Z, $VK.Ctrl)
    $restored = Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + "undo: copy $copyId\r?$") -and
        (Get-CaseLog) -cmatch ($timePattern + 'status: 1 Undid: copy to dst \(1 items to the Recycle Bin\)\r?$') -and
        -not (Test-Path -LiteralPath $target) -and (Test-Path -LiteralPath $memo -PathType Leaf)
    }
    Check "21 Ctrl+Zでコピーした方だけが消える" $restored
    if (-not $restored) { return }

    [IO.File]::WriteAllText($target, "old memo")
    [E2E]::Press($VK.V, $VK.Ctrl)
    $conflict = Wait-Until {
        @(Get-AppWindows | Where-Object { $_.Title -ceq "1 file already exists" -and $_.Foreground }).Count -eq 1
    }
    Check "21 同じ名前のファイルを貼ると確認画面が出る" $conflict
    if (-not $conflict) { return }
    [E2E]::Press($VK.R, $VK.Alt)
    $replaced = Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + 'op: done \d+ copy ok=1 replaced=1 skipped=0 failed=0 canceled=0\r?$') -and
        [TanaE2E]::FocusedControl($window.Handle) -eq $window.Handle -and
        [IO.File]::ReadAllText($target) -ceq "memo"
    }
    Check "21 Alt+Rでdstのmemo.txtを置き換える" $replaced
    if (-not $replaced) { return }
    [E2E]::Press($VK.Z, $VK.Ctrl)
    $unavailable = Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + 'undo: unavailable replaced\r?$') -and
        (Get-CaseLog) -cmatch ($timePattern + 'status: 1 Undo is not available: files were replaced\r?$')
    }
    Check "21 Ctrl+Zで置き換えを戻せないと帯に出る" $unavailable
    if (-not $unavailable) { return }
    [E2E]::Press($VK.Z, $VK.Ctrl)
    Check "21 記録を使い切るとundo: emptyになる" (Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + 'undo: empty\r?$') -and
        (Get-CaseLog) -cmatch ($timePattern + 'status: 1 Nothing to undo\r?$')
    })
} $reset

function Get-DragRows([string]$Folder) {
    $pattern = $timePattern + 'view: left \d+ ' + [regex]::Escape($Folder) + ' sort=[^\r\n]* rows=([^\r\n]*)\r?$'
    $views = [regex]::Matches((Get-CaseLog), $pattern)
    if ($views.Count -gt 0) { return $views[$views.Count - 1].Groups[1].Value }
    return ""
}

Invoke-Case "22 窓の間でファイルをドラッグする" {
    $fixture = Join-Path $env:TEMP "tana-e2e\drag-$PID"
    $src = Join-Path $fixture "dsrc"
    $dst = Join-Path $fixture "ddst"
    $inner = Join-Path $dst "inner"
    New-Item -ItemType Directory -Force -Path @($src, $inner) -ErrorAction Stop | Out-Null
    foreach ($name in @("x.txt", "y.txt", "z.txt")) {
        [IO.File]::WriteAllText((Join-Path $src $name), $name)
    }
    $ready = Start-ListingTana $src
    Check "22 dsrcの窓を開く" $ready
    if (-not $ready) { return }
    Start-Process -FilePath (Resolve-Path $Exe).Path -ArgumentList ('"{0}"' -f $dst)
    $ready = Wait-Until {
        @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaWindow" }).Count -eq 2 -and
        (Get-DragRows $src) -ceq 'x.txt|y.txt|z.txt' -and (Get-DragRows $dst) -ceq 'inner'
    }
    Check "22 dsrcとddstの一覧を読む" $ready
    if (-not $ready) { return }

    $left = Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaWindow" -and $_.Title -ceq "dsrc" }
    $right = Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaWindow" -and $_.Title -ceq "ddst" }
    $screen = [E2E]::VirtualScreen()
    $width = [int][Math]::Floor(($screen[2] - 48) / 2)
    $height = [Math]::Min(440, $screen[3] - 80)
    $leftX = $screen[0] + 12
    $top = $screen[1] + 24
    $placed = $null -ne $left -and $null -ne $right -and
        [TanaE2E]::SetWindowPos($left.Handle, [IntPtr]::Zero, $leftX, $top, $width, $height, 0x14) -and
        [TanaE2E]::SetWindowPos($right.Handle, [IntPtr]::Zero, ($leftX + $width + 24), $top, $width, $height, 0x14)
    Check "22 2つの窓を左右に並べる" $placed
    if (-not $placed) { return }

    $ready = Focus-TanaWindow $left
    Check "22 dsrcを前面にする" $ready
    if (-not $ready) { return }
    $blank = [TanaE2E]::ListPoint($right.Handle, 5)
    $dstPattern = [regex]::Escape($dst) + '\r?$'
    [TanaE2E]::DragFile([TanaE2E]::ListPoint($left.Handle, 0), $blank, $screen)
    $moved = Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + 'drag: out 1 effect=move\r?$') -and
        (Get-CaseLog) -cmatch ($timePattern + 'drop: 1 move -> ' + $dstPattern) -and
        (Test-Path -LiteralPath (Join-Path $dst "x.txt") -PathType Leaf) -and
        -not (Test-Path -LiteralPath (Join-Path $src "x.txt")) -and
        (Get-DragRows $src) -ceq 'y.txt|z.txt'
    }
    Check "22 一覧の空いた所へx.txtを移動する" $moved
    if (-not $moved) { return }

    [TanaE2E]::SetCtrl($true)
    try {
        [TanaE2E]::DragFile([TanaE2E]::ListPoint($left.Handle, 0), $blank, $screen)
        $copied = Wait-Until {
            (Get-CaseLog) -cmatch ($timePattern + 'drop: 1 copy -> ' + $dstPattern) -and
            (Test-Path -LiteralPath (Join-Path $src "y.txt") -PathType Leaf) -and
            (Test-Path -LiteralPath (Join-Path $dst "y.txt") -PathType Leaf)
        }
    } finally {
        [TanaE2E]::SetCtrl($false)
    }
    Check "22 Ctrlを押したままy.txtを運ぶと両方に残る" $copied
    if (-not $copied) { return }

    [TanaE2E]::DragFile([TanaE2E]::ListPoint($left.Handle, 1), [TanaE2E]::ListPoint($right.Handle, 0), $screen)
    Check "22 innerの行に落としたz.txtはその中へ移る" (Wait-Until {
        (Get-CaseLog) -cmatch ($timePattern + 'drop: 1 move -> ' + [regex]::Escape($inner) + '\r?$') -and
        (Test-Path -LiteralPath (Join-Path $inner "z.txt") -PathType Leaf) -and
        -not (Test-Path -LiteralPath (Join-Path $src "z.txt")) -and
        -not (Test-Path -LiteralPath (Join-Path $dst "z.txt"))
    })
} $reset

# 棚が見るAPPDATAだけをテスト用に変え, 普段の設定を触らない.
function Start-MenuTana([string]$Case, [switch]$WindowsItems) {
    $fixture = New-NameFixture $Case
    $folder = Join-Path $fixture "list"
    New-Item -ItemType Directory -Force -Path (Join-Path $folder "subfolder") -ErrorAction Stop | Out-Null
    [IO.File]::WriteAllText((Join-Path $folder "memo.txt"), "memo")
    $previousAppData = $env:APPDATA
    try {
        $env:APPDATA = Join-Path $fixture "appdata"
        $settings = Join-Path $env:APPDATA "Tana"
        New-Item -ItemType Directory -Force -Path $settings -ErrorAction Stop | Out-Null
        $config = Join-Path $settings "config.toml"
        if ($WindowsItems) {
            @('[context_menu]', 'windows = ["Open with", "Edit"]') | Set-Content -LiteralPath $config -Encoding utf8
        } elseif (Test-Path -LiteralPath $config) {
            Remove-Item -LiteralPath $config -ErrorAction Stop
        }
        (Start-ListingTana $folder) -and
            (Wait-Until { (Get-ListingView) -cmatch ' rows=subfolder\|memo\.txt$' })
    } finally {
        $env:APPDATA = $previousAppData
    }
}

function Open-TanaContextMenu($Window, [int]$Row, [string]$Pattern) {
    $point = [TanaE2E]::ListPoint($Window.Handle, $Row)
    $offset = Get-LogEnd
    [E2E]::Click($point[0], $point[1], $true)
    Wait-Until {
        [TanaE2E]::ContextMenuOpen($Window.Handle) -and
        (Get-LogFrom $offset) -cmatch ($timePattern + $Pattern)
    }
}

function Close-TanaContextMenu($Window) {
    [E2E]::Press($VK.Esc)
    Wait-Until {
        -not [TanaE2E]::ContextMenuOpen($Window.Handle) -and
        [TanaE2E]::FocusedControl($Window.Handle) -eq $Window.Handle
    }
}

Invoke-Case "23 棚の右クリックメニュー" {
    $ready = Start-MenuTana "23"
    Check "23 設定ファイルなしで一覧を開く" $ready
    if (-not $ready) { return }
    $window = @(Get-AppWindows)[0]
    $fileMenu = 'menu: own=Open\|Copy\|Cut\|Copy path\|Rename\|Delete windows= wait=\d+ms\r?$'
    $folderMenu = 'menu: own=Open\|Open in new window\|Copy\|Cut\|Copy path\|Rename\|Delete windows= wait=\d+ms\r?$'
    $backgroundMenu = 'menu: own=Paste\|New folder windows= wait=\d+ms\r?$'
    $shown = Open-TanaContextMenu $window 1 $fileMenu
    Check "23 memo.txtの項目が指定の順で出る" $shown
    if (-not $shown) { return }
    Save-Screen "23_file_menu"
    $closed = Close-TanaContextMenu $window
    Check "23 Escでファイルのメニューを閉じる" $closed
    if (-not $closed) { return }

    $shown = Open-TanaContextMenu $window 0 $folderMenu
    Check "23 フォルダーではOpen in new windowも出る" $shown
    if (-not $shown) { return }
    $closed = Close-TanaContextMenu $window
    Check "23 Escでフォルダーのメニューを閉じる" $closed
    if (-not $closed) { return }

    $shown = Open-TanaContextMenu $window 3 $backgroundMenu
    Check "23 空いた所ではPasteとNew folderが出る" $shown
    if (-not $shown) { return }
    $closed = Close-TanaContextMenu $window
    Check "23 Escで空いた所のメニューを閉じる" $closed
    if (-not $closed) { return }

    $shown = Open-TanaContextMenu $window 1 $fileMenu
    Check "23 memo.txtのメニューを開き直す" $shown
    if (-not $shown) { return }
    # 右クリックで開いたメニューは何も選んでいない. 1回目の↓で先頭のOpen, 5回目でRenameに移る.
    # メニューはHomeで先頭へ移らない(T6のe2eでHomeの後の4回でCopy pathを選んだ).
    for ($i = 0; $i -lt 5; $i++) { [E2E]::Press($VK.Down) }
    $renameLogOffset = Get-LogEnd
    [E2E]::Press($VK.Enter)
    $editing = Wait-Until {
        $edit = [TanaE2E]::FocusedControl($window.Handle)
        $edit -ne [IntPtr]::Zero -and $edit -ne $window.Handle -and
        [TanaE2E]::PrefixSelected($edit, 8, 4) -and
        (Get-LogFrom $renameLogOffset) -cmatch ($timePattern + 'menu: pick Rename\r?$')
    }
    Check "23 Renameでmemoの名前を選んだEDITが出る" $editing
    if (-not $editing) { return }
    $renameEdit = [TanaE2E]::FocusedControl($window.Handle)
    [E2E]::Press($VK.Esc)
    Check "23 EscでEDITを閉じて一覧に戻る" (Wait-Until {
        (-not [TanaE2E]::IsWindow($renameEdit) -or -not [TanaE2E]::IsWindowVisible($renameEdit)) -and
        [TanaE2E]::FocusedControl($window.Handle) -eq $window.Handle
    })
} $reset

Invoke-Case "24 許可したWindowsのメニュー項目" {
    $ready = Start-MenuTana "24" -WindowsItems
    Check "24 設定ファイルを置いて一覧を開く" $ready
    if (-not $ready) { return }
    $window = @(Get-AppWindows)[0]
    $allowed = '(?:Open with|Edit)[^|\r\n]*?'
    $pattern = 'menu: own=Open\|Copy\|Cut\|Copy path\|Rename\|Delete windows=' +
        $allowed + '(?:\|' + $allowed + ')* wait=\d+ms\r?$'
    $shown = Open-TanaContextMenu $window 1 $pattern
    Check "24 Open withかEditで始まるWindowsの項目だけが1件以上出る" $shown
    if (-not $shown) { return }
    Save-Screen "24_windows_menu"
    Check "24 Escでメニューを閉じる" (Close-TanaContextMenu $window)
} $reset

# config.toml の [favorites] folders を読む. TOMLの文字は '...'(そのまま)と "..."(\ で始まる書き方)の両方がある.
# 棚が書き換えている途中で読めないときは空として扱い, Wait-Until に読み直させる.
function Get-FavoriteFolders([string]$Config) {
    try { $text = [IO.File]::ReadAllText($Config) } catch { return @() }
    $list = [regex]::Match($text, '(?ms)^\s*folders\s*=\s*\[(.*?)\]')
    if (-not $list.Success) { return @() }
    $items = [regex]::Matches($list.Groups[1].Value, "'([^']*)'|`"((?:[^`"\\]|\\.)*)`"")
    @($items | ForEach-Object {
        if ($_.Groups[1].Success) { $_.Groups[1].Value } else { [regex]::Replace($_.Groups[2].Value, '\\(.)', '$1') }
    })
}

function Wait-AddressFocus($Window) {
    Wait-Until {
        $focused = [TanaE2E]::FocusedControl($Window.Handle)
        $focused -ne [IntPtr]::Zero -and $focused -ne $Window.Handle -and [TanaE2E]::AllTextSelected($focused)
    } 5000
}

function Get-ConfirmWindows { @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaConfirm" }) }

Invoke-Case "25 Favorites" {
    $fixture = Join-Path $env:TEMP "tana-e2e\favorites-$PID"
    $fav1 = Join-Path $fixture "fav1"
    $fav2 = Join-Path $fixture "fav2"
    $fav3 = Join-Path $fixture "fav3"
    New-Item -ItemType Directory -Force -Path @($fav1, $fav2, $fav3, $testHome) -ErrorAction Stop | Out-Null
    $appData = Join-Path $fixture "appdata"
    $config = Join-Path $appData "Tana\config.toml"
    # 棚が見るAPPDATAだけをテスト用に変え, 普段の設定を触らない.
    $previousAppData = $env:APPDATA
    try {
        $env:APPDATA = $appData
        $env:TANA_HOME_DIR = $testHome
        $env:TANA_E2E = "1"
        $fav1View = '^view: left 1 ' + [regex]::Escape($fav1) + ' sort='
        Start-App -Exe $Exe -ArgumentList @('"{0}"' -f $fav1) -ReadyWhen {
            @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaWindow" }).Count -eq 1 -and (Get-ListingView) -cmatch $fav1View
        } | Out-Null
    } finally {
        $env:APPDATA = $previousAppData
    }
    $window = @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaWindow" })[0]
    $ready = Focus-TanaWindow $window
    Check "25 fav1の窓が前面にある" $ready
    if (-not $ready) { return }

    $offset = Get-LogEnd
    [E2E]::Press($VK.D, $VK.Ctrl)
    $added = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'fav: add ' + [regex]::Escape($fav1) + '\r?$') }
    Check "25 Ctrl+Dでfav1を足す" $added
    if (-not $added) { return }
    $offset = Get-LogEnd
    [E2E]::Press($VK.D, $VK.Ctrl)
    Check "25 もう一度Ctrl+Dを押すとfav: dupになる" (Wait-Until {
        (Get-LogFrom $offset) -cmatch ($timePattern + 'fav: dup ' + [regex]::Escape($fav1) + '\r?$')
    })

    foreach ($folder in @($fav2, $fav3)) {
        $name = Split-Path -Leaf $folder
        $moved = Open-TransferFolder $folder $window
        Check "25 ${name}へ移る" $moved
        if (-not $moved) { return }
        $offset = Get-LogEnd
        [E2E]::Press($VK.D, $VK.Ctrl)
        $added = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'fav: add ' + [regex]::Escape($folder) + '\r?$') }
        Check "25 Ctrl+Dで${name}を足す" $added
        if (-not $added) { return }
    }

    $offset = Get-LogEnd
    [E2E]::Press($VK.L, $VK.Ctrl)
    $shown = (Wait-AddressFocus $window) -and (Wait-Until {
        (Get-LogFrom $offset) -cmatch ($timePattern + 'favs: show dropdown fav1\|fav2\|fav3\r?$')
    })
    Check "25 Ctrl+Lでパスの欄の下にfav1, fav2, fav3を出す" $shown
    if (-not $shown) { return }
    Save-Screen "25_favorites_dropdown" | Out-Null

    $offset = Get-LogEnd
    [E2E]::Type("fav2")
    $narrowed = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'favs: show dropdown fav2\r?$') }
    Check "25 fav2と打つとfav2だけに絞る" $narrowed
    if (-not $narrowed) { return }

    $offset = Get-LogEnd
    [E2E]::Press($VK.Down)
    [E2E]::Press($VK.Enter)
    $opened = Wait-Until {
        (Get-LogFrom $offset) -cmatch ($timePattern + 'fav: open ' + [regex]::Escape($fav2) + '\r?$') -and
        (Get-ListingView) -cmatch ('^view: left 1 ' + [regex]::Escape($fav2) + ' sort=')
    }
    Check "25 ↓とEnterでfav2へ移る" $opened
    if (-not $opened) { return }

    $offset = Get-LogEnd
    [E2E]::Press($VK.L, $VK.Ctrl)
    if (-not (Wait-AddressFocus $window)) { Check "25 Ctrl+Lでパスの欄へ移る" $false; return }
    [E2E]::Press($VK.Down)
    [E2E]::Press($VK.Down, $VK.Alt)
    $moved = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'fav: move ' + [regex]::Escape($fav1) + ' 0->1\r?$') }
    Check "25 ↓とAlt+↓でfav1を1つ下へ動かす" $moved
    if (-not $moved) { return }
    $reordered = Wait-Until { ((Get-FavoriteFolders $config) -join '|') -ceq (@($fav2, $fav1, $fav3) -join '|') }
    Check "25 config.tomlのfoldersがfav2, fav1, fav3の順になる" $reordered
    if (-not $reordered) { return }

    $removePattern = $timePattern + 'dialog: fav-remove ' + [regex]::Escape($fav2) +
        ' cancel=-?\d+,-?\d+,-?\d+,-?\d+ remove=(-?\d+),(-?\d+),(-?\d+),(-?\d+)\r?$'
    $offset = Get-LogEnd
    [E2E]::Press($VK.L, $VK.Ctrl)
    if (-not (Wait-AddressFocus $window)) { Check "25 もう一度Ctrl+Lでパスの欄へ移る" $false; return }
    $edit = [TanaE2E]::FocusedControl($window.Handle)
    [E2E]::Press($VK.Down)
    [E2E]::Press($VK.Delete)
    $asked = Wait-Until {
        (Get-LogFrom $offset) -cmatch $removePattern -and
        @(Get-ConfirmWindows | Where-Object { $_.Foreground }).Count -eq 1
    }
    Check "25 ↓とDelでfav2を外すかを確かめる画面を出す" $asked
    if (-not $asked) { return }
    Save-Screen "25_favorites_remove" | Out-Null

    $offset = Get-LogEnd
    [E2E]::Press($VK.Esc)
    $kept = Wait-Until {
        (Get-ConfirmWindows).Count -eq 0 -and [TanaE2E]::FocusedControl($window.Handle) -eq $edit
    }
    Start-Sleep -Milliseconds 500
    Check "25 Escでは何も外さない" (
        $kept -and -not ((Get-LogFrom $offset) -cmatch 'fav: remove ') -and
        ((Get-FavoriteFolders $config) -join '|') -ceq (@($fav2, $fav1, $fav3) -join '|')
    )
    if (-not $kept) { return }

    $offset = Get-LogEnd
    [E2E]::Press($VK.Delete)
    $asked = Wait-Until {
        (Get-LogFrom $offset) -cmatch $removePattern -and
        @(Get-ConfirmWindows | Where-Object { $_.Foreground }).Count -eq 1
    }
    Check "25 もう一度Delで確かめる画面を出す" $asked
    if (-not $asked) { return }
    $button = [regex]::Match((Get-LogFrom $offset), $removePattern)
    $x = [int](([int]$button.Groups[1].Value + [int]$button.Groups[3].Value) / 2)
    $y = [int](([int]$button.Groups[2].Value + [int]$button.Groups[4].Value) / 2)
    [E2E]::Click($x, $y, $false)
    $removed = Wait-Until {
        (Get-LogFrom $offset) -cmatch ($timePattern + 'fav: remove ' + [regex]::Escape($fav2) + '\r?$') -and
        ((Get-FavoriteFolders $config) -join '|') -ceq (@($fav1, $fav3) -join '|')
    }
    Check "25 Removeを押すとfav2を外してconfig.tomlから消す" $removed
    if (-not $removed) { return }

    $offset = Get-LogEnd
    $second = Start-Process -FilePath (Resolve-Path $Exe).Path -PassThru
    $column = Wait-Until {
        @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaWindow" }).Count -eq 2 -and
        (Get-LogFrom $offset) -cmatch ($timePattern + 'favs: show column fav1\|fav3\r?$')
    }
    Check "25 引数なしで開いた2つ目の窓は左にFavoritesの欄を出す" $column
    Check "25 2つ目のプロセスは受け渡して正常に終わる" (Wait-Until { $second.HasExited -and $second.ExitCode -eq 0 } 5000)
    if ($column) { Save-Screen "25_favorites_column" | Out-Null }
} $reset

Invoke-Case "26 右の窓" {
    $fixture = Join-Path $env:TEMP "tana-e2e\panes-$PID"
    $left = Join-Path $fixture "left"
    $right = Join-Path $fixture "right"
    $right2 = Join-Path $fixture "right2"
    $appData = Join-Path $fixture "appdata"
    $configDir = Join-Path $appData "Tana"
    New-Item -ItemType Directory -Force -Path @($left, $right, $right2, $configDir) -ErrorAction Stop | Out-Null
    foreach ($name in @("a.txt", "b.txt", "c.txt")) {
        [IO.File]::WriteAllText((Join-Path $left $name), $name)
    }
    $config = @"
[favorites]
folders = ['$right', '$right2']
"@
    [IO.File]::WriteAllText((Join-Path $configDir "config.toml"), $config)
    $previousAppData = $env:APPDATA
    try {
        $env:APPDATA = $appData
        $env:TANA_E2E = "1"
        $leftView = '^view: left 1 ' + [regex]::Escape($left) + ' sort=.* rows=a\.txt\|b\.txt\|c\.txt$'
        Start-App -Exe $Exe -ArgumentList @('"{0}"' -f $left) -ReadyWhen {
            @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaWindow" }).Count -eq 1 -and
            (Get-ListingView) -cmatch $leftView
        } | Out-Null
    } finally {
        $env:APPDATA = $previousAppData
    }
    $window = @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaWindow" })[0]
    $ready = Focus-TanaWindow $window
    Check "26 leftの窓が前面にある" $ready
    if (-not $ready) { return }

    $offset = Get-LogEnd
    [E2E]::Press($VK.Tab)
    $buttonPattern = $timePattern + 'pane: buttons send=-?\d+,-?\d+,-?\d+,-?\d+ take=(-?\d+),(-?\d+),(-?\d+),(-?\d+)\r?$'
    $openPattern = $timePattern + 'pane: open right\r?$'
    $favsPattern = $timePattern + 'favs: show right right\|right2\r?$'
    $shown = Wait-Until {
        $lines = Get-LogFrom $offset
        $lines -cmatch $openPattern -and $lines -cmatch $favsPattern -and $lines -cmatch $buttonPattern
    }
    Check "26 Tabで右の窓とFavoritesを出し, 矢印の座標を記録する" $shown
    if (-not $shown) { return }
    Save-Screen "26_right_favorites" | Out-Null
    $take = [regex]::Match((Get-LogFrom $offset), $buttonPattern)
    $buttonPresent = $take.Success -and
        [int]$take.Groups[1].Value -lt [int]$take.Groups[3].Value -and
        [int]$take.Groups[2].Value -lt [int]$take.Groups[4].Value
    Check "26 ←の座標からボタンの中央を取れる" $buttonPresent
    if (-not $buttonPresent) { return }
    $takeX = [int](([int]$take.Groups[1].Value + [int]$take.Groups[3].Value) / 2)
    $takeY = [int](([int]$take.Groups[2].Value + [int]$take.Groups[4].Value) / 2)

    $offset = Get-LogEnd
    [E2E]::Press($VK.Enter)
    $opened = Wait-Until {
        (Get-LogFrom $offset) -cmatch ($timePattern + 'pane: right ' + [regex]::Escape($right) + '\r?$')
    }
    Check "26 Enterで右の窓にrightを開く" $opened
    if (-not $opened) { return }

    $offset = Get-LogEnd
    [E2E]::Press($VK.Tab)
    $focused = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'pane: focus left\r?$') }
    Check "26 Tabで左の一覧へ移る" $focused
    if (-not $focused) { return }

    [E2E]::Press(0x24) # Home
    $selected = Wait-Until { (Get-ListingView) -cmatch ' sel=a\.txt rows=' }
    Check "26 左の一覧でa.txtを選ぶ" $selected
    if (-not $selected) { return }
    $offset = Get-LogEnd
    [E2E]::Press($VK.Right, $VK.Ctrl)
    $leftA = Join-Path $left "a.txt"
    $rightA = Join-Path $right "a.txt"
    $copied = Wait-Until {
        $lines = Get-LogFrom $offset
        $lines -cmatch ($timePattern + 'pane: send right 1 copy\r?$') -and
        $lines -cmatch ($timePattern + 'op: done \d+ copy ok=1 replaced=0 skipped=0 failed=0 canceled=0\r?$') -and
        (Test-Path -LiteralPath $rightA -PathType Leaf) -and (Test-Path -LiteralPath $leftA -PathType Leaf)
    }
    Check "26 Ctrl+→でrightにa.txtをコピーし, leftにも残す" $copied
    if (-not $copied) { return }

    [E2E]::Press(0x24) # Home
    [E2E]::Press($VK.Down)
    $selected = Wait-Until { (Get-ListingView) -cmatch ' sel=b\.txt rows=' }
    Check "26 左の一覧でb.txtを選ぶ" $selected
    if (-not $selected) { return }
    $offset = Get-LogEnd
    [E2E]::Press($VK.Right, $VK.Ctrl, $VK.Shift)
    $moved = Wait-Until {
        (Get-LogFrom $offset) -cmatch ($timePattern + 'pane: send right 1 move\r?$') -and
        (Test-Path -LiteralPath (Join-Path $right "b.txt") -PathType Leaf) -and
        -not (Test-Path -LiteralPath (Join-Path $left "b.txt"))
    }
    Check "26 Ctrl+Shift+→でb.txtをrightへ移す" $moved
    if (-not $moved) { return }

    $offset = Get-LogEnd
    [E2E]::Press($VK.Tab)
    $focused = Wait-Until {
        (Get-LogFrom $offset) -cmatch ($timePattern + 'pane: focus right\r?$') -and
        (Get-ListingView right) -cmatch ' rows=a\.txt\|b\.txt$'
    }
    Check "26 Tabで右の一覧へ移り, コピーと移動の結果が一覧に出る" $focused
    if (-not $focused) { return }
    # 左で送った操作は左の欄の記録なので, 右の欄でCtrl+Zを押しても戻らない(F108).
    $offset = Get-LogEnd
    [E2E]::Press($VK.Z, $VK.Ctrl)
    $kept = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'status: \d+ Nothing to undo\r?$') }
    Check "26 右の欄でCtrl+Zを押しても左で送ったコピーと移動は戻らない" (
        $kept -and (Test-Path -LiteralPath (Join-Path $right "b.txt") -PathType Leaf) -and
        (Test-Path -LiteralPath (Join-Path $right "a.txt") -PathType Leaf) -and
        (Get-LogFrom $offset) -cnotmatch ($timePattern + 'undo: (copy|move) ')
    )

    [E2E]::Press(0x24) # Home
    $selected = Wait-Until { (Get-ListingView right) -cmatch ' sel=a\.txt rows=' }
    Check "26 右の一覧でa.txtを選ぶ" $selected
    if (-not $selected) { return }
    $rightListHandle = [TanaE2E]::FocusedControl($window.Handle)
    $offset = Get-LogEnd
    [E2E]::Click($takeX, $takeY, $false)
    $conflictPattern = $timePattern + 'dialog: conflict (\d+) 1\r?$'
    $dialog = Wait-Until {
        $lines = Get-LogFrom $offset
        $lines -cmatch ($timePattern + 'pane: send left 1 copy\r?$') -and
        $lines -cmatch $conflictPattern -and
        @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaConflict" -and $_.Foreground }).Count -eq 1
    }
    Check "26 ←をクリックするとa.txtの同名確認が前面に出る" $dialog
    if (-not $dialog) { return }
    $id = [regex]::Match((Get-LogFrom $offset), $conflictPattern).Groups[1].Value

    $offset = Get-LogEnd
    [E2E]::Press($VK.Esc)
    $canceled = Wait-Until {
        (Get-LogFrom $offset) -cmatch ($timePattern + "op: resolve $id cancel\r?$") -and
        @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaConflict" }).Count -eq 0 -and
        @(Get-AppWindows | Where-Object { $_.Handle -eq $window.Handle -and $_.Foreground }).Count -eq 1 -and
        [TanaE2E]::FocusedControl($window.Handle) -eq $rightListHandle
    }
    Check "26 Escで取り込みを取りやめる" $canceled
    if (-not $canceled) { return }

    $offset = Get-LogEnd
    [E2E]::Press($VK.Esc)
    $closed = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'pane: close right\r?$') }
    Check "26 右の一覧でEscを押すと右の窓が閉じる" $closed
    if (-not $closed) { return }

    $offset = Get-LogEnd
    [E2E]::Press($VK.Tab)
    Check "26 開き直した右の窓はFavoritesから始まる" (Wait-Until {
        $lines = Get-LogFrom $offset
        $lines -cmatch $openPattern -and $lines -cmatch $favsPattern
    })
} $reset

Invoke-Case "27 ポケット" {
    $fixture = Join-Path $env:TEMP "tana-e2e\pocket-$PID"
    $p1 = Join-Path $fixture "p1"
    $p2 = Join-Path $fixture "p2"
    $p3 = Join-Path $fixture "p3"
    $p4 = Join-Path $fixture "p4"
    $sub = Join-Path $p1 "sub"
    $appData = Join-Path $fixture "appdata"
    $configDir = Join-Path $appData "Tana"
    New-Item -ItemType Directory -Force -Path @($sub, $p2, $p3, $p4, $configDir) -ErrorAction Stop | Out-Null
    $x = Join-Path $p1 "x.txt"
    $y = Join-Path $p1 "y.txt"
    [IO.File]::WriteAllText($x, "x")
    [IO.File]::WriteAllText($y, "y")
    [IO.File]::WriteAllText((Join-Path $sub "z.txt"), "z")
    [IO.File]::WriteAllText((Join-Path $configDir "config.toml"), @"
[favorites]
folders = ['$p2']
"@)
    $previousAppData = $env:APPDATA
    try {
        $env:APPDATA = $appData
        $focused = Start-ListingTana $p1 "x.txt"
    } finally {
        $env:APPDATA = $previousAppData
    }
    $selected = $focused -and (Wait-Until { (Get-ListingView) -cmatch ' sel=x\.txt rows=sub\|x\.txt\|y\.txt$' })
    Check "27 p1の窓が前面にありx.txtを選んでいる" $selected
    if (-not $selected) { return }
    $window = @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaWindow" })[0]

    $offset = Get-LogEnd
    [E2E]::Press($VK.P, $VK.Ctrl)
    $added = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'pocket: add 1 dup=0 total=1\r?$') }
    Check "27 Ctrl+Pでx.txtを入れる" $added
    if (-not $added) { return }

    $offset = Get-LogEnd
    [E2E]::Press($VK.P, $VK.Ctrl)
    $duplicate = Wait-Until {
        $lines = Get-LogFrom $offset
        $lines -cmatch ($timePattern + 'pocket: add 0 dup=1 total=1\r?$') -and
        $lines -cmatch ($timePattern + 'status: 1 Already in Pocket\r?$')
    }
    Check "27 同じx.txtを入れると件数は変わらず帯にAlready in Pocketが出る" $duplicate
    if (-not $duplicate) { return }

    [E2E]::Press(0x24) # Home
    $selected = Wait-Until { (Get-ListingView) -cmatch ' sel=sub rows=' }
    Check "27 フォルダーsubを選ぶ" $selected
    if (-not $selected) { return }
    [E2E]::Press($VK.P, $VK.Ctrl)
    $added = Wait-Until { (Get-CaseLog) -cmatch ($timePattern + 'pocket: add 1 dup=0 total=2\r?$') }
    Check "27 Ctrl+Pでsubを入れる" $added
    if (-not $added) { return }

    [E2E]::Press(0x23) # End
    $selected = Wait-Until { (Get-ListingView) -cmatch ' sel=y\.txt rows=' }
    Check "27 y.txtを選ぶ" $selected
    if (-not $selected) { return }
    $checkOffset = Get-LogEnd
    [E2E]::Press($VK.P, $VK.Ctrl)
    $added = Wait-Until {
        $lines = Get-LogFrom $checkOffset
        $lines -cmatch ($timePattern + 'pocket: add 1 dup=0 total=3\r?$')
    }
    Check "27 Ctrl+Pでy.txtを入れる" $added
    if (-not $added) { return }
    $checked = Wait-Until { (Get-LogFrom $checkOffset) -cmatch ($timePattern + 'pocket: check complete ' + [regex]::Escape($y) + '\r?$') }
    Check "27 y.txtを入れた後の確認が終わる" $checked
    if (-not $checked) { return }
    Remove-Item -LiteralPath $y -ErrorAction Stop

    $opened = Open-TransferFolder $p3 $window
    Check "27 左に空のp3を開く" $opened
    if (-not $opened) { return }
    $offset = Get-LogEnd
    [E2E]::Press($VK.Tab)
    $chooser = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'favs: show right p2\r?$') }
    Check "27 Tabで右にFavoritesのp2を出す" $chooser
    if (-not $chooser) { return }
    [E2E]::Press($VK.Enter)
    $opened = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'pane: right ' + [regex]::Escape($p2) + '\r?$') }
    Check "27 Enterで右にp2を開く" $opened
    if (-not $opened) { return }

    $offset = Get-LogEnd
    $clearPattern = $timePattern + 'pane: buttons [^\r\n]+ clear=(-?\d+),(-?\d+),(-?\d+),(-?\d+)\r?$'
    $missingOffset = Get-LogEnd
    [E2E]::Press($VK.Tab, $VK.Ctrl)
    $missing = Wait-Until {
        $lines = Get-LogFrom $offset
        (Get-LogFrom $missingOffset) -cmatch ($timePattern + 'pocket: missing ' + [regex]::Escape($y) + ' 1\r?$') -and
        $lines -cmatch ($timePattern + 'view: pocket rows=x\.txt\|sub\|y\.txt missing=y\.txt moved=\r?$') -and
        $lines -cmatch $clearPattern
    }
    Check "27 Pocketを出すと元から消したy.txtにNot foundの印が付く" $missing
    if (-not $missing) { return }
    $clear = [regex]::Match((Get-LogFrom $offset), $clearPattern)
    Save-Screen "27_pocket_missing" | Out-Null

    $offset = Get-LogEnd
    [E2E]::Press($VK.A, $VK.Ctrl)
    [E2E]::Press($VK.Left, $VK.Ctrl)
    $copied = Wait-Until {
        $lines = Get-LogFrom $offset
        $lines -cmatch ($timePattern + 'pocket: paste 2 copy -> ' + [regex]::Escape($p3) + '\r?$') -and
        $lines -cmatch ($timePattern + 'op: done \d+ copy ok=2 replaced=0 skipped=0 failed=0 canceled=0\r?$') -and
        (Test-Path -LiteralPath (Join-Path $p3 "x.txt") -PathType Leaf) -and
        (Test-Path -LiteralPath (Join-Path $p3 "sub\z.txt") -PathType Leaf)
    }
    Check "27 Ctrl+AとCtrl+←でx.txtとsubの中身をp3へコピーしy.txtを飛ばす" (
        $copied -and -not (Test-Path -LiteralPath (Join-Path $p3 "y.txt"))
    )
    if (-not $copied) { return }

    [E2E]::Press($VK.Tab)
    $opened = Open-TransferFolder $p2 $window
    Check "27 左にp2を開く" $opened
    if (-not $opened) { return }
    $offset = Get-LogEnd
    [E2E]::Press($VK.Tab)
    $rightFocused = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'pane: focus right\r?$') }
    Check "27 ポケットにフォーカスを戻す" $rightFocused
    if (-not $rightFocused) { return }
    [E2E]::Press(0x24) # Home. 最初に入れたx.txtを選ぶ.
    [E2E]::Press($VK.Left, $VK.Ctrl, $VK.Shift)
    $movedX = Join-Path $p2 "x.txt"
    $movePattern = $timePattern + 'pocket: moved ' + [regex]::Escape($x) + ' -> ' + [regex]::Escape($movedX) + '\r?$'
    $moved = Wait-Until {
        $lines = Get-LogFrom $offset
        $move = [regex]::Match($lines, $movePattern)
        $move.Success -and
        $lines.Substring($move.Index + $move.Length) -cmatch ($timePattern + 'view: pocket rows=x\.txt\|sub\|y\.txt missing=y\.txt moved=x\.txt\r?$') -and
        (Test-Path -LiteralPath $movedX -PathType Leaf) -and -not (Test-Path -LiteralPath $x)
    }
    Check "27 Ctrl+Shift+←でx.txtをp2へ移しPocketも移動先を指す" $moved
    if (-not $moved) { return }
    # 移動を元に戻すと, ポケットの場所も元に戻り, (moved)の印が外れる(F107, F111). 確かめたら移し直して続ける.
    $offset = Get-LogEnd
    [E2E]::Press($VK.Z, $VK.Ctrl)
    $undoPattern = $timePattern + 'pocket: moved ' + [regex]::Escape($movedX) + ' -> ' + [regex]::Escape($x) + '\r?$'
    $undone = Wait-Until {
        $lines = Get-LogFrom $offset
        $back = [regex]::Match($lines, $undoPattern)
        $back.Success -and
        $lines.Substring($back.Index + $back.Length) -cmatch ($timePattern + 'view: pocket rows=x\.txt\|sub\|y\.txt missing=y\.txt moved=\r?$') -and
        (Test-Path -LiteralPath $x -PathType Leaf) -and -not (Test-Path -LiteralPath $movedX)
    }
    Check "27 Ctrl+Zで移動を戻すとPocketも元の場所を指し(moved)が外れる" $undone
    if (-not $undone) { return }
    $offset = Get-LogEnd
    [E2E]::Press(0x24) # Home
    [E2E]::Press($VK.Left, $VK.Ctrl, $VK.Shift)
    $movedAgain = Wait-Until {
        $lines = Get-LogFrom $offset
        $move = [regex]::Match($lines, $movePattern)
        $move.Success -and
        $lines.Substring($move.Index + $move.Length) -cmatch ($timePattern + 'view: pocket rows=x\.txt\|sub\|y\.txt missing=y\.txt moved=x\.txt\r?$') -and
        (Test-Path -LiteralPath $movedX -PathType Leaf)
    }
    Check "27 もう一度Ctrl+Shift+←でx.txtをp2へ移す" $movedAgain
    if (-not $movedAgain) { return }
    # 裏のフォルダーにx.txtが増えても, ポケットを出したままなら同じ行を描き直さない.
    $offset = Get-LogEnd
    Start-Sleep -Seconds 2
    $pocketViews = [regex]::Matches((Get-LogFrom $offset), $timePattern + 'view: pocket ').Count
    Check "27 ポケットを出したまま2秒待ってもview: pocketの追加は1行以下" ($pocketViews -le 1)
    Save-Screen "27_pocket_moved" | Out-Null

    [E2E]::Press($VK.Tab)
    $opened = Open-TransferFolder $p4 $window
    Check "27 左に空のp4を開く" $opened
    if (-not $opened) { return }
    $offset = Get-LogEnd
    [E2E]::Press($VK.V, $VK.Ctrl, $VK.Shift)
    $copied = Wait-Until {
        $lines = Get-LogFrom $offset
        $lines -cmatch ($timePattern + 'pocket: paste 2 copy -> ' + [regex]::Escape($p4) + '\r?$') -and
        $lines -cmatch ($timePattern + 'op: done \d+ copy ok=2 replaced=0 skipped=0 failed=0 canceled=0\r?$') -and
        (Test-Path -LiteralPath (Join-Path $p4 "x.txt") -PathType Leaf) -and
        (Test-Path -LiteralPath (Join-Path $p4 "sub\z.txt") -PathType Leaf)
    }
    Check "27 Ctrl+Shift+Vで移動後のx.txtとsubの中身をp4へコピーする" (
        $copied -and -not (Test-Path -LiteralPath (Join-Path $p4 "y.txt"))
    )
    if (-not $copied) { return }

    $offset = Get-LogEnd
    [E2E]::Press($VK.Tab)
    $rightFocused = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'pane: focus right\r?$') }
    Check "27 Delを送る前にポケットにフォーカスを戻す" $rightFocused
    if (-not $rightFocused) { return }
    [E2E]::Press(0x24) # Home
    [E2E]::Press($VK.Delete)
    $removed = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'pocket: remove 1 total=2\r?$') }
    Check "27 Delでx.txtをPocketから外しファイルは残す" ($removed -and (Test-Path -LiteralPath $movedX -PathType Leaf))
    if (-not $removed) { return }

    $clearX = [int](([int]$clear.Groups[1].Value + [int]$clear.Groups[3].Value) / 2)
    $clearY = [int](([int]$clear.Groups[2].Value + [int]$clear.Groups[4].Value) / 2)
    $offset = Get-LogEnd
    [E2E]::Click($clearX, $clearY, $false)
    Check "27 Clearで確かめずにすべて外す" (Wait-Until {
        $lines = Get-LogFrom $offset
        $lines -cmatch ($timePattern + 'pocket: clear\r?$') -and
        $lines -cmatch ($timePattern + 'view: pocket rows= missing= moved=\r?$')
    })
} $reset

Invoke-Case "28 hikidashiからポケットへ受け取る" {
    $fixture = Join-Path $env:TEMP "tana-e2e\pocket-handover-$PID"
    $appData = Join-Path $fixture "appdata"
    $configDir = Join-Path $appData "Tana"
    New-Item -ItemType Directory -Force -Path $configDir -ErrorAction Stop | Out-Null
    $paths = @(1..5 | ForEach-Object {
        $path = Join-Path $fixture "q$_.txt"
        [IO.File]::WriteAllText($path, "q$_")
        $path
    })
    $config = Join-Path $configDir "config.toml"
    [IO.File]::WriteAllText($config, '[general]' + "`n" + 'language = "en"')
    $previousAppData = $env:APPDATA
    try {
        $env:APPDATA = $appData
        $focused = Start-ListingTana $fixture "q1.txt"
    } finally {
        $env:APPDATA = $previousAppData
    }
    Check "28 最初の窓が前面にある" $focused
    if (-not $focused) { return }

    $offset = Get-LogEnd
    [E2E]::Press($VK.W, $VK.Ctrl)
    $closed = Wait-Until {
        @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaWindow" }).Count -eq 0 -and
        (Get-LogFrom $offset) -cmatch ($timePattern + 'window: close 1\r?$')
    }
    Check "28 窓をすべて閉じてもトレイに残る" ($closed -and -not $script:E2EProc.HasExited)
    if (-not $closed -or $script:E2EProc.HasExited) { return }

    $exePath = (Resolve-Path $Exe).Path
    $offset = Get-LogEnd
    $arguments = @('--pocket') + @($paths[0..2] | ForEach-Object { '"{0}"' -f $_ })
    $second = Start-Process -FilePath $exePath -ArgumentList $arguments -PassThru
    $english = Wait-Until {
        $lines = Get-LogFrom $offset
        $windows = @(Get-AppWindows)
        $second.HasExited -and $second.ExitCode -eq 0 -and
        $lines -cmatch ($timePattern + 'pocket: add 3 dup=0 total=3\r?$') -and
        $lines -cmatch ($timePattern + 'toast: pocket en 3\r?$') -and
        $lines -cnotmatch ($timePattern + 'window: open ') -and
        @($windows | Where-Object { $_.ClassName -ceq "TanaWindow" }).Count -eq 0 -and
        @($windows | Where-Object { $_.ClassName -ceq "TanaTransferToast" -and -not $_.Foreground }).Count -eq 1
    }
    Check "28 3件を入れ棚の窓は開かず英語の知らせが出る" $english
    if (-not $english) { return }
    Save-Screen "28_pocket_toast_en" | Out-Null
    $expired = Wait-Until { @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaTransferToast" }).Count -eq 0 }
    Check "28 英語の知らせが消える" $expired
    if (-not $expired) { return }

    [IO.File]::WriteAllText($config, '[general]' + "`n" + 'language = "ja"')
    $offset = Get-LogEnd
    $second = Start-Process -FilePath $exePath -ArgumentList @('--pocket', ('"{0}"' -f $paths[3])) -PassThru
    $japanese = Wait-Until {
        $lines = Get-LogFrom $offset
        $windows = @(Get-AppWindows)
        $second.HasExited -and $second.ExitCode -eq 0 -and
        $lines -cmatch ($timePattern + 'pocket: add 1 dup=0 total=4\r?$') -and
        $lines -cmatch ($timePattern + 'toast: pocket ja 1\r?$') -and
        $lines -cnotmatch ($timePattern + 'window: open ') -and
        @($windows | Where-Object { $_.ClassName -ceq "TanaWindow" }).Count -eq 0 -and
        @($windows | Where-Object { $_.ClassName -ceq "TanaTransferToast" -and -not $_.Foreground }).Count -eq 1
    }
    Check "28 設定を日本語に直して1件入れると日本語の知らせが出る" $japanese
    if (-not $japanese) { return }
    Save-Screen "28_pocket_toast_ja" | Out-Null
    $expired = Wait-Until { @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaTransferToast" }).Count -eq 0 }
    Check "28 日本語の知らせが消える" $expired
    if (-not $expired) { return }

    $second = Start-Process -FilePath $exePath -ArgumentList ('"{0}"' -f $fixture) -PassThru
    $opened = Wait-Until {
        $second.HasExited -and $second.ExitCode -eq 0 -and
        @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaWindow" }).Count -eq 1
    }
    Check "28 トレイに残った棚の窓を1つ開く" $opened
    if (-not $opened) { return }
    $offset = Get-LogEnd
    $second = Start-Process -FilePath $exePath -ArgumentList @('--pocket', ('"{0}"' -f $paths[4])) -PassThru
    $banner = Wait-Until {
        $lines = Get-LogFrom $offset
        $second.HasExited -and $second.ExitCode -eq 0 -and
        $lines -cmatch ($timePattern + 'pocket: add 1 dup=0 total=5\r?$') -and
        $lines -cmatch ($timePattern + 'status: \d+ Added q5\.txt to Pocket \(5\)\r?$') -and
        $lines -cmatch ($timePattern + 'pocket: notice band\r?$')
    }
    Check "28 窓があれば5件目を入れたことを帯に出す" $banner
    if (-not $banner) { return }
    Check "28 窓があるときは知らせや新しい窓を出さない" (
        (Get-LogFrom $offset) -cnotmatch ($timePattern + '(toast:|window: open )') -and
        @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaWindow" }).Count -eq 1 -and
        @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaTransferToast" }).Count -eq 0
    )
} $reset

Invoke-Case "29 設定" {
    $fixture = Join-Path $env:TEMP "tana-e2e\settings-$PID"
    $appData = Join-Path $fixture "appdata"
    $configDir = Join-Path $appData "Tana"
    New-Item -ItemType Directory -Force -Path $configDir -ErrorAction Stop | Out-Null
    $config = Join-Path $configDir "config.toml"
    $general = '[general]' + "`n" + 'language = "en"' + "`n"
    [IO.File]::WriteAllText($config, $general + 'theme = "auto"')
    $memo = Join-Path $fixture "memo.txt"
    [IO.File]::WriteAllText($memo, "memo")
    $settingsWindows = { Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaSettings" } }
    $sampleWindows = { Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaWindowsItems" } }
    $showPattern = $timePattern + 'settings: show\r?$'
    $sectionPattern = $timePattern + 'settings: section '

    $previousAppData = $env:APPDATA
    try {
        $env:APPDATA = $appData
        $env:TANA_E2E = "1"
        Start-App -Exe $Exe -ArgumentList @('--settings') -ReadyWhen { @(& $settingsWindows).Count -eq 1 } | Out-Null
    } finally {
        $env:APPDATA = $previousAppData
    }
    $opened = Wait-Until {
        $lines = Get-CaseLog
        $lines -cmatch $showPattern -and $lines -cmatch ($sectionPattern + 'General\r?$')
    }
    Check "29 --settingsで設定のGeneralを開く" $opened
    if (-not $opened) { return }
    $window = @(& $settingsWindows)[0]
    $focused = Focus-TanaWindow $window
    Check "29 設定の画面が前面にある" $focused
    if (-not $focused) { return }
    Save-Screen "29_settings_general" | Out-Null

    foreach ($section in @('Favorites', 'Right-click', 'Box')) {
        $offset = Get-LogEnd
        [E2E]::Press($VK.Tab, $VK.Ctrl)
        $changed = Wait-Until {
            (Get-LogFrom $offset) -cmatch ($sectionPattern + [regex]::Escape($section) + '\r?$')
        }
        Check "29 Ctrl+Tabで${section}に切り替わる" $changed
        if (-not $changed) { return }
        Save-Screen "29_settings_$section" | Out-Null
    }

    $offset = Get-LogEnd
    [E2E]::Press($VK.Tab, $VK.Ctrl, $VK.Shift)
    $addPattern = $timePattern + 'settings: buttons add=(-?\d+),(-?\d+),(-?\d+),(-?\d+)\r?$'
    $addReady = Wait-Until {
        $lines = Get-LogFrom $offset
        $lines -cmatch ($sectionPattern + 'Right-click\r?$') -and $lines -cmatch $addPattern
    }
    Check "29 Right-clickに戻ってAdd…の位置を取得する" $addReady
    if (-not $addReady) { return }
    $add = [regex]::Match((Get-LogFrom $offset), $addPattern)
    $addX = [int](([int]$add.Groups[1].Value + [int]$add.Groups[3].Value) / 2)
    $addY = [int](([int]$add.Groups[2].Value + [int]$add.Groups[4].Value) / 2)
    [E2E]::Click($addX, $addY, $false)
    $sampleReady = Wait-Until {
        $dialogs = @(& $sampleWindows | Where-Object { $_.Foreground -and $_.Title -ceq "Add Windows items" })
        $dialogs.Count -eq 1 -and [TanaE2E]::FocusedControlClass($dialogs[0].Handle) -ceq "Edit"
    }
    Check "29 Add…で見本のパスの欄にフォーカスが移る" $sampleReady
    if (-not $sampleReady) { return }
    $offset = Get-LogEnd
    [E2E]::Type($memo)
    [E2E]::Press($VK.Enter)
    $read = Wait-Until {
        (Get-LogFrom $offset) -cmatch ($timePattern + 'settings: sample ' + [regex]::Escape($memo) + ' items=[1-9]\d*\r?$')
    }
    Check "29 memo.txtのフルパスを入力してEnterでWindowsの項目を1件以上読む" $read
    if (-not $read) { return }
    Save-Screen "29_settings_sample" | Out-Null

    [E2E]::Press($VK.Esc)
    $sampleClosed = Wait-Until {
        @(& $sampleWindows).Count -eq 0 -and @(& $settingsWindows | Where-Object { $_.Foreground }).Count -eq 1
    }
    Check "29 Escで見本の画面を閉じて設定に戻る" $sampleClosed
    if (-not $sampleClosed) { return }
    [E2E]::Press($VK.Esc)
    $closed = Wait-Until { @(& $settingsWindows).Count -eq 0 }
    Check "29 Escで設定を閉じても棚は動いている" ($closed -and -not $script:E2EProc.HasExited)
    if (-not $closed -or $script:E2EProc.HasExited) { return }

    [IO.File]::WriteAllText($config, $general + 'theme = "dark"')
    $offset = Get-LogEnd
    $second = Start-Process -FilePath (Resolve-Path $Exe).Path -ArgumentList @('--settings') -PassThru
    $dark = Wait-Until {
        $lines = Get-LogFrom $offset
        $second.HasExited -and $second.ExitCode -eq 0 -and @(& $settingsWindows).Count -eq 1 -and
        $lines -cmatch $showPattern -and $lines -cmatch ($sectionPattern + 'General\r?$') -and
        $lines -cmatch ($timePattern + 'config: reload\r?$') -and $lines -cmatch ($timePattern + 'theme: dark\r?$')
    }
    Check "29 --settingsを再実行すると設定を読み直してダークテーマを当てる" $dark
    if (-not $dark) { return }
    $window = @(& $settingsWindows)[0]
    $focused = Focus-TanaWindow $window
    Check "29 再実行で開いたGeneralが前面にある" $focused
    if (-not $focused) { return }
    Save-Screen "29_settings_dark" | Out-Null

    if ([TanaE2E]::FocusedControlClass($window.Handle) -cne "ComboBox") {
        [E2E]::Press($VK.Tab)
    }
    $themeFocused = Wait-Until { [TanaE2E]::FocusedControlClass($window.Handle) -ceq "ComboBox" }
    Check "29 Themeのコンボボックスにフォーカスを当てる" $themeFocused
    if (-not $themeFocused) { return }
    $offset = Get-LogEnd
    [E2E]::Press(0x24) # Home
    Check "29 HomeでThemeをSame as Windowsにする" (Wait-Until {
        (Get-LogFrom $offset) -cmatch ($timePattern + 'settings: set theme=auto\r?$')
    })
} $reset

function New-PreviewPdf([string]$Path) {
    $pages = foreach ($n in 1, 2) {
        $line = "BT /F1 20 Tf 36 180 Td (Preview page $n) Tj ET`n"
        "<< /Length $($line.Length) >>`nstream`n${line}endstream"
    }
    $objects = @(
        '<< /Type /Catalog /Pages 2 0 R >>'
        '<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 360 240] /Resources << /Font << /F1 7 0 R >> >> >>'
        '<< /Type /Page /Parent 2 0 R /Contents 5 0 R >>'
        '<< /Type /Page /Parent 2 0 R /Contents 6 0 R >>'
        $pages[0]
        $pages[1]
        '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>'
    )
    # ASCIIとLFだけを使うので, 文字数がxrefに書くバイト位置と一致する.
    $pdf = [Text.StringBuilder]::new("%PDF-1.4`n")
    $offsets = for ($i = 0; $i -lt $objects.Count; $i++) {
        $pdf.Length
        [void]$pdf.Append("$($i + 1) 0 obj`n$($objects[$i])`nendobj`n")
    }
    $xref = $pdf.Length
    $size = $objects.Count + 1
    [void]$pdf.Append("xref`n0 $size`n0000000000 65535 f `n")
    foreach ($offset in $offsets) {
        [void]$pdf.Append(("{0:D10} 00000 n `n" -f $offset))
    }
    [void]$pdf.Append("trailer`n<< /Size $size /Root 1 0 R >>`nstartxref`n$xref`n%%EOF`n")
    [IO.File]::WriteAllText($Path, $pdf.ToString(), [Text.Encoding]::ASCII)
}

function New-PreviewWorkbook([string]$Path) {
    $entries = @{
        '[Content_Types].xml' = @'
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>
'@
        '_rels/.rels' = @'
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>
'@
        'xl/workbook.xml' = @'
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
          xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
    <sheet name="見積" sheetId="1" r:id="rId1"/>
    <sheet name="内訳" sheetId="2" r:id="rId2"/>
  </sheets>
</workbook>
'@
        'xl/_rels/workbook.xml.rels' = @'
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
</Relationships>
'@
        'xl/worksheets/sheet1.xml' = @'
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" t="inlineStr"><is><t>品名</t></is></c></row>
    <row r="2"><c r="B2"><v>2</v></c></row>
  </sheetData>
</worksheet>
'@
        'xl/worksheets/sheet2.xml' = @'
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" t="inlineStr"><is><t>内訳</t></is></c></row>
  </sheetData>
</worksheet>
'@
    }
    $zip = [IO.Compression.ZipFile]::Open($Path, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($entry in $entries.GetEnumerator()) {
            $writer = [IO.StreamWriter]::new($zip.CreateEntry($entry.Key).Open())
            try { $writer.Write($entry.Value) } finally { $writer.Dispose() }
        }
    } finally { $zip.Dispose() }
}

function Select-PreviewRow($Window, [string]$Name) {
    $view = [regex]::Match((Get-ListingView), ' top=(\d+) sel=.* rows=(.+)$')
    if (-not $view.Success) { return $false }
    $top = [int]$view.Groups[1].Value
    $rows = $view.Groups[2].Value -split '\|'
    $index = [Array]::IndexOf($rows, $Name)
    if ($index -lt $top) { return $false }
    $point = [TanaE2E]::ListPoint($Window.Handle, $index - $top)
    [E2E]::Click($point[0], $point[1], $false)
    Wait-Until { (Get-ListingView) -cmatch (' sel=' + [regex]::Escape($Name) + ' rows=') }
}

function Wait-PreviewDisplay([int]$Offset, [string]$Kind, [string]$Path, [string]$Detail = "") {
    $show = $timePattern + 'preview: show ' + $Kind + ' ' + [regex]::Escape($Path) + '\r?$'
    $detailPattern = $timePattern + 'preview: ' + [regex]::Escape($Detail) + '\r?$'
    Wait-Until {
        $lines = Get-LogFrom $Offset
        $lines -cmatch $show -and (-not $Detail -or $lines -cmatch $detailPattern) -and
            @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaPreview" -and $_.Foreground }).Count -eq 1
    }
}

function Close-PreviewSample($Window, [int]$Key) {
    $offset = Get-LogEnd
    [E2E]::Press($Key)
    Wait-Until {
        (Get-LogFrom $offset) -cmatch ($timePattern + 'preview: close\r?$') -and
            @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaPreview" }).Count -eq 0 -and
            [TanaE2E]::FocusedControl($Window.Handle) -eq $Window.Handle
    }
}

Invoke-Case "30 簡易な中身" {
    $fixture = Join-Path $env:TEMP "tana-e2e\preview-$PID"
    $folder = Join-Path $fixture "empty"
    New-Item -ItemType Directory -Force -Path $folder -ErrorAction Stop | Out-Null
    $pic = Join-Path $fixture "pic.png"
    $jpeg = Join-Path $fixture "thumbnail.jpeg"
    $bitmap = [Drawing.Bitmap]::new(200, 100)
    try {
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        try {
            $graphics.Clear([Drawing.Color]::SteelBlue)
            $graphics.FillRectangle([Drawing.Brushes]::Gold, 20, 20, 160, 60)
        } finally { $graphics.Dispose() }
        $bitmap.Save($pic, [Drawing.Imaging.ImageFormat]::Png)
        $bitmap.Save($jpeg, [Drawing.Imaging.ImageFormat]::Jpeg)
    } finally { $bitmap.Dispose() }
    $pdf = Join-Path $fixture "doc.pdf"
    New-PreviewPdf $pdf
    New-PreviewWorkbook (Join-Path $fixture "book.xlsx")
    $deck = [IO.Compression.ZipFile]::Open((Join-Path $fixture "deck.pptx"), [IO.Compression.ZipArchiveMode]::Create)
    try {
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($deck, $jpeg, "docProps/thumbnail.jpeg")
    } finally { $deck.Dispose() }
    Remove-Item -LiteralPath $jpeg
    $secret = [byte[]]::new(4096)
    [byte[]]$signature = 0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1
    $signature.CopyTo($secret, 0)
    [IO.File]::WriteAllBytes((Join-Path $fixture "secret.xlsx"), $secret)
    $cloud = Join-Path $fixture "cloud.txt"
    [IO.File]::WriteAllText($cloud, "online")
    try { & attrib.exe +O $cloud 2>&1 | Out-Null } catch { Write-Host "30 attrib +O: $_" }
    $offline = ([IO.File]::GetAttributes($cloud) -band [IO.FileAttributes]::Offline) -ne 0
    $note = Join-Path $fixture "note.txt"
    [IO.File]::WriteAllText($note, "note")
    # 名前の降順でpic.pngの直後をdoc.pdfにするため, note.txtはPDFの確認後にCtrl+Hで出す.
    [IO.File]::SetAttributes($note, [IO.FileAttributes]::Hidden)

    $focused = Start-ListingTana $fixture "pic.png"
    Check "30 一覧の窓が前面にある" $focused
    if (-not $focused) { return }
    $window = @(Get-AppWindows)[0]
    $listed = Wait-Until {
        (Get-ListingView) -cmatch ' sort=name-asc top=0 sel=pic\.png rows=empty\|book\.xlsx\|cloud\.txt\|deck\.pptx\|doc\.pdf\|pic\.png\|secret\.xlsx$'
    }
    Check "30 一覧でpic.pngを選んでいる" $listed
    if (-not $listed) { return }
    $header = [TanaE2E]::ListPoint($window.Handle, -1)
    [E2E]::Click($header[0], $header[1], $false)
    $sorted = Wait-Until {
        (Get-ListingView) -cmatch ' sort=name-desc top=0 sel=pic\.png rows=empty\|secret\.xlsx\|pic\.png\|doc\.pdf\|deck\.pptx\|cloud\.txt\|book\.xlsx$'
    }
    Check "30 名前の降順でpic.pngの次にdoc.pdfが並ぶ" $sorted
    if (-not $sorted) { return }

    $offset = Get-LogEnd
    [E2E]::Press($VK.Space)
    $shown = Wait-PreviewDisplay $offset "image" $pic
    Check "30 pic.pngでSpaceを押すと画像を出す" $shown
    if (-not $shown) { return }
    Save-Screen "30_preview_image" | Out-Null

    $offset = Get-LogEnd
    [E2E]::Press($VK.Down)
    $shown = Wait-PreviewDisplay $offset "pdf" $pdf "page 1/2"
    Check "30 ↓でdoc.pdfの1ページ目を出す" $shown
    if (-not $shown) { return }
    $selected = Wait-Until { (Get-ListingView) -cmatch ' sel=doc\.pdf rows=' }
    Check "30 一覧の選択もdoc.pdfに動く" $selected
    if (-not $selected) { return }
    $offset = Get-LogEnd
    [E2E]::Press($VK.Right)
    $page = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'preview: page 2/2\r?$') }
    Check "30 →でdoc.pdfの2ページ目を出す" $page
    if (-not $page) { return }
    Save-Screen "30_preview_pdf_page2" | Out-Null
    $closed = Close-PreviewSample $window $VK.Space
    Check "30 Spaceで閉じて一覧へ戻る" $closed
    if (-not $closed) { return }

    [E2E]::Press($VK.H, $VK.Ctrl)
    $revealed = Wait-Until { (Get-ListingView) -cmatch ' rows=[^\r\n]*\|note\.txt\|' }
    Check "30 Ctrl+Hでnote.txtを一覧に出す" $revealed
    if (-not $revealed) { return }
    foreach ($sample in @(
        @{ Name = "book.xlsx"; Kind = "xlsx"; Detail = "sheet 1/2 見積" }
        @{ Name = "deck.pptx"; Kind = "pptx"; Detail = "" }
        @{ Name = "secret.xlsx"; Kind = "label"; Detail = "" }
        @{ Name = "cloud.txt"; Kind = "online"; Detail = "" }
        @{ Name = "note.txt"; Kind = "none"; Detail = "" }
    )) {
        if ($sample.Kind -eq "online" -and -not $offline) {
            Write-Host "SKIP 30 cloud.txtにattrib +OでOffline属性を付けられなかった"
            continue
        }
        $selected = Select-PreviewRow $window $sample.Name
        Check "30 一覧で$($sample.Name)を選ぶ" $selected
        if (-not $selected) { return }
        $offset = Get-LogEnd
        [E2E]::Press($VK.Space)
        $shown = Wait-PreviewDisplay $offset $sample.Kind (Join-Path $fixture $sample.Name) $sample.Detail
        Check "30 $($sample.Name)でSpaceを押すとpreview: show $($sample.Kind)が出る" $shown
        if (-not $shown) { return }
        if ($sample.Kind -eq "xlsx") {
            Save-Screen "30_preview_excel_sheet1" | Out-Null
            $offset = Get-LogEnd
            [E2E]::Press($VK.Right)
            $sheet = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'preview: sheet 2/2 内訳\r?$') }
            Check "30 →でbook.xlsxのシートを内訳に切り替える" $sheet
            if (-not $sheet) { return }
        }
        if ($sample.Kind -eq "label") { Save-Screen "30_preview_label" | Out-Null }
        $key = if ($sample.Kind -eq "none") { $VK.Esc } else { $VK.Space }
        $closed = Close-PreviewSample $window $key
        $keyName = if ($key -eq $VK.Esc) { "Esc" } else { "Space" }
        Check "30 $($sample.Name)の簡易な中身を${keyName}で閉じて一覧へ戻る" $closed
        if (-not $closed) { return }
    }

    $selected = Select-PreviewRow $window "empty"
    Check "30 一覧でフォルダーを選ぶ" $selected
    if (-not $selected) { return }
    $offset = Get-LogEnd
    [E2E]::Press($VK.Space)
    [E2E]::Press($VK.Down)
    $folderView = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'view: [^\r\n]*sel=secret\.xlsx') }
    Check "30 フォルダーでSpaceを押しても簡易な中身は出ない" (
        $folderView -and (Get-LogFrom $offset) -cnotmatch ($timePattern + 'preview: show ') -and
        @(Get-AppWindows | Where-Object { $_.ClassName -ceq "TanaPreview" }).Count -eq 0 -and
        [TanaE2E]::FocusedControl($window.Handle) -eq $window.Handle
    )
} $reset

Invoke-Case "31 トレイのManual" {
    Start-Tana | Out-Null
    $menus = { @(Get-AppWindows | Where-Object { $_.ClassName -ceq "#32768" }) }
    Check "31 トレイのメニューを開く知らせを送れる" ([TanaE2E]::OpenTrayMenu($script:E2EProc.Id))
    $shown = Wait-Until { (& $menus).Count -eq 1 } 5000
    Check "31 トレイのメニューが出る" $shown
    if (-not $shown) { return }
    Save-Screen "31_tray_menu" | Out-Null
    $offset = Get-LogEnd
    # 項目は New window, Settings, Manual, (区切り), Exit の順. 3つ下がManual.
    [E2E]::Press($VK.Down); [E2E]::Press($VK.Down); [E2E]::Press($VK.Down); [E2E]::Press($VK.Enter)
    $opened = Wait-Until { (Get-LogFrom $offset) -cmatch ($timePattern + 'manual: open [^\r\n]*\\docs\\manual\.html\r?$') }
    Check "31 Manualでリポジトリのdocs\manual.htmlを開く" $opened
    Check "31 メニューが閉じる" (Wait-Until { (& $menus).Count -eq 0 } 5000)
}

Complete-E2E -Logs @($log, $pocketHandoverLog)
