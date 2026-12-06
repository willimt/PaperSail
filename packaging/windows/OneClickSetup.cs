using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Windows.Forms;

internal static class OneClickSetup
{
    private static readonly bool Chinese =
        CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "zh";

    private static string Text(string zh, string en) { return Chinese ? zh : en; }

    [STAThread]
    private static int Main(string[] args)
    {
        bool unattended = Array.Exists(args, a => Option(a, "/VERYSILENT") || Option(a, "/SILENT"));
        try
        {
            var options = new List<string> {
                "/SP-", "/NORESTART", "/NORESTARTAPPLICATIONS"
            };
            if (unattended) options.AddRange(new[] { "/SUPPRESSMSGBOXES", "/NOCLOSEAPPLICATIONS" });
            foreach (string arg in args)
            {
                if (!(Option(arg, "/SILENT") || Option(arg, "/VERYSILENT") ||
                    Option(arg, "/NOICONS") || Option(arg, "/LOG") ||
                    arg.StartsWith("/DIR=", StringComparison.OrdinalIgnoreCase) ||
                    arg.StartsWith("/LANG=", StringComparison.OrdinalIgnoreCase) ||
                    arg.StartsWith("/LOG=", StringComparison.OrdinalIgnoreCase)))
                    throw new ArgumentException(Text("无法识别安装参数 ", "Unknown setup option ") + arg);
                // These options cannot contain a literal quotation mark. Double trailing
                // backslashes before the closing quote according to Windows argv rules.
                if (arg.IndexOf('"') >= 0) throw new ArgumentException(arg);
                options.Add("\"" + arg + new string('\\', arg.Length - arg.TrimEnd('\\').Length) + "\"");
            }

            var assembly = Assembly.GetExecutingAssembly();
            var roots = new[] {
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                Path.GetDirectoryName(assembly.Location)
            };
            Exception lastError = null;
            foreach (string root in roots)
            {
                if (String.IsNullOrEmpty(root)) continue;
                string work = Path.Combine(root, "PaperSail-setup-" + Guid.NewGuid().ToString("N"));
                string engine = Path.Combine(work, "installer.exe");
                bool created = false;
                bool started = false;
                try
                {
                    CreatePrivateDirectory(work);
                    created = true;
                    using (var source = assembly.GetManifestResourceStream("PaperSail.Setup"))
                    using (var dest = new FileStream(engine, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                        source.CopyTo(dest);
                    var start = new ProcessStartInfo(engine, String.Join(" ", options)) {
                        UseShellExecute = false, WorkingDirectory = work
                    };
                    start.EnvironmentVariables["TMP"] = work;
                    start.EnvironmentVariables["TEMP"] = work;
                    start.EnvironmentVariables["PAPERSAIL_SETUP_WORK"] = work;
                    start.EnvironmentVariables["PAPERSAIL_SETUP_SOURCE_DIR"] = Path.GetDirectoryName(assembly.Location);
                    start.EnvironmentVariables["PAPERSAIL_PARENT_TMP"] = Environment.GetEnvironmentVariable("TMP") ?? "";
                    start.EnvironmentVariables["PAPERSAIL_PARENT_TEMP"] = Environment.GetEnvironmentVariable("TEMP") ?? "";
                    using (var child = Process.Start(start))
                    {
                        started = true;
                        child.WaitForExit();
                        if (child.ExitCode != 0)
                        {
                            lastError = new IOException(Text("安装程序返回错误 ", "Setup returned error ") + child.ExitCode);
                            // Inno code 1 is a failure before setup initialized.
                            if (child.ExitCode == 1) continue;
                            // The interactive wizard has already reported the specific
                            // error or accepted Cancel. Do not display a second dialog.
                            return child.ExitCode;
                        }
                    }
                    return 0;
                }
                catch (Exception e)
                {
                    if (started) throw;
                    lastError = e;
                }
                finally
                {
                    if (created)
                    {
                        try { Directory.Delete(work, true); }
                        catch (IOException) { }
                        catch (UnauthorizedAccessException) { }
                    }
                }
            }
            throw new IOException(Text("无法准备安装。", "Could not prepare setup.") +
                (lastError == null ? "" : Environment.NewLine + lastError.Message));
        }
        catch (Exception e)
        {
            if (!unattended) MessageBox.Show(e.Message, Text("PaperSail 安装", "PaperSail Setup"),
                MessageBoxButtons.OK, MessageBoxIcon.Error);
            return 1;
        }
    }

    private static bool Option(string value, string name)
    {
        return String.Equals(value, name, StringComparison.OrdinalIgnoreCase);
    }

    private static void CreatePrivateDirectory(string path)
    {
        var acl = new DirectorySecurity();
        acl.SetAccessRuleProtection(true, false);
        using (var identity = WindowsIdentity.GetCurrent())
        {
            foreach (var sid in new[] { identity.User,
                new SecurityIdentifier(WellKnownSidType.LocalSystemSid, null),
                new SecurityIdentifier(WellKnownSidType.BuiltinAdministratorsSid, null) })
                acl.AddAccessRule(new FileSystemAccessRule(sid, FileSystemRights.FullControl,
                    InheritanceFlags.ContainerInherit | InheritanceFlags.ObjectInherit,
                    PropagationFlags.None, AccessControlType.Allow));
        }
        Directory.CreateDirectory(path, acl);
    }
}
