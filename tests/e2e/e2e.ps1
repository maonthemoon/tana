param([string]$Exe, [string]$Cases = "")

. (Join-Path $PSScriptRoot "e2e-lib.ps1")
Assert-E2EEnvironment
Select-E2ECases $Cases

$testHome = Join-Path $env:TEMP "tana-e2e\home"
$log = Join-Path $env:LOCALAPPDATA "Tana\tana.log"
Set-E2ELog $log
$previousHome = $env:TANA_HOME_DIR

Invoke-Case "1 起動" {
    New-Item -ItemType Directory -Force -Path $testHome -ErrorAction Stop | Out-Null
    $env:TANA_HOME_DIR = $testHome
    $timePattern = '(?m)^\d{2}:\d{2}:\d{2}\.\d{3} '
    $openPattern = $timePattern + 'window: open 1 ' + [regex]::Escape($testHome) + '\r?$'
    $proc = Start-App -Exe $Exe -ReadyWhen { @(Get-AppWindows).Count -gt 0 }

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
    [E2E]::Focus($window.Handle) | Out-Null
    $focused = Wait-Until { @(Get-AppWindows | Where-Object { $_.Handle -eq $window.Handle -and $_.Foreground }).Count -eq 1 } 5000
    Check "1 窓が前面にある" $focused
    Save-Screen "Tana_home" | Out-Null
    if (-not $focused) { return }

    [E2E]::Press($VK.W, $VK.Ctrl)
    Check "1 Ctrl+Wで窓が閉じる" (Wait-Until { @(Get-AppWindows).Count -eq 0 } 10000)
    Check "1 プロセスが正常に終わる" (Wait-Until { $proc.HasExited -and $proc.ExitCode -eq 0 } 10000)
    Check "1 窓が閉じたことをログに書く" ((Get-CaseLog) -cmatch ($timePattern + 'window: close 1\r?$'))
} {
    $env:TANA_HOME_DIR = $previousHome
    if ($script:E2EProc -and -not $script:E2EProc.HasExited) {
        $script:E2EProc | Stop-Process -Force -ErrorAction SilentlyContinue
    }
}

Complete-E2E -Logs @($log)
