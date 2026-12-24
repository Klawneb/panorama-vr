# What an overlay costs: every process it runs, added together. Only watches; never starts or stops anything.
#   tools\compare.ps1              measures whichever overlay is running, for 30 seconds
#   tools\compare.ps1 -Note video  adds a note, to tell situations apart
#   tools\compare.ps1 -Table       just shows earlier results
param([int]$Seconds = 30, [string]$Note = '', [switch]$Table)
$log = "$env:APPDATA\Panorama\compare.csv"
$families = [ordered]@{ Panorama = '^panorama'; XSOverlay = '^XSOverlay'; 'Desktop+' = '^DesktopPlus' }
Add-Type -TypeDefinition @'
using System; using System.Diagnostics; using System.Runtime.InteropServices;
public static class Cycles {
    [DllImport("kernel32")] static extern IntPtr OpenProcess(int access, bool inherit, int pid);
    [DllImport("kernel32")] static extern bool QueryProcessCycleTime(IntPtr h, out ulong c);
    [DllImport("kernel32")] static extern bool QueryThreadCycleTime(IntPtr h, out ulong c);
    [DllImport("kernel32")] static extern IntPtr GetCurrentThread();
    [DllImport("kernel32")] static extern bool CloseHandle(IntPtr h);
    // Exact, unlike Windows' usual CPU times, which miss work shorter than a clock tick.
    public static double Of(int pid) {
        IntPtr h = OpenProcess(0x1000, false, pid); ulong c;
        if (h == IntPtr.Zero) return double.NaN;
        bool ok = QueryProcessCycleTime(h, out c); CloseHandle(h);
        return ok ? c : double.NaN;
    }
    public static double PerSecond() {
        double best = 0;
        for (int i = 0; i < 5; i++) {
            ulong a, b; QueryThreadCycleTime(GetCurrentThread(), out a); var s = Stopwatch.StartNew();
            while (s.ElapsedMilliseconds < 60) { }
            QueryThreadCycleTime(GetCurrentThread(), out b); best = Math.Max(best, (b - a) / s.Elapsed.TotalSeconds);
        }
        return best;
    }
}
'@
function Show-Results {
    if (Test-Path $log) { Import-Csv $log | Format-Table -AutoSize | Out-String -Width 250 } else { 'No results yet.' }
}
if ($Table) { Show-Results; return }

$all = Get-Process
$running = @($families.Keys | Where-Object { $f = $families[$_]; $all.Name -match $f })
if ($running.Count -gt 1) { "Close all but one first: $($running -join ', ') are running."; return }
$name = if ($running) { $running[0] } else { 'None' }
$steam = '^(vrserver|vrcompositor)$'

# Video memory is what each process has asked for. Windows' 'Dedicated Usage' climbs with every capture that's started and
# stopped, though the card's real use doesn't.
function Read-All {
    $cpu = @{}
    $list = Get-Process | Where-Object { $_.Name -match $steam -or ($name -ne 'None' -and $_.Name -match $families[$name]) }
    foreach ($p in $list) { $cpu[$p.Id] = [pscustomobject]@{ Name = $p.Name; Cycles = [Cycles]::Of($p.Id); Ram = $p.PrivateMemorySize64 } }
    $at = [Diagnostics.Stopwatch]::GetTimestamp()
    $gpu = @{}; $vram = 0
    foreach ($s in (Get-Counter '\GPU Engine(*)\Utilization Percentage', '\GPU Process Memory(*)\Total Committed' -ErrorAction SilentlyContinue).CounterSamples) {
        if ($s.InstanceName -notmatch '^pid_(\d+)_') { continue }
        $id = [int]$Matches[1]
        if (-not $cpu.ContainsKey($id) -or $cpu[$id].Name -match $steam) { continue }
        if ($s.Path -match 'total committed') { $vram += $s.RawValue } else { $gpu[$s.InstanceName] = @($s.RawValue, $s.Timestamp100NSec) }
    }
    [pscustomobject]@{ Cpu = $cpu; At = $at; Gpu = $gpu; Vram = $vram }
}

"Measuring: $name, for $Seconds seconds. Leave everything as it is."
$rate = [Cycles]::PerSecond()
$a = Read-All; Start-Sleep $Seconds; $b = Read-All
$time = ($b.At - $a.At) / [Diagnostics.Stopwatch]::Frequency
$use = foreach ($id in $b.Cpu.Keys) {
    $p = $b.Cpu[$id]; $before = if ($a.Cpu[$id]) { $a.Cpu[$id].Cycles } else { 0 }
    [pscustomobject]@{ Process = $p.Name; Cpu = ($p.Cycles - $before) / $rate / $time * 100; RamMB = $p.Ram / 1MB }
}
$use | Sort-Object Cpu -Descending | Format-Table Process, @{n = 'CPU % of a core'; e = { '{0:n2}' -f $_.Cpu } }, @{n = 'RAM MB'; e = { '{0:n0}' -f $_.RamMB } } -AutoSize | Out-String
$gpu = ($b.Gpu.Keys | Where-Object { $a.Gpu[$_] } | ForEach-Object { ($b.Gpu[$_][0] - $a.Gpu[$_][0]) / ($b.Gpu[$_][1] - $a.Gpu[$_][1]) * 100 } | Measure-Object -Sum).Sum
$own = @($use | Where-Object Process -NotMatch $steam)
$sum = { param($rows, $what) [math]::Round(($rows | Measure-Object $what -Sum).Sum, 2) }
New-Item -ItemType Directory -Force (Split-Path $log) | Out-Null
[pscustomobject]@{
    When = Get-Date -Format 'dd MMM HH:mm'; Overlay = $name; Note = $Note; Processes = $own.Count
    'CPU %core' = & $sum $own Cpu; 'RAM MB' = [math]::Round((& $sum $own RamMB)); 'GPU %' = [math]::Round($gpu, 2); 'VRAM MB' = [math]::Round($b.Vram / 1MB)
    'SteamVR CPU %core' = & $sum @($use | Where-Object Process -Match $steam) Cpu
} | Export-Csv $log -Append -NoTypeInformation
Show-Results
