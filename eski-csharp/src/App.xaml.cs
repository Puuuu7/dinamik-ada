using System;
using System.IO;
using System.Linq;
using System.Threading;
using System.Windows;
using System.Windows.Threading;

namespace DinamikAda
{
    /// <summary>
    /// Ayni exe iki is gorur:
    ///  - kurulum klasoru disindan acilirsa (DinamikAda-Setup.exe) kurulum penceresini gosterir,
    ///  - kurulum klasorunden (ya da --run ile) acilirsa adayi calistirir.
    /// </summary>
    public partial class App : Application
    {
        private Mutex _mutex;
        private System.Windows.Forms.NotifyIcon _tray;
        private IslandWindow _island;

        protected override void OnStartup(StartupEventArgs e)
        {
            base.OnStartup(e);
            DispatcherUnhandledException += OnUnhandled;
            AppDomain.CurrentDomain.UnhandledException += (s, a) => Log(a.ExceptionObject?.ToString());
            System.Threading.Tasks.TaskScheduler.UnobservedTaskException += (s, a) => { Log(a.Exception?.ToString()); a.SetObserved(); };
            var args = e.Args.Select(a => a.ToLowerInvariant()).ToArray();
            bool quiet = args.Contains("--quiet");

            if (args.Contains("--uninstall-now"))
            {
                Installer.UninstallNow(deleteSelfAfter: true);
                if (!quiet) MessageBox.Show("Dinamik Ada bilgisayarınızdan kaldırıldı.", Installer.AppName,
                    MessageBoxButton.OK, MessageBoxImage.Information);
                Shutdown();
                return;
            }

            if (args.Contains("--uninstall"))
            {
                if (quiet || MessageBox.Show("Dinamik Ada bilgisayarınızdan kaldırılsın mı?", Installer.AppName,
                        MessageBoxButton.YesNo, MessageBoxImage.Question) == MessageBoxResult.Yes)
                {
                    if (Installer.RunningFromInstallDir) Installer.BeginUninstallFromInstalledCopy(quiet);
                    else Installer.UninstallNow(deleteSelfAfter: false);
                }
                Shutdown();
                return;
            }

            if (args.Contains("--run") || Installer.RunningFromInstallDir)
            {
                StartIsland();
                return;
            }

            var setup = new SetupWindow();
            setup.Closed += (s, a) => Shutdown();
            setup.Show();
        }

        private void StartIsland()
        {
            _mutex = new Mutex(true, @"Local\DinamikAda.Island", out bool created);
            if (!created)
            {
                Shutdown();
                return;
            }

            // Kurulum/guncelleme "kapan" dediginde duzgunce cik.
            var quit = new EventWaitHandle(false, EventResetMode.AutoReset, Installer.QuitEventName);
            var t = new Thread(() =>
            {
                quit.WaitOne();
                Dispatcher.BeginInvoke(new Action(Shutdown));
            }) { IsBackground = true };
            t.Start();

            _island = new IslandWindow();
            _island.Show();

            _tray = new System.Windows.Forms.NotifyIcon
            {
                Text = Installer.AppName,
                Visible = true,
            };
            try { _tray.Icon = System.Drawing.Icon.ExtractAssociatedIcon(Environment.ProcessPath); } catch { }
            var menu = new System.Windows.Forms.ContextMenuStrip();
            menu.Items.Add("Ayarlar", null, (s, a) => _island.OpenTab("settings"));
            menu.Items.Add("Pano geçmişi", null, (s, a) => _island.OpenTab("clipboard"));
            menu.Items.Add(new System.Windows.Forms.ToolStripSeparator());
            menu.Items.Add("Çıkış", null, (s, a) => Shutdown());
            _tray.ContextMenuStrip = menu;
            _tray.MouseClick += (s, a) =>
            {
                if (a.Button == System.Windows.Forms.MouseButtons.Left) _island.OpenTab("home");
            };
        }

        protected override void OnExit(ExitEventArgs e)
        {
            if (_tray != null) { _tray.Visible = false; _tray.Dispose(); }
            _island?.Shutdown();
            base.OnExit(e);
        }

        private void OnUnhandled(object sender, DispatcherUnhandledExceptionEventArgs e)
        {
            Log(e.Exception.ToString());
            e.Handled = true;
        }

        private static void Log(string text)
        {
            try
            {
                Directory.CreateDirectory(AppSettings.DataDir);
                File.AppendAllText(Path.Combine(AppSettings.DataDir, "hata.log"),
                    $"[{DateTime.Now:yyyy-MM-dd HH:mm:ss}] {text}\r\n\r\n");
            }
            catch { }
        }
    }
}
