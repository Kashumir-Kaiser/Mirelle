// B01 lab client for a disposable Windows 11 x64 image. Loaded by
// install.ps1 after verification. C# 5 for Windows PowerShell 5.1.
// Requires a clean, unobstructed desktop. No global input or screen capture.
using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

namespace MirelleLab
{
    public sealed class Trial
    {
        public long reader_us;
        public long tray_us;
        public long picker_us;
        public string route;
    }

    public static class Activation
    {
        const string ReaderClass = "Mirelle.Archivist.v1";
        const string PickerTitle = "Choose local PDFs, PNGs or JPEGs";
        const uint Tray = 0x8000 + 141, ButtonUp = 0x202, Close = 0x10;
        const int TraySelect = (1 << 16) | 1025;
        const uint HungOrExited = 0x22;

        [StructLayout(LayoutKind.Sequential)]
        struct Rect
        {
            public int Left, Top, Right, Bottom;
            public bool HasArea { get { return Right > Left && Bottom > Top; } }
        }
        [StructLayout(LayoutKind.Sequential)]
        struct Icon
        {
            public uint Size;
            public IntPtr Window;
            public uint Id;
            public Guid Guid;
        }

        [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
        static extern IntPtr FindWindowW(string className, string title);
        [DllImport("user32.dll")]
        static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll")]
        static extern bool IsWindowEnabled(IntPtr window);
        [DllImport("user32.dll")]
        static extern uint GetWindowThreadProcessId(IntPtr window, out uint id);
        [DllImport("user32.dll")]
        static extern bool GetWindowRect(IntPtr window, out Rect rect);
        [DllImport("user32.dll", ExactSpelling=true)]
        static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, UIntPtr w, IntPtr l,
                                                uint flags, uint ms, out UIntPtr result);
        [DllImport("user32.dll", ExactSpelling=true)]
        static extern bool PostMessageW(IntPtr window, uint message, UIntPtr w, IntPtr l);
        [DllImport("shell32.dll", ExactSpelling=true)]
        static extern int Shell_NotifyIconGetRect(ref Icon icon, out Rect rect);
        [DllImport("kernel32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
        static extern int GetPackageFullName(IntPtr process, ref uint length, StringBuilder name);

        static long Micros(Stopwatch clock)
        {
            return (long)(clock.ElapsedTicks * (1000000.0 / Stopwatch.Frequency));
        }

        static int Owner(IntPtr window)
        {
            uint id;
            return window != IntPtr.Zero && GetWindowThreadProcessId(window, out id) != 0
                ? checked((int)id) : 0;
        }

        static bool Ready(IntPtr window)
        {
            Rect rect;
            UIntPtr result;
            return window != IntPtr.Zero && IsWindowVisible(window) && IsWindowEnabled(window) &&
                GetWindowRect(window, out rect) && rect.HasArea &&
                SendMessageTimeoutW(window, 0, UIntPtr.Zero, IntPtr.Zero, HungOrExited, 200, out result) != IntPtr.Zero;
        }

        static bool Listed(IntPtr reader)
        {
            Icon icon = new Icon { Window = reader, Id = 1, Size = (uint)Marshal.SizeOf(typeof(Icon)) };
            Rect r;
            return Shell_NotifyIconGetRect(ref icon, out r) == 0 && r.HasArea;
        }

        static void Verify(Process child, string fullName, string executable)
        {
            uint n = 512;
            StringBuilder name = new StringBuilder((int)n);
            if (child.HasExited || GetPackageFullName(child.Handle, ref n, name) != 0 ||
                !String.Equals(name.ToString(), fullName, StringComparison.Ordinal) ||
                !String.Equals(child.MainModule.FileName, executable, StringComparison.OrdinalIgnoreCase))
                throw new InvalidOperationException("Unexpected process or installed package. No input sent.");
        }

        static void Post(Process process, IntPtr window, uint message, int value)
        {
            if (process.HasExited || Owner(window) != process.Id ||
                !PostMessageW(window, message, UIntPtr.Zero, new IntPtr(value)))
                throw new InvalidOperationException("The verified application lost the selected window.");
        }

        static void Wait(Stopwatch clock, Func<bool> predicate, string what)
        {
            while (clock.ElapsedMilliseconds < 20000)
            {
                if (predicate()) return;
                Thread.Sleep(2);
            }
            throw new TimeoutException("Timeout waiting for " + what);
        }

        static void Open(string family)
        {
            string explorer = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "explorer.exe");
            using (Process caller = Process.Start(new ProcessStartInfo(explorer,
                @"shell:AppsFolder\" + family + "!Mirelle") { UseShellExecute = false }))
            {
                if (caller == null) throw new InvalidOperationException("Failed to call Explorer.");
            }
        }

        static long Picker(Stopwatch clock, Process shell, IntPtr reader)
        {
            IntPtr dialog = IntPtr.Zero;
            Wait(clock, delegate {
                if (shell.HasExited) throw new InvalidOperationException("Application exited before picker.");
                dialog = FindWindowW("#32770", PickerTitle);
                return Owner(dialog) == shell.Id && Ready(dialog);
            }, "responsive file dialog");
            long elapsed = Micros(clock);
            Post(shell, dialog, Close, 0);
            Wait(Stopwatch.StartNew(), delegate {
                return Owner(dialog) != shell.Id && Owner(reader) == shell.Id && Ready(reader);
            }, "picker cancellation");
            return elapsed;
        }

        // Only the two operations needed by the installed diagnostics test.
        // The caller starts a fresh, idle test instance and checks the paper
        // is closed before each action. No input is sent to other processes.
        public static void Support(int id, string fullName, string executable, bool close)
        {
            using (Process shell = Process.GetProcessById(id))
            {
                Verify(shell, fullName, executable);
                IntPtr reader = FindWindowW(ReaderClass, null);
                if (!Ready(reader) || Owner(reader) != id)
                    throw new InvalidOperationException("Missing the verified test reader.");
                if (!close)
                {
                    Post(shell, reader, 0x007B, -1); // WM_CONTEXTMENU, keyboard invocation
                    return;
                }
                Post(shell, reader, Close, 0);
                if (!shell.WaitForExit(10000) || shell.ExitCode != 0)
                    throw new InvalidOperationException("The diagnostic session did not quit normally.");
            }
        }

        // A separate path for an externally verified portable test tree.
        // Never accept an installed process as the portable candidate.
        public static Trial Portable(string executable, bool tray, bool leaveOpen)
        {
            if (IntPtr.Size != 8 || !Path.IsPathRooted(executable) ||
                Path.GetFileName(executable) != "Mirelle.exe" ||
                FindWindowW(ReaderClass, null) != IntPtr.Zero)
                throw new InvalidOperationException("Expected one new x64 portable reader.");
            Trial row = new Trial { route = tray ? "tray-event" : "reader" };
            ProcessStartInfo start = new ProcessStartInfo(executable) {
                UseShellExecute = true, WorkingDirectory = Path.GetDirectoryName(executable)
            };
            Stopwatch clock = Stopwatch.StartNew();
            using (Process shell = Process.Start(start))
            {
                if (shell == null) throw new InvalidOperationException("Launch failed.");
                IntPtr reader = IntPtr.Zero;
                Wait(clock, delegate {
                    if (shell.HasExited) throw new InvalidOperationException("Early exit.");
                    reader = FindWindowW(ReaderClass, null);
                    return Owner(reader) == shell.Id && Ready(reader);
                }, "portable reader");
                row.reader_us = Micros(clock);
                uint length = 0;
                const int NoPackage = 15700;
                if (GetPackageFullName(shell.Handle, ref length, null) != NoPackage ||
                    !String.Equals(shell.MainModule.FileName, executable, StringComparison.OrdinalIgnoreCase))
                    throw new InvalidOperationException("Unexpected portable process.");
                Wait(clock, delegate { return Listed(reader); }, "notification icon");
                row.tray_us = Micros(clock);
                Post(shell, reader, tray ? Tray : ButtonUp, tray ? TraySelect : 0);
                row.picker_us = Picker(clock, shell, reader);
                if (!leaveOpen)
                {
                    Post(shell, reader, Close, 0);
                    if (!shell.WaitForExit(10000) || shell.ExitCode != 0)
                        throw new InvalidOperationException("Unclean portable exit.");
                }
            }
            return row;
        }

        public static Trial Run(string family, string fullName, string executable, bool tray, bool leaveOpen)
        {
            if (IntPtr.Size != 8 || Marshal.SizeOf(typeof(Icon)) != 40 ||
                !family.StartsWith("Mirelle.Desktop_", StringComparison.Ordinal) ||
                !fullName.StartsWith("Mirelle.Desktop_", StringComparison.Ordinal) ||
                Path.GetFileName(executable) != "Mirelle.exe" || !Path.IsPathRooted(executable))
                throw new InvalidOperationException("Invalid test lane or package.");
            if (FindWindowW(ReaderClass, null) != IntPtr.Zero)
                throw new InvalidOperationException("Close the existing reader first.");
            Trial row = new Trial { route = tray ? "tray-event" : "reader" };
            IntPtr reader = IntPtr.Zero;
            Stopwatch clock = Stopwatch.StartNew();
            Open(family);
            Wait(clock, delegate {
                reader = FindWindowW(ReaderClass, null);
                return Ready(reader);
            }, "responsive reader");
            row.reader_us = Micros(clock);
            using (Process shell = Process.GetProcessById(Owner(reader)))
            {
                Verify(shell, fullName, executable);
                Wait(clock, delegate { return Listed(reader); }, "registered notification icon");
                row.tray_us = Micros(clock);
                Post(shell, reader, tray ? Tray : ButtonUp, tray ? TraySelect : 0);
                row.picker_us = Picker(clock, shell, reader);
                if (leaveOpen)
                {
                    // A second activation must route to this original instance.
                    // Dismiss that picker too, leaving a clean reader for N03.
                    Stopwatch again = Stopwatch.StartNew();
                    Open(family);
                    Picker(again, shell, reader);
                    Verify(shell, fullName, executable);
                    if (Owner(reader) != shell.Id || !Listed(reader))
                        throw new InvalidOperationException("Reactivation lost the original window or tray icon.");
                }
                else
                {
                    Post(shell, reader, Close, 0);
                    if (!shell.WaitForExit(10000) || shell.ExitCode != 0)
                        throw new InvalidOperationException("Unclean exit between launches.");
                }
            }
            return row;
        }
    }
}
