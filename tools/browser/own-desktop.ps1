# SPDX-License-Identifier: MPL-2.0
# Runs a command on a Windows desktop of its own (CreateDesktop), so the windows it opens are never on the person's
# screen, take no focus and get none of their input; what it starts in turn opens on the same desktop. Its input and
# output are this script's, and so is its exit code. Everything it started ends with it, a program that detached
# itself too (a job object). A window there is never the foreground one: a scene that needs the focus, the system's own
# drag and drop, or a dialog of the system's is not for it. It mutes nothing.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File own-desktop.ps1 PROGRAM [ARG...]
$ErrorActionPreference = "Stop"
if ($args.Count -eq 0) {
  [Console]::Error.WriteLine("usage: own-desktop.ps1 PROGRAM [ARG...]")
  exit 2
}
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;

public static class OwnDesktop {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct Startup {
    public int Size; public string Reserved, Desktop, Title;
    public int X, Y, Width, Height, Columns, Rows, Fill, Flags; public short Show, Reserved2;
    public IntPtr Reserved3, Input, Output, Error;
  }
  [StructLayout(LayoutKind.Sequential)] struct Started { public IntPtr Process, Thread; public int ProcessId, ThreadId; }
  // JOBOBJECT_EXTENDED_LIMIT_INFORMATION: its basic limits, the I/O counters, the memory limits
  [StructLayout(LayoutKind.Sequential)]
  struct Limits {
    public long ProcessTime, JobTime; public uint Flags; public UIntPtr MinSet, MaxSet; public uint Processes;
    public UIntPtr Affinity; public uint Priority, Scheduling; public ulong R, W, O, RB, WB, OB;
    public UIntPtr ProcessMemory, JobMemory, PeakProcess, PeakJob;
  }
  const int UseHandles = 0x100, Suspended = 4, ExtendedLimits = 9, HandleInherit = 1;
  const uint KillOnClose = 0x2000, AllAccess = 0x10000000, Forever = 0xFFFFFFFF;

  [DllImport("user32", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern IntPtr CreateDesktopW(string name, IntPtr device, IntPtr mode, int flags, uint access, IntPtr security);
  [DllImport("user32")] static extern bool CloseDesktop(IntPtr desktop);
  [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CreateProcessW(string program, StringBuilder line, IntPtr process, IntPtr thread, bool inherit,
    int flags, IntPtr environment, string folder, ref Startup startup, out Started started);
  [DllImport("kernel32", SetLastError = true)] static extern IntPtr CreateJobObjectW(IntPtr security, IntPtr name);
  [DllImport("kernel32", SetLastError = true)]
  static extern bool SetInformationJobObject(IntPtr job, int what, ref Limits limits, int size);
  [DllImport("kernel32", SetLastError = true)] static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
  [DllImport("kernel32")] static extern bool TerminateProcess(IntPtr process, uint code);
  [DllImport("kernel32")] static extern uint ResumeThread(IntPtr thread);
  [DllImport("kernel32")] static extern uint WaitForSingleObject(IntPtr handle, uint ms);
  [DllImport("kernel32")] static extern bool GetExitCodeProcess(IntPtr process, out int code);
  [DllImport("kernel32")] static extern IntPtr GetStdHandle(int which);
  [DllImport("kernel32")] static extern bool SetHandleInformation(IntPtr handle, int mask, int flags);
  [DllImport("kernel32")] static extern bool CloseHandle(IntPtr handle);

  static Exception Last(string what) { return new Win32Exception(Marshal.GetLastWin32Error(), what); }

  // one argument as the C runtime reads it back
  static string Quoted(string a) {
    if (a.Length > 0 && a.IndexOfAny(new[] { ' ', '\t', '\n', '"' }) < 0) return a;
    var s = new StringBuilder("\"");
    int slashes = 0;
    foreach (char c in a) {
      if (c == '\\') { slashes++; continue; }
      s.Append('\\', c == '"' ? 2 * slashes + 1 : slashes).Append(c);
      slashes = 0;
    }
    return s.Append('\\', 2 * slashes).Append('"').ToString();
  }

  public static int Run(string[] command) {
    string name = "ngfxe-" + Guid.NewGuid().ToString("N");
    IntPtr desktop = CreateDesktopW(name, IntPtr.Zero, IntPtr.Zero, 0, AllAccess, IntPtr.Zero);
    if (desktop == IntPtr.Zero) throw Last("no desktop of its own");
    IntPtr job = CreateJobObjectW(IntPtr.Zero, IntPtr.Zero);
    var limits = new Limits { Flags = KillOnClose };
    if (job == IntPtr.Zero || !SetInformationJobObject(job, ExtendedLimits, ref limits, Marshal.SizeOf(limits))) throw Last("no job object");
    var startup = new Startup { Desktop = name, Flags = UseHandles, Input = GetStdHandle(-10), Output = GetStdHandle(-11), Error = GetStdHandle(-12) };
    startup.Size = Marshal.SizeOf(startup);
    foreach (IntPtr h in new[] { startup.Input, startup.Output, startup.Error }) SetHandleInformation(h, HandleInherit, HandleInherit);
    var line = new StringBuilder(string.Join(" ", Array.ConvertAll(command, Quoted)));
    Started started;
    if (!CreateProcessW(null, line, IntPtr.Zero, IntPtr.Zero, true, Suspended, IntPtr.Zero, null, ref startup, out started)) throw Last("cannot start " + command[0]);
    if (!AssignProcessToJobObject(job, started.Process)) {
      Exception e = Last("not in its job object");
      TerminateProcess(started.Process, 1);
      throw e;
    }
    ResumeThread(started.Thread);
    WaitForSingleObject(started.Process, Forever);
    int code;
    GetExitCodeProcess(started.Process, out code);
    CloseHandle(started.Thread);
    CloseHandle(started.Process);
    CloseHandle(job);
    CloseDesktop(desktop);
    return code;
  }
}
'@
exit [OwnDesktop]::Run([string[]]$args)
