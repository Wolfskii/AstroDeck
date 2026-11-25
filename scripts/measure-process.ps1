param(
    [Parameter(Mandatory = $true)][int]$RootProcessId,
    [ValidateRange(2, 3600)][int]$Seconds = 60,
    [ValidateRange(1, 60)][int]$IntervalSeconds = 1
)

$ErrorActionPreference = 'Stop'
if (-not (Get-Process -Id $RootProcessId -ErrorAction SilentlyContinue)) {
    throw "Process $RootProcessId is not running."
}

function Get-TreeIds {
    param([int]$RootId)
    $processes = @(Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId)
    $ids = [System.Collections.Generic.HashSet[int]]::new()
    [void]$ids.Add($RootId)
    do {
        $changed = $false
        foreach ($process in $processes) {
            if ($ids.Contains([int]$process.ParentProcessId) -and $ids.Add([int]$process.ProcessId)) {
                $changed = $true
            }
        }
    } while ($changed)
    return ,$ids
}

$samples = @()
$previousCpu = @{}
$previousTime = $null
$gpuAvailable = $true
$deadline = (Get-Date).AddSeconds($Seconds)
while ((Get-Date) -lt $deadline) {
    if (-not (Get-Process -Id $RootProcessId -ErrorAction SilentlyContinue)) {
        throw 'The root process exited during measurement; results are incomplete.'
    }
    $ids = Get-TreeIds $RootProcessId
    $now = Get-Date
    $processes = @(Get-Process -Id @($ids) -ErrorAction SilentlyContinue)
    $cpuDelta = 0.0
    $nextCpu = @{}
    foreach ($process in $processes) {
        # Include start time in the key to avoid counting a reused PID as the same process.
        try { $key = "$($process.Id):$($process.StartTime.Ticks)" } catch { continue }
        $nextCpu[$key] = $process.TotalProcessorTime.TotalSeconds
        if ($previousCpu.ContainsKey($key)) {
            $cpuDelta += [Math]::Max(0, $nextCpu[$key] - $previousCpu[$key])
        }
    }
    $gpu = 0.0
    if ($gpuAvailable) {
        try {
            $counters = (Get-Counter '\GPU Engine(*)\Utilization Percentage' -ErrorAction Stop).CounterSamples
            foreach ($counter in $counters) {
                if ($counter.InstanceName -match '^pid_(\d+)_') {
                    if ($ids.Contains([int]$Matches[1])) { $gpu += $counter.CookedValue }
                }
            }
        } catch { $gpuAvailable = $false }
    }
    if ($null -ne $previousTime) {
        $samples += [pscustomobject]@{
            CpuPercent = 100 * $cpuDelta / ($now - $previousTime).TotalSeconds / [Environment]::ProcessorCount
            WorkingSetMiB = ($processes | Measure-Object WorkingSet64 -Sum).Sum / 1MB
            GpuEnginePercent = if ($gpuAvailable) { $gpu } else { $null }
        }
    }
    $previousCpu = $nextCpu
    $previousTime = $now
    Start-Sleep -Seconds $IntervalSeconds
}
if ($samples.Count -eq 0) { throw 'No measurement intervals completed.' }
[pscustomobject]@{
    RootProcessId = $RootProcessId
    Samples = $samples.Count
    CpuPercentMean = [Math]::Round(($samples | Measure-Object CpuPercent -Average).Average, 2)
    WorkingSetMiBMean = [Math]::Round(($samples | Measure-Object WorkingSetMiB -Average).Average, 2)
    WorkingSetMiBPeak = [Math]::Round(($samples | Measure-Object WorkingSetMiB -Maximum).Maximum, 2)
    GpuEnginePercentMean = if ($gpuAvailable) { [Math]::Round(($samples | Measure-Object GpuEnginePercent -Average).Average, 2) } else { $null }
} | Format-List
