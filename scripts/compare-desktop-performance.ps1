param(
    [Parameter(Mandatory = $true)]
    [string]$TauriExecutable,
    [Parameter(Mandatory = $true)]
    [string]$GpuiExecutable,
    [ValidateRange(10, 600)]
    [int]$Seconds = 60,
    [ValidateRange(0, 120)]
    [int]$WarmupSeconds = 10,
    [string]$OutputPath = ""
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

$tauri = Measure-App -Label "Tauri" -Executable $TauriExecutable
$gpui = Measure-App -Label "GPUI" -Executable $GpuiExecutable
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
    $table = $rows | ConvertTo-Html -Fragment -PreContent "<h2>AstroDeck desktop resource comparison</h2><p>Windows process tree; $Seconds one-second samples after $WarmupSeconds seconds warmup. GPU is summed GPU-engine utilization capped at 100% and may be unavailable on this driver.</p>"
    Set-Content -LiteralPath $reportPath -Value "<html><body>$table</body></html>" -Encoding utf8
    Write-Output "Report: $reportPath"
}
