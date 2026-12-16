using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

// This launcher joins its own kill-on-close job before it starts the worker.
// Its job handle is non-inheritable. Exiting or losing the launcher closes it.
class WindowsJob {
    [DllImport("kernel32.dll")] static extern IntPtr CreateJobObject(IntPtr attr, string name);
    [DllImport("kernel32.dll")] static extern bool SetInformationJobObject(IntPtr job, int info, IntPtr buffer, int length);
    [DllImport("kernel32.dll")] static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint rights, bool inherit, int pid);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr handle, uint timeout);

    // Windows CommandLineToArgvW quoting, including quotes and trailing backslashes.
    static string Quote(string value) {
        var s = new StringBuilder("\"");
        int slash = 0;
        foreach (char c in value) {
            if (c == '\\') { slash++; continue; }
            s.Append('\\', c == '"' ? slash * 2 + 1 : slash);
            s.Append(c);
            slash = 0;
        }
        return s.Append('\\', slash * 2).Append('"').ToString();
    }

    static int Main(string[] args) {
        try {
            var parent = OpenProcess(0x100000, false, int.Parse(args[0])); // SYNCHRONIZE
            if (parent == IntPtr.Zero) return 125;
            var job = CreateJobObject(IntPtr.Zero, null);
            // JOBOBJECT_EXTENDED_LIMIT_INFORMATION. LimitFlags is at offset 16.
            var limits = new byte[IntPtr.Size == 8 ? 144 : 112];
            BitConverter.GetBytes(0x2000).CopyTo(limits, 16); // KILL_ON_JOB_CLOSE
            var buffer = Marshal.AllocHGlobal(limits.Length);
            Marshal.Copy(limits, 0, buffer, limits.Length);
            if (!SetInformationJobObject(job, 9, buffer, limits.Length) ||
                !AssignProcessToJobObject(job, Process.GetCurrentProcess().Handle)) return 125;
            Marshal.FreeHGlobal(buffer);
            var watcher = new Thread(() => {
                WaitForSingleObject(parent, 0xffffffff);
                Environment.Exit(125);
            });
            watcher.IsBackground = true;
            watcher.Start();
            var command = new ProcessStartInfo(args[1]);
            command.UseShellExecute = false;
            command.CreateNoWindow = true;
            command.RedirectStandardInput = true;
            command.RedirectStandardOutput = true;
            command.RedirectStandardError = true;
            var words = new StringBuilder();
            for (int i = 2; i < args.Length; i++) words.Append(Quote(args[i])).Append(' ');
            command.Arguments = words.ToString();
            using (var worker = Process.Start(command)) {
                var output = worker.StandardOutput.BaseStream.CopyToAsync(Console.OpenStandardOutput());
                var error = worker.StandardError.BaseStream.CopyToAsync(Console.OpenStandardError());
                try {
                    Console.OpenStandardInput().CopyTo(worker.StandardInput.BaseStream);
                    worker.StandardInput.Close();
                } catch (System.IO.IOException) { /* Worker closed input early. */ }
                worker.WaitForExit();
                output.Wait();
                error.Wait();
                return worker.ExitCode;
            }
        } catch { return 125; }
    }
}
