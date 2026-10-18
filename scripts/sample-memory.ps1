<#
.SYNOPSIS
    Samples the memory of the running facial_v2 app for the M7 memory check.

.DESCRIPTION
    Prints one line per interval: the backend process (private bytes, working
    set, threads) and the sum over its WebView2 child processes, which hold the
    frontend. Run it while capturing; a leak shows as a steady climb, normal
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
    $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId
    $webviewIds = Get-Descendants $app.Id $all | ForEach-Object { $_.ProcessId }
    $webview = Get-Process -Id $webviewIds -ErrorAction SilentlyContinue
    $webviewPrivate = ($webview | Measure-Object PrivateMemorySize64 -Sum).Sum

    $row = [pscustomobject]@{
        Time           = (Get-Date).ToString('HH:mm:ss')
        BackendPrivMB  = [math]::Round($app.PrivateMemorySize64 / 1MB, 1)
        BackendWsMB    = [math]::Round($app.WorkingSet64 / 1MB, 1)
        BackendThreads = $app.Threads.Count
        WebViewProcs   = @($webview).Count
        WebViewPrivMB  = [math]::Round($webviewPrivate / 1MB, 1)
    }
    $rows += $row
    $row | Format-Table -HideTableHeaders:($i -gt 0) | Out-String -Stream | Where-Object { $_ -ne '' }

    if ($i -lt $Count - 1) { Start-Sleep -Seconds $IntervalSec }
}

if ($CsvPath -ne '') {
    $rows | Export-Csv -Path $CsvPath -NoTypeInformation
}
