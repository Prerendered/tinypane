# Measures TinyPane's always-running processes against the "negligible" budget and fails when they exceed it.
# usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/measure-budget.ps1 [-Seconds 300]
#
# What counts:
#   CPU    - processor time of each process over the window, as a share of ALL logical processors
#            (the figure Task Manager shows), summed over the processes.
#   Memory - private working set (Task Manager's "Memory" column), the highest sample of each
#            process, summed. Private bytes (commit) are reported too: the 24-hour run compares
#            those, because Windows can trim a working set and hide a leak.
#   GPU    - any GPU engine time or dedicated GPU memory attributed to a process fails the run.
# The editor is not measured: the budget applies with the editor closed.
param(
  [int]$Seconds = 300,
  [int]$IntervalSeconds = 5,
  [string[]]$ProcessNames = @('tinypane-core', 'tinypane-component-host', 'tinypane-helper'),
  [string[]]$RequiredProcessNames = @('tinypane-core', 'tinypane-component-host'),
  [double]$MaxCpuPercent = 0.5,
  [double]$MaxMemoryMb = 50
)

$ErrorActionPreference = 'Stop'

function Get-ProcessSample {
  $filter = ($ProcessNames | ForEach-Object { "Name LIKE '$_%'" }) -join ' OR '
  Get-CimInstance -ClassName Win32_PerfRawData_PerfProc_Process -Filter $filter |
    Where-Object { $ProcessNames -contains ($_.Name -replace '#\d+$', '') }
}

function Get-GpuUse {
  param([uint32[]]$ProcessIds)
  $counters = '\GPU Engine(*)\Utilization Percentage', '\GPU Process Memory(*)\Dedicated Usage'
  $samples = (Get-Counter -Counter $counters -ErrorAction SilentlyContinue).CounterSamples
  foreach ($processId in $ProcessIds) {
    $samples | Where-Object { $_.InstanceName -like "pid_${processId}_*" -and $_.CookedValue -gt 0 }
  }
}

$logicalProcessors = [Environment]::ProcessorCount
$first = @(Get-ProcessSample)
$runningNames = $first | ForEach-Object { $_.Name -replace '#\d+$', '' }
foreach ($required in $RequiredProcessNames) {
  if ($runningNames -notcontains $required) {
    [Console]::Error.WriteLine("measure-budget: $required is not running; start TinyPane with a typical page and close the editor.")
    exit 2
  }
}
if (Get-Process -Name 'tinypane-editor' -ErrorAction SilentlyContinue) {
  [Console]::Error.WriteLine('measure-budget: the editor is open; close it, the budget applies with the editor closed.')
  exit 2
}

$peakPrivateWorkingSet = @{}
$peakPrivateBytes = @{}
$gpuFindings = @()
$deadline = (Get-Date).AddSeconds($Seconds)
$last = $first
while ((Get-Date) -lt $deadline) {
  Start-Sleep -Seconds ([Math]::Min($IntervalSeconds, [Math]::Max(1, ($deadline - (Get-Date)).TotalSeconds)))
  $last = @(Get-ProcessSample)
  foreach ($sample in $last) {
    $id = $sample.IDProcess
    if ($sample.WorkingSetPrivate -gt $peakPrivateWorkingSet[$id]) { $peakPrivateWorkingSet[$id] = $sample.WorkingSetPrivate }
    if ($sample.PrivateBytes -gt $peakPrivateBytes[$id]) { $peakPrivateBytes[$id] = $sample.PrivateBytes }
  }
  $gpuFindings += @(Get-GpuUse -ProcessIds ($last | ForEach-Object { $_.IDProcess }))
}

$rows = foreach ($end in $last) {
  $start = $first | Where-Object { $_.IDProcess -eq $end.IDProcess }
  if (-not $start) {
    # A process that started inside the window was restarted; its CPU share cannot be compared fairly.
    [Console]::Error.WriteLine("measure-budget: $($end.Name) (pid $($end.IDProcess)) started during the measurement; a restart is itself a finding.")
    exit 1
  }
  $elapsed = $end.Timestamp_Sys100NS - $start.Timestamp_Sys100NS
  $cpuPercent = 100.0 * ($end.PercentProcessorTime - $start.PercentProcessorTime) / $elapsed / $logicalProcessors
  [pscustomobject]@{
    Process             = $end.Name -replace '#\d+$', ''
    Pid                 = $end.IDProcess
    CpuPercentOfTotal   = [Math]::Round($cpuPercent, 4)
    PrivateWorkingSetMb = [Math]::Round($peakPrivateWorkingSet[$end.IDProcess] / 1MB, 2)
    PrivateBytesMb      = [Math]::Round($peakPrivateBytes[$end.IDProcess] / 1MB, 2)
  }
}

$totalCpu = ($rows | Measure-Object -Property CpuPercentOfTotal -Sum).Sum
$totalMemory = ($rows | Measure-Object -Property PrivateWorkingSetMb -Sum).Sum
$usesGpu = $gpuFindings.Count -gt 0

$rows | Format-Table -AutoSize | Out-String | Write-Output
Write-Output ("window: {0} s on {1} logical processors" -f $Seconds, $logicalProcessors)
Write-Output ("total CPU:    {0:N4} % of total (budget < {1} %)" -f $totalCpu, $MaxCpuPercent)
Write-Output ("total memory: {0:N2} MB private working set (budget < {1} MB)" -f $totalMemory, $MaxMemoryMb)
Write-Output ("GPU use:      {0}" -f $(if ($usesGpu) { 'YES - ' + (($gpuFindings | ForEach-Object { $_.Path }) | Select-Object -Unique) -join ', ' } else { 'none' }))

if ($totalCpu -ge $MaxCpuPercent -or $totalMemory -ge $MaxMemoryMb -or $usesGpu) {
  Write-Output 'RESULT: FAIL - over budget'
  exit 1
}
Write-Output 'RESULT: PASS'
exit 0
