param(
    [Parameter(Mandatory = $true)]
    [string]$TauriExecutable,
    [Parameter(Mandatory = $true)]
    [string]$GpuiExecutable,
    [ValidateRange(10, 600)]
    [int]$Seconds = 60,
    [ValidateRange(0, 120)]
    [int]$WarmupSeconds = 10,
    [string]$OutputPath = "",
    [int]$TauriProcessId = 0,
    [int]$GpuiProcessId = 0,
    [string]$ScenarioNote = ""
)

$ErrorActionPreference = "Stop"

function Get-ProcessFamilyIds([int]$RootPid) {
    $all = Get-CimInstance Win32_Process
    $ids = [System.Collections.Generic.HashSet[int]]::new()
    [void]$ids.Add($RootPid)
    $changed = $true
    while ($changed) {
        $changed = $false
        foreach ($process in $all) {
            $parentId = [int]$process.ParentProcessId
            if ($ids.Contains($parentId) -and $ids.Add([int]$process.ProcessId)) {
                $changed = $true
            }
        }
    }
    return @($ids)
}

function Get-GpuUsage([int[]]$ProcessIds) {
    try {
        $engines = Get-CimInstance -Namespace root/cimv2 -ClassName Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine -ErrorAction Stop
        $values = foreach ($engine in $engines) {
            foreach ($processId in $ProcessIds) {
                if ($engine.Name -match "pid_$processId(?:_|$)") {
                    [double]$engine.UtilizationPercentage
                    break
                }
            }
        }
        if ($null -eq $values) { return $null }
        return [Math]::Min(100, [double](($values | Measure-Object -Sum).Sum))
    } catch {
        return $null
    }
}

function Measure-App([string]$Label, [string]$Executable) {
    $fullPath = (Resolve-Path -LiteralPath $Executable).Path
    $root = Start-Process -FilePath $fullPath -PassThru
    try {
        Start-Sleep -Seconds $WarmupSeconds
        $cpuSamples = [System.Collections.Generic.List[double]]::new()
        $gpuSamples = [System.Collections.Generic.List[double]]::new()
        $ramSamples = [System.Collections.Generic.List[double]]::new()
        $lastCpu = 0.0
        $lastTime = [DateTime]::UtcNow
        for ($i = 0; $i -lt $Seconds; $i++) {
            Start-Sleep -Seconds 1
            $ids = Get-ProcessFamilyIds -RootPid $root.Id
            $processes = foreach ($processId in $ids) {
                Get-Process -Id $processId -ErrorAction SilentlyContinue
            }
            if (-not $processes) { throw "$Label exited during the sample window." }

            $cpu = [double](($processes | Measure-Object -Property CPU -Sum).Sum)
            $now = [DateTime]::UtcNow
            $elapsed = ($now - $lastTime).TotalSeconds
            if ($i -gt 0 -and $elapsed -gt 0) {
                $cores = [Math]::Max(1, [Environment]::ProcessorCount)
                $cpuSamples.Add([Math]::Min(100, [Math]::Max(0, (($cpu - $lastCpu) / $elapsed / $cores) * 100)))
            }
            $lastCpu = $cpu
            $lastTime = $now

            $ram = [double](($processes | Measure-Object -Property WorkingSet64 -Sum).Sum) / 1MB
            $ramSamples.Add($ram)
            $gpu = Get-GpuUsage -ProcessIds $ids
            if ($null -ne $gpu) { $gpuSamples.Add([double]$gpu) }
        }

        $gpuAvailable = $gpuSamples.Count -gt 0
        [pscustomobject]@{
            Build = $Label
            CPU_Avg_pct = [Math]::Round(($cpuSamples | Measure-Object -Average).Average, 1)
            CPU_Peak_pct = [Math]::Round(($cpuSamples | Measure-Object -Maximum).Maximum, 1)
            GPU_Avg_pct = if ($gpuAvailable) { [Math]::Round(($gpuSamples | Measure-Object -Average).Average, 1) } else { "Unavailable" }
            GPU_Peak_pct = if ($gpuAvailable) { [Math]::Round(($gpuSamples | Measure-Object -Maximum).Maximum, 1) } else { "Unavailable" }
            RAM_Avg_MiB = [Math]::Round(($ramSamples | Measure-Object -Average).Average, 1)
            RAM_Peak_MiB = [Math]::Round(($ramSamples | Measure-Object -Maximum).Maximum, 1)
        }
    } finally {
        $ids = Get-ProcessFamilyIds -RootPid $root.Id
        foreach ($processId in $ids) {
            Stop-Process -Id $processId -Force -ErrorAction SilentlyContinue
        }
    }
}

function Measure-ExistingApps([int]$TauriRootPid, [int]$GpuiRootPid) {
    $apps = @(
        @{ Label = "Tauri"; RootPid = $TauriRootPid },
        @{ Label = "GPUI"; RootPid = $GpuiRootPid }
    )
    foreach ($app in $apps) {
        if (-not (Get-Process -Id $app.RootPid -ErrorAction SilentlyContinue)) {
            throw "$($app.Label) process $($app.RootPid) is not running."
        }
    }

    $cpuSamples = @{}
    $gpuSamples = @{}
    $ramSamples = @{}
    $lastCpu = @{}
    foreach ($app in $apps) {
        $cpuSamples[$app.Label] = [System.Collections.Generic.List[double]]::new()
        $gpuSamples[$app.Label] = [System.Collections.Generic.List[double]]::new()
        $ramSamples[$app.Label] = [System.Collections.Generic.List[double]]::new()
    }

    Start-Sleep -Seconds $WarmupSeconds
    $lastTime = [DateTime]::UtcNow
    foreach ($app in $apps) {
        $ids = Get-ProcessFamilyIds -RootPid $app.RootPid
        $processes = foreach ($processId in $ids) {
            Get-Process -Id $processId -ErrorAction SilentlyContinue
        }
        $lastCpu[$app.Label] = [double](($processes | Measure-Object -Property CPU -Sum).Sum)
    }

    for ($i = 0; $i -lt $Seconds; $i++) {
        Start-Sleep -Seconds 1
        $now = [DateTime]::UtcNow
        $elapsed = ($now - $lastTime).TotalSeconds
        foreach ($app in $apps) {
            $ids = Get-ProcessFamilyIds -RootPid $app.RootPid
            $processes = foreach ($processId in $ids) {
                Get-Process -Id $processId -ErrorAction SilentlyContinue
            }
            if (-not $processes) { throw "$($app.Label) exited during the sample window." }

            $cpu = [double](($processes | Measure-Object -Property CPU -Sum).Sum)
            if ($elapsed -gt 0) {
                $cores = [Math]::Max(1, [Environment]::ProcessorCount)
                $cpuSamples[$app.Label].Add([Math]::Min(100, [Math]::Max(0, (($cpu - $lastCpu[$app.Label]) / $elapsed / $cores) * 100)))
            }
            $lastCpu[$app.Label] = $cpu

            $ram = [double](($processes | Measure-Object -Property WorkingSet64 -Sum).Sum) / 1MB
            $ramSamples[$app.Label].Add($ram)
            $gpu = Get-GpuUsage -ProcessIds $ids
            if ($null -ne $gpu) { $gpuSamples[$app.Label].Add([double]$gpu) }
        }
        $lastTime = $now
    }

    foreach ($app in $apps) {
        $label = $app.Label
        $gpuAvailable = $gpuSamples[$label].Count -gt 0
        [pscustomobject]@{
            Build = $label
            CPU_Avg_pct = [Math]::Round(($cpuSamples[$label] | Measure-Object -Average).Average, 1)
            CPU_Peak_pct = [Math]::Round(($cpuSamples[$label] | Measure-Object -Maximum).Maximum, 1)
            GPU_Avg_pct = if ($gpuAvailable) { [Math]::Round(($gpuSamples[$label] | Measure-Object -Average).Average, 1) } else { "Unavailable" }
            GPU_Peak_pct = if ($gpuAvailable) { [Math]::Round(($gpuSamples[$label] | Measure-Object -Maximum).Maximum, 1) } else { "Unavailable" }
            RAM_Avg_MiB = [Math]::Round(($ramSamples[$label] | Measure-Object -Average).Average, 1)
            RAM_Peak_MiB = [Math]::Round(($ramSamples[$label] | Measure-Object -Maximum).Maximum, 1)
        }
    }
}

$hasTauriProcess = $TauriProcessId -gt 0
$hasGpuiProcess = $GpuiProcessId -gt 0
if ($hasTauriProcess -ne $hasGpuiProcess) {
    throw "Provide both -TauriProcessId and -GpuiProcessId to sample existing apps."
}
if ($hasTauriProcess) {
    $measurements = @(Measure-ExistingApps -TauriRootPid $TauriProcessId -GpuiRootPid $GpuiProcessId)
    $tauri = $measurements | Where-Object Build -eq "Tauri"
    $gpui = $measurements | Where-Object Build -eq "GPUI"
} else {
    $tauri = Measure-App -Label "Tauri" -Executable $TauriExecutable
    $gpui = Measure-App -Label "GPUI" -Executable $GpuiExecutable
}
$rows = @(
    $tauri,
    $gpui,
    [pscustomobject]@{
        Build = "GPUI minus Tauri"
        CPU_Avg_pct = [Math]::Round(([double]$gpui.CPU_Avg_pct - [double]$tauri.CPU_Avg_pct), 1)
        CPU_Peak_pct = [Math]::Round(([double]$gpui.CPU_Peak_pct - [double]$tauri.CPU_Peak_pct), 1)
        GPU_Avg_pct = if ($gpui.GPU_Avg_pct -is [ValueType] -and $tauri.GPU_Avg_pct -is [ValueType]) { [Math]::Round(([double]$gpui.GPU_Avg_pct - [double]$tauri.GPU_Avg_pct), 1) } else { "Unavailable" }
        GPU_Peak_pct = if ($gpui.GPU_Peak_pct -is [ValueType] -and $tauri.GPU_Peak_pct -is [ValueType]) { [Math]::Round(([double]$gpui.GPU_Peak_pct - [double]$tauri.GPU_Peak_pct), 1) } else { "Unavailable" }
        RAM_Avg_MiB = [Math]::Round(([double]$gpui.RAM_Avg_MiB - [double]$tauri.RAM_Avg_MiB), 1)
        RAM_Peak_MiB = [Math]::Round(([double]$gpui.RAM_Peak_MiB - [double]$tauri.RAM_Peak_MiB), 1)
    }
)
$rows | Format-Table -AutoSize

if ($OutputPath) {
    $reportPath = [System.IO.Path]::GetFullPath($OutputPath)
    $directory = [System.IO.Path]::GetDirectoryName($reportPath)
    if ($directory) { New-Item -ItemType Directory -Force -Path $directory | Out-Null }
    $invariant = [Globalization.CultureInfo]::InvariantCulture
    $displayRows = foreach ($row in $rows) {
        $isDelta = $row.Build -eq "GPUI minus Tauri"
        $format = if ($isDelta) { "+0.0;-0.0;0.0" } else { "0.0" }
        $suffix = if ($isDelta) { " pp" } else { "%" }
        $gpuAvg = if ($row.GPU_Avg_pct -is [ValueType]) { ([double]$row.GPU_Avg_pct).ToString($format, $invariant) + $suffix } else { $row.GPU_Avg_pct }
        $gpuPeak = if ($row.GPU_Peak_pct -is [ValueType]) { ([double]$row.GPU_Peak_pct).ToString($format, $invariant) + $suffix } else { $row.GPU_Peak_pct }
        [pscustomobject]@{
            Build = $row.Build
            "CPU avg" = ([double]$row.CPU_Avg_pct).ToString($format, $invariant) + $suffix
            "CPU peak" = ([double]$row.CPU_Peak_pct).ToString($format, $invariant) + $suffix
            "GPU avg" = $gpuAvg
            "GPU peak" = $gpuPeak
            "RAM avg" = ([double]$row.RAM_Avg_MiB).ToString($format, $invariant) + " MiB"
            "RAM peak" = ([double]$row.RAM_Peak_MiB).ToString($format, $invariant) + " MiB"
        }
    }
    $captured = Get-Date -Format "yyyy-MM-dd HH:mm zzz"
    $sampleMode = if ($hasTauriProcess) { "Attached to existing process trees (Tauri PID $TauriProcessId, GPUI PID $GpuiProcessId)" } else { "Launched each executable separately" }
    $noteMarkup = if ([string]::IsNullOrWhiteSpace($ScenarioNote)) { "" } else { "<p><strong>Scenario note:</strong> $([System.Net.WebUtility]::HtmlEncode($ScenarioNote))</p>" }
    $table = $displayRows | ConvertTo-Html -Fragment -PreContent "<h1>AstroDeck desktop resource comparison</h1><p>Captured $captured. $sampleMode. Windows process tree; $Seconds one-second samples after $WarmupSeconds seconds warmup. GPU is summed GPU-engine utilization capped at 100% and may be unavailable on this driver.</p>$noteMarkup"
    $style = @'
<style>
body{font:15px/1.5 Segoe UI,Arial,sans-serif;background:#101116;color:#f5f5f7;margin:32px}
h1{font-size:24px}p{color:#b9c0cc;max-width:900px}
table{border-collapse:collapse;min-width:760px;background:#181b23;border:1px solid #303746;border-radius:10px;overflow:hidden}
th,td{text-align:right;padding:12px 16px;border-bottom:1px solid #303746}
th{background:#252b38;color:#dce7f6}th:first-child,td:first-child{text-align:left}
tr:last-child td{font-weight:600;color:#8dd9f3;border-bottom:0}
</style>
'@
    Set-Content -LiteralPath $reportPath -Value "<html><head>$style</head><body>$table</body></html>" -Encoding utf8
    Write-Output "Report: $reportPath"
}
