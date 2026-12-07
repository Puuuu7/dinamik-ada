using System;
using System.Diagnostics;
using System.IO;
using System.Threading;
using Microsoft.Win32;

namespace DinamikAda
{
    /// <summary>
    /// Kurulum: yonetici izni gerektirmez. Program %LOCALAPPDATA%\Programs\DinamikAda klasorune kopyalanir,
    /// Baslat menusu kisayolu, "Windows ile baslat" kaydi ve "Uygulamalar" listesindeki kaldirma kaydi olusturulur.
    /// </summary>
    internal static class Installer
    {
        public const string AppName = "Dinamik Ada";
        public const string ExeName = "DinamikAda.exe";
        public const string QuitEventName = @"Local\DinamikAda.Quit";
        private const string UninstallKey = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\DinamikAda";
        private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
        private const string RunValue = "DinamikAda";

        public static string Version =>
            typeof(Installer).Assembly.GetName().Version is Version v ? $"{v.Major}.{v.Minor}.{v.Build}" : "1.0.0";

        public static string InstallDir =>
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", "DinamikAda");

        public static string InstalledExe => Path.Combine(InstallDir, ExeName);

        public static bool IsInstalled => File.Exists(InstalledExe);

        public static bool RunningFromInstallDir
        {
            get
            {
                var dir = Path.GetDirectoryName(Environment.ProcessPath ?? "") ?? "";
                return string.Equals(dir.TrimEnd('\\'), InstallDir.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase);
            }
        }

        private static string StartMenuShortcut =>
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), AppName + ".lnk");

        private static string DesktopShortcut =>
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), AppName + ".lnk");

        public static bool HasDesktopShortcut => File.Exists(DesktopShortcut);

        public static bool AutoStart
        {
            get
            {
                using var key = Registry.CurrentUser.OpenSubKey(RunKey);
                return key?.GetValue(RunValue) != null;
            }
        }

        public static void SetAutoStart(bool on, string exePath = null)
        {
            using var key = Registry.CurrentUser.CreateSubKey(RunKey);
            if (on) key.SetValue(RunValue, "\"" + (exePath ?? Environment.ProcessPath) + "\"");
            else key.DeleteValue(RunValue, false);
        }

        /// <summary>Calisan adayi once kibarca kapatir (olay sinyali), kapanmazsa sonlandirir.</summary>
        public static void StopRunningInstances()
        {
            try
            {
                if (EventWaitHandle.TryOpenExisting(QuitEventName, out var ev))
                {
                    using (ev) ev.Set();
                }
            }
            catch { }

            foreach (var p in Process.GetProcessesByName(Path.GetFileNameWithoutExtension(ExeName)))
            {
                try
                {
                    if (p.Id == Environment.ProcessId) continue;
                    if (!p.WaitForExit(4000)) { p.Kill(); p.WaitForExit(3000); }
                }
                catch { }
                finally { p.Dispose(); }
            }
        }

        public static void Install(bool autoStart, bool desktopShortcut)
        {
            StopRunningInstances();
            Directory.CreateDirectory(InstallDir);

            var source = Environment.ProcessPath;
            Exception last = null;
            for (int i = 0; i < 15; i++)
            {
                try { File.Copy(source, InstalledExe, true); last = null; break; }
                catch (Exception ex) { last = ex; Thread.Sleep(300); }
            }
            if (last != null) throw last;

            CreateShortcut(StartMenuShortcut, InstalledExe);
            if (desktopShortcut) CreateShortcut(DesktopShortcut, InstalledExe);
            else TryDelete(DesktopShortcut);

            SetAutoStart(autoStart, InstalledExe);

            using var key = Registry.CurrentUser.CreateSubKey(UninstallKey);
            key.SetValue("DisplayName", AppName);
            key.SetValue("DisplayVersion", Version);
            key.SetValue("Publisher", AppName);
            key.SetValue("DisplayIcon", InstalledExe + ",0");
            key.SetValue("InstallLocation", InstallDir);
            key.SetValue("UninstallString", "\"" + InstalledExe + "\" --uninstall");
            key.SetValue("QuietUninstallString", "\"" + InstalledExe + "\" --uninstall --quiet");
            key.SetValue("NoModify", 1, RegistryValueKind.DWord);
            key.SetValue("NoRepair", 1, RegistryValueKind.DWord);
            key.SetValue("EstimatedSize", (int)(new FileInfo(InstalledExe).Length / 1024), RegistryValueKind.DWord);
            key.SetValue("InstallDate", DateTime.Now.ToString("yyyyMMdd"));
        }

        private static void CreateShortcut(string lnk, string target)
        {
            var type = Type.GetTypeFromProgID("WScript.Shell");
            if (type == null) return;
            dynamic shell = Activator.CreateInstance(type);
            try
            {
                dynamic sc = shell.CreateShortcut(lnk);
                sc.TargetPath = target;
                sc.WorkingDirectory = Path.GetDirectoryName(target);
                sc.IconLocation = target + ",0";
                sc.Description = AppName;
                sc.Save();
            }
            finally
            {
                System.Runtime.InteropServices.Marshal.FinalReleaseComObject(shell);
            }
        }

        /// <summary>
        /// Kurulu kopya kendini silemeyecegi icin, kaldirmayi %TEMP% altindaki bir kopyaya devreder.
        /// </summary>
        public static void BeginUninstallFromInstalledCopy(bool quiet)
        {
            var tmp = Path.Combine(Path.GetTempPath(), "DinamikAda-Kaldir.exe");
            File.Copy(Environment.ProcessPath, tmp, true);
            Process.Start(new ProcessStartInfo(tmp, "--uninstall-now" + (quiet ? " --quiet" : "")) { UseShellExecute = false });
        }

        public static void UninstallNow(bool deleteSelfAfter)
        {
            StopRunningInstances();

            for (int i = 0; i < 15 && Directory.Exists(InstallDir); i++)
            {
                try { Directory.Delete(InstallDir, true); }
                catch { Thread.Sleep(300); }
            }

            TryDelete(StartMenuShortcut);
            TryDelete(DesktopShortcut);
            try { SetAutoStart(false); } catch { }
            try { Registry.CurrentUser.DeleteSubKeyTree(UninstallKey, false); } catch { }

            // Ayarlar, pano gecmisi ve tek dosya paketinin %TEMP% altina actigi dosyalar
            try { if (Directory.Exists(AppSettings.DataDir)) Directory.Delete(AppSettings.DataDir, true); } catch { }
            foreach (var name in new[] { "DinamikAda", "DinamikAda-Setup" })
            {
                try
                {
                    var extract = Path.Combine(Path.GetTempPath(), ".net", name);
                    if (Directory.Exists(extract)) Directory.Delete(extract, true);
                }
                catch { }
            }

            if (deleteSelfAfter)
            {
                var self = Environment.ProcessPath;
                Process.Start(new ProcessStartInfo("cmd.exe",
                    $"/c ping 127.0.0.1 -n 3 > nul & del /f /q \"{self}\"")
                { CreateNoWindow = true, UseShellExecute = false, WindowStyle = ProcessWindowStyle.Hidden });
            }
        }

        private static void TryDelete(string path)
        {
            try { if (File.Exists(path)) File.Delete(path); } catch { }
        }
    }
}
