# SPDX-License-Identifier: MPL-2.0
# The hang watcher's look inside the processes (`hangwatch.mjs`), with no rights beyond the person's own. Up to three
# parts, each optional:
# - `-Browser PID`: first, the browser's child processes (id, `--type`, start time, switch names) into `-Children` (a
#   restarted GPU process shows a new id and start); its GPU processes join the processes below;
# - unless `-NoThreads`: each given process's thread states twice, `Pause` seconds apart (state, wait reason, CPU time:
#   a spinning thread gains CPU between the two, a waiting one does not);
# - unless `-NoDump`: a minidump of each (MiniDumpWriteDump: thread stacks and registers, loaded modules, handles; not
#   the whole memory).
# The findings go to `-Name` (default `dump.json`). A process that cannot be opened (Chrome's sandbox may refuse) or
# read is recorded there, never fatal.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File hangdump.ps1 -Out DIR [-Pids 1234,5678] [-Browser 1200]
#     [-Children children.json] [-Pause 5] [-NoThreads] [-NoDump] [-Name dump.json]
param(
  [Parameter(Mandatory = $true)][string]$Out,
  [string]$Pids = "",
  [int]$Browser = 0,
  [string]$Children = "children.json",
  [int]$Pause = 5,
  [switch]$NoThreads,
  [switch]$NoDump,
  [string]$Name = "dump.json"
)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $Out | Out-Null

$ids = @($Pids -split "," | Where-Object { $_ -ne "" } | ForEach-Object { [int]$_ })

if ($Browser -gt 0) {
  $kids = @(Get-CimInstance Win32_Process -Filter ("ParentProcessId={0}" -f $Browser) | ForEach-Object {
      $line = "$($_.CommandLine)"
      $type = if ($line -match '--type=(\S+)') { $Matches[1] } else { $null }
      $switches = @([regex]::Matches($line, '(?<=\s)--([A-Za-z0-9-]+)') | ForEach-Object { $_.Groups[1].Value } |
          Select-Object -Unique)
      [pscustomobject]@{
        pid      = [int]$_.ProcessId
        type     = $type
        started  = $_.CreationDate.ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ss.fffZ")
        switches = $switches
      }
    })
  [pscustomobject]@{ browser = $Browser; at = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ss.fffZ"); children = $kids } |
    ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 -Path (Join-Path $Out $Children)
  foreach ($k in $kids) { if ($k.type -eq "gpu-process" -and $ids -notcontains $k.pid) { $ids += $k.pid } }
}

if ($ids.Count -eq 0 -or ($NoThreads -and $NoDump)) { exit 0 }

function Threads([int]$id) {
  $p = Get-Process -Id $id -ErrorAction Stop
  $rows = foreach ($t in $p.Threads) {
    $cpu = $null
    try { $cpu = $t.TotalProcessorTime.TotalMilliseconds } catch { }
    $wait = $null
    if ("$($t.ThreadState)" -eq "Wait") { try { $wait = "$($t.WaitReason)" } catch { } }
    [pscustomobject]@{ id = $t.Id; state = "$($t.ThreadState)"; wait = $wait; cpu_ms = $cpu; priority = $t.CurrentPriority }
  }
  [pscustomobject]@{ name = $p.ProcessName; cpu_ms = $p.TotalProcessorTime.TotalMilliseconds; threads = @($rows) }
}

$first = @{}
$second = @{}
if (-not $NoThreads) {
  foreach ($id in $ids) {
    try { $first[$id] = Threads $id } catch { $first[$id] = [pscustomobject]@{ error = "$($_.Exception.Message)" } }
  }
  Start-Sleep -Seconds $Pause
  foreach ($id in $ids) {
    try { $second[$id] = Threads $id } catch { $second[$id] = [pscustomobject]@{ error = "$($_.Exception.Message)" } }
  }
}

if (-not $NoDump) {
  Add-Type -TypeDefinition @"
using System;
using System.IO;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

public static class HangDump {
  [DllImport("dbghelp.dll", SetLastError = true)]
  static extern bool MiniDumpWriteDump(IntPtr process, uint processId, SafeFileHandle file, uint type,
    IntPtr exceptionParam, IntPtr userStreamParam, IntPtr callbackParam);
  [DllImport("kernel32.dll", SetLastError = true)]
  static extern IntPtr OpenProcess(uint access, bool inherit, uint processId);
  [DllImport("kernel32.dll", SetLastError = true)]
  static extern bool CloseHandle(IntPtr handle);

  // PROCESS_QUERY_INFORMATION | PROCESS_VM_READ
  const uint Access = 0x0400 | 0x0010;
  // MiniDumpWithHandleData | MiniDumpWithUnloadedModules | MiniDumpWithProcessThreadData | MiniDumpWithThreadInfo
  const uint Type = 0x0004 | 0x0020 | 0x0100 | 0x1000;

  /// Writes the dump; the empty string, else why not.
  public static string Write(uint pid, string path) {
    IntPtr h = OpenProcess(Access, false, pid);
    if (h == IntPtr.Zero) return "open: error " + Marshal.GetLastWin32Error();
    try {
      using (FileStream f = new FileStream(path, FileMode.Create, FileAccess.ReadWrite, FileShare.None)) {
        if (!MiniDumpWriteDump(h, pid, f.SafeFileHandle, Type, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero)) {
          return "dump: error " + Marshal.GetLastWin32Error();
        }
      }
      return "";
    } finally {
      CloseHandle(h);
    }
  }
}
"@
}

$result = foreach ($id in $ids) {
  $dump = $null
  $why = "not asked (-NoDump)"
  $pname = $null
  if (-not $NoDump) {
    try {
      $pname = (Get-Process -Id $id -ErrorAction Stop).ProcessName
      $dump = Join-Path $Out ("{0}-{1}.dmp" -f $pname, $id)
      $why = [HangDump]::Write([uint32]$id, $dump)
      if ($why -ne "") { $dump = $null }
    } catch {
      $why = "$($_.Exception.Message)"
    }
  }
  [pscustomobject]@{
    pid = $id; first = $first[$id]; second = $second[$id]; pause_s = $(if ($NoThreads) { $null } else { $Pause })
    dump = $dump; dump_error = $why
  }
}
$result | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 -Path (Join-Path $Out $Name)
foreach ($r in $result) {
  $n = if ($r.second.name) { $r.second.name } elseif ($r.dump) { [IO.Path]::GetFileName($r.dump).Split("-")[0] } else { "?" }
  $line = "{0} {1}: {2}" -f $n, $r.pid, $(if ($r.dump) { "dumped" } elseif ($r.dump_error) { $r.dump_error } else { "no dump" })
  Write-Output $line
}
