using System;
using System.Diagnostics;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Input;
using System.Windows.Media.Animation;

namespace DinamikAda
{
    public partial class SetupWindow : Window
    {
        public SetupWindow()
        {
            InitializeComponent();
            bool installed = Installer.IsInstalled;
            BtnInstall.Content = installed ? "Güncelle" : "Kur";
            BtnUninstall.Visibility = installed ? Visibility.Visible : Visibility.Collapsed;
            if (installed)
            {
                try { ChkAutoStart.IsChecked = Installer.AutoStart; } catch { }
                ChkDesktop.IsChecked = Installer.HasDesktopShortcut;
            }
            LocationRun.Text = Installer.InstallDir;
            Loaded += (s, e) => StartDemo();
        }

        // Ust kisimdaki hap acilip kapanarak adanin nasil calistigini gosterir.
        private void StartDemo()
        {
            DemoBars.Playing = true;
            var a = new DoubleAnimationUsingKeyFrames { RepeatBehavior = RepeatBehavior.Forever };
            var ease = new BackEase { Amplitude = 0.35, EasingMode = EasingMode.EaseOut };
            a.KeyFrames.Add(new DiscreteDoubleKeyFrame(130, KeyTime.FromTimeSpan(TimeSpan.Zero)));
            a.KeyFrames.Add(new DiscreteDoubleKeyFrame(130, KeyTime.FromTimeSpan(TimeSpan.FromSeconds(1.6))));
            a.KeyFrames.Add(new EasingDoubleKeyFrame(250, KeyTime.FromTimeSpan(TimeSpan.FromSeconds(2.1)), ease));
            a.KeyFrames.Add(new DiscreteDoubleKeyFrame(250, KeyTime.FromTimeSpan(TimeSpan.FromSeconds(3.8))));
            a.KeyFrames.Add(new EasingDoubleKeyFrame(130, KeyTime.FromTimeSpan(TimeSpan.FromSeconds(4.2)),
                new CubicEase { EasingMode = EasingMode.EaseOut }));
            DemoPill.BeginAnimation(WidthProperty, a);
        }

        private void Window_Drag(object sender, MouseButtonEventArgs e)
        {
            if (e.ButtonState == MouseButtonState.Pressed) { try { DragMove(); } catch { } }
        }

        private void Close_Click(object sender, RoutedEventArgs e) => Close();

        private void SetBusy(bool busy)
        {
            BtnInstall.IsEnabled = !busy;
            BtnCancel.IsEnabled = !busy;
            BtnUninstall.IsEnabled = !busy;
            ChkAutoStart.IsEnabled = !busy;
            ChkDesktop.IsEnabled = !busy;
        }

        private void ShowError(string text)
        {
            StatusText.Text = text;
            StatusText.Visibility = Visibility.Visible;
        }

        private async void Install_Click(object sender, RoutedEventArgs e)
        {
            SetBusy(true);
            StatusText.Visibility = Visibility.Collapsed;
            BtnInstall.Content = "Kuruluyor…";
            bool auto = ChkAutoStart.IsChecked == true;
            bool desktop = ChkDesktop.IsChecked == true;
            try
            {
                await Task.Run(() => Installer.Install(auto, desktop));
            }
            catch (Exception ex)
            {
                ShowError("Kurulum tamamlanamadı: " + ex.Message);
                BtnInstall.Content = Installer.IsInstalled ? "Güncelle" : "Kur";
                SetBusy(false);
                return;
            }
            BtnInstall.Content = "Kuruldu ✓";
            try { Process.Start(new ProcessStartInfo(Installer.InstalledExe) { UseShellExecute = true }); } catch { }
            await Task.Delay(900);
            Close();
        }

        private async void Uninstall_Click(object sender, RoutedEventArgs e)
        {
            if (MessageBox.Show(this, "Dinamik Ada bilgisayarınızdan kaldırılsın mı?\nAyarlar ve pano geçmişi de silinir.",
                    Installer.AppName, MessageBoxButton.YesNo, MessageBoxImage.Question) != MessageBoxResult.Yes) return;
            SetBusy(true);
            try
            {
                await Task.Run(() => Installer.UninstallNow(deleteSelfAfter: false));
            }
            catch (Exception ex)
            {
                ShowError("Kaldırma tamamlanamadı: " + ex.Message);
                SetBusy(false);
                return;
            }
            MessageBox.Show(this, "Dinamik Ada kaldırıldı.", Installer.AppName, MessageBoxButton.OK, MessageBoxImage.Information);
            Close();
        }
    }
}
