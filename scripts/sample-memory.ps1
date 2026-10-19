<#
.SYNOPSIS
    Samples the memory of the running facial_v2 app for the M7 memory check.

.DESCRIPTION
    Prints one line per interval: the backend process (private bytes, working
    set, threads) and its WebView2 child processes, which hold the frontend:
    their total, and the renderer (page and JS) and GPU process separately, so
    growth can be traced to one of them. Run it while capturing; a leak shows as a steady climb, normal
    behaviour as a rise during the first minutes and then a plateau.

.EXAMPLE
    powershell -NoProfile -File scripts/sample-memory.ps1 -IntervalSec 30 -Count 40 -CsvPath mem.csv
#>
param(
    [int]$IntervalSec = 30,
    [int]$Count = 40,
    [string]$ProcessName = 'facial_v2_pc',
    [string]$CsvPath = ''
)

# All descendants of one process id, found through the parent links.
function Get-Descendants([int]$RootId, $All) {
    $children = $All | Where-Object { $_.ParentProcessId -eq $RootId }
    foreach ($child in $children) {
        $child
        Get-Descendants $child.ProcessId $All
    }
}

$app = Get-Process -Name $ProcessName -ErrorAction SilentlyContinue | Select-Object -First 1
if ($null -eq $app) {
    Write-Error "$ProcessName is not running"
    exit 1
}

$rows = @()
for ($i = 0; $i -lt $Count; $i++) {
    $app.Refresh()
    if ($app.HasExited) {
        Write-Warning "$ProcessName exited"
        break
    }

    # WebView2 children change over time (renderer restarts), so look them up each sample.
    $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, CommandLine
    $children = @(Get-Descendants $app.Id $all)
    $webview = Get-Process -Id ($children | ForEach-Object { $_.ProcessId }) -ErrorAction SilentlyContinue
    $webviewPrivate = ($webview | Measure-Object PrivateMemorySize64 -Sum).Sum

    # Chromium marks each child with --type=; sum the private bytes per type.
    $byType = {
        param([string]$Type)
        $ids = $children | Where-Object { $_.CommandLine -like "*--type=$Type*" } | ForEach-Object { $_.ProcessId }
        $sum = (Get-Process -Id $ids -ErrorAction SilentlyContinue | Measure-Object PrivateMemorySize64 -Sum).Sum
        [math]::Round($sum / 1MB, 1)
    }

    $row = [pscustomobject]@{
        Time           = (Get-Date).ToString('HH:mm:ss')
        BackendPrivMB  = [math]::Round($app.PrivateMemorySize64 / 1MB, 1)
        BackendWsMB    = [math]::Round($app.WorkingSet64 / 1MB, 1)
        BackendThreads = $app.Threads.Count
        WebViewProcs   = @($webview).Count
        WebViewPrivMB  = [math]::Round($webviewPrivate / 1MB, 1)
        RendererPrivMB = & $byType 'renderer'
        GpuPrivMB      = & $byType 'gpu-process'
    }
    $rows += $row
    $row | Format-Table -HideTableHeaders:($i -gt 0) | Out-String -Stream | Where-Object { $_ -ne '' }

    if ($i -lt $Count - 1) { Start-Sleep -Seconds $IntervalSec }
}

if ($CsvPath -ne '') {
    $rows | Export-Csv -Path $CsvPath -NoTypeInformation
}
