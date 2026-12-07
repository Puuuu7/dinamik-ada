using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Media;
using System.Text.RegularExpressions;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using System.Windows.Threading;
using Microsoft.Win32;

namespace DinamikAda
{
    public partial class IslandWindow : Window
    {
        private const double ExpandedW = 460, ExpandedH = 214, HomeH = 240, MiniW = 300, MiniH = 80;

        private static readonly Dictionary<string, (string Glyph, string Name)> TabInfo = new Dictionary<string, (string, string)>
        {
            ["home"] = ("", "Müzik"),
            ["timer"] = ("", "Sayaç"),
            ["clip"] = ("", "Pano"),
            ["shelf"] = ("", "Raf"),
            ["stats"] = ("", "Sistem"),
        };

        private static readonly Brush CardBrush = Frozen(Color.FromRgb(0x1C, 0x1C, 0x1E));
        private static readonly Brush HoverBrush = Frozen(Color.FromRgb(0x2C, 0x2C, 0x2E));
        private static readonly Brush TileHover = Frozen(Color.FromArgb(0x22, 0xFF, 0xFF, 0xFF));
        private static readonly Brush SecondaryBrush = Frozen(Color.FromRgb(0x8E, 0x8E, 0x93));
        private static readonly Brush IconDefault = Frozen(Color.FromArgb(0xE6, 0xFF, 0xFF, 0xFF));
        private static readonly Brush ArtPlaceholder = Frozen(Color.FromRgb(0x2C, 0x2C, 0x2E));
        private static readonly Brush FrameIdle = Frozen(Color.FromRgb(0x48, 0x48, 0x4A));
        private static readonly Brush FrameActive = Frozen(Color.FromRgb(0x0A, 0x84, 0xFF));

        private readonly AppSettings _s = AppSettings.Load();
        private readonly MediaService _media;
        private readonly VolumeService _volume = new VolumeService();
        private readonly ClipboardService _clip = new ClipboardService();
        private readonly StatsService _stats = new StatsService();
        private bool _mini, _hiddenUp;
        private int _slowCount;
        private string _lastTitle;
        private DateTime _revealHold = DateTime.MinValue;
        private int _tickCount;
        private double _lastSliderValue = -1;
        private readonly DispatcherTimer _tick, _volumeTimer, _slowTimer, _hoverTimer, _leaveTimer;
        private readonly Dictionary<string, ImageSource> _iconCache = new Dictionary<string, ImageSource>(StringComparer.OrdinalIgnoreCase);

        private IntPtr _hwnd;
        private bool _expanded, _dragInside, _draggingOut, _loadingSettings;
        private DateTime _hudUntil = DateTime.MinValue, _lastPlayingAt = DateTime.MinValue;
        private DateTime _pinnedUntil = DateTime.MinValue, _outsideSince = DateTime.MaxValue;
        private FrameworkElement _shown;
        private double _targetW = -1, _targetH = -1;
        private int _artVersion = -1;
        private Brush _accent = Brushes.White;
        private DateTime _titleFlashUntil = DateTime.MinValue, _noHoverUntil = DateTime.MinValue;

        // zamanlayici
        private bool _timerActive, _timerPaused, _alert;
        private DateTime _timerEnd, _alertSince;
        private TimeSpan _timerLeft, _timerTotal;

        public static readonly DependencyProperty RadiusProperty = DependencyProperty.Register(
            nameof(Radius), typeof(double), typeof(IslandWindow),
            new PropertyMetadata(16.0, (d, e) => ((IslandWindow)d).ApplyRadius()));

        public double Radius
        {
            get => (double)GetValue(RadiusProperty);
            set => SetValue(RadiusProperty, value);
        }

        private bool IsNotch => _s.Style == "notch";

        public IslandWindow()
        {
            InitializeComponent();

            _media = new MediaService(Dispatcher);
            _media.Changed += OnMediaChanged;
            _volume.Changed += OnVolumeChanged;
            _clip.Enabled = _s.ClipboardHistory;
            _clip.Load();
            _clip.Changed += RenderClip;
            _s.Shelf.RemoveAll(p => !File.Exists(p) && !Directory.Exists(p));

            HomeVolume.UserChanged += v => { _volume.Set((float)v); _volume.Poll(); };
            MiniVolume.UserChanged += v => { _volume.Set((float)v); _volume.Poll(); };

            _tick = new DispatcherTimer(TimeSpan.FromMilliseconds(250), DispatcherPriority.Normal, (s, e) => OnTick(), Dispatcher);
            _volumeTimer = new DispatcherTimer(TimeSpan.FromMilliseconds(120), DispatcherPriority.Background, (s, e) =>
            {
                _volume.Poll();
                UpdateVolumeSliders();
                UpdateAutoHide();
            }, Dispatcher);
            _slowTimer = new DispatcherTimer(TimeSpan.FromSeconds(1), DispatcherPriority.Background, (s, e) => OnSlowTick(), Dispatcher);
            _hoverTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(140) };
            _hoverTimer.Tick += (s, e) =>
            {
                _hoverTimer.Stop();
                if (DateTime.Now >= _noHoverUntil && IsCursorOverShell()) Expand(mini: _s.MinimalHover);
            };
            _leaveTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(380) };
            _leaveTimer.Tick += (s, e) =>
            {
                _leaveTimer.Stop();
                if (_dragInside || _draggingOut || IsCursorOverShell() || DateTime.Now < _pinnedUntil) return;
                Collapse();
            };

            SourceInitialized += OnSourceInitialized;
            Loaded += (s, e) =>
            {
                LoadSettingsUi();
                ApplyTabLayout();
                RenderTabEditor();
                PlaceWindow();
                RenderClip();
                RenderShelf();
                OnMediaChanged();
                _media.Start();
            };
            DpiChanged += (s, e) => PlaceWindow();
            SystemEvents.DisplaySettingsChanged += OnDisplayChanged;
        }

        // ------------------------------------------------------------------ pencere

        private void OnSourceInitialized(object sender, EventArgs e)
        {
            _hwnd = new WindowInteropHelper(this).Handle;
            long ex = Native.GetWindowLongPtr(_hwnd, Native.GWL_EXSTYLE).ToInt64();
            Native.SetWindowLongPtr(_hwnd, Native.GWL_EXSTYLE, new IntPtr(ex | Native.WS_EX_TOOLWINDOW | Native.WS_EX_NOACTIVATE));
            HwndSource.FromHwnd(_hwnd)?.AddHook(WndProc);
            Native.AddClipboardFormatListener(_hwnd);
        }

        private IntPtr WndProc(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
        {
            if (msg == Native.WM_CLIPBOARDUPDATE)
                Dispatcher.BeginInvoke(new Action(_clip.OnClipboardUpdate), DispatcherPriority.Background);
            return IntPtr.Zero;
        }

        private void OnDisplayChanged(object sender, EventArgs e) =>
            Dispatcher.BeginInvoke(new Action(PlaceWindow));

        public void Shutdown()
        {
            try { if (_hwnd != IntPtr.Zero) Native.RemoveClipboardFormatListener(_hwnd); } catch { }
            SystemEvents.DisplaySettingsChanged -= OnDisplayChanged;
            _s.Save();
        }

        private void PlaceWindow()
        {
            Left = Math.Round((SystemParameters.PrimaryScreenWidth - Width) / 2);
            Top = 0;
            Shell.Margin = new Thickness(0, IsNotch ? 0 : 7, 0, 0);
            // hap gorunumunde ust bosluk da adanin parcasi gibi davranir (ekranin en ustu dahil)
            TopGap.Height = Shell.Margin.Top + 2;
            TopGap.Visibility = IsNotch ? Visibility.Collapsed : Visibility.Visible;
            _targetW = _targetH = -1;
            UpdateView();
            ApplyRadius();
        }

        private void ApplyRadius()
        {
            double r = Radius;
            Shell.CornerRadius = IsNotch ? new CornerRadius(0, 0, r, r) : new CornerRadius(r);
        }

        private bool IsCursorOverShell()
        {
            if (!IsVisible || PresentationSource.FromVisual(Shell) == null) return false;
            if (!Native.GetCursorPos(out var pt)) return false;
            var p = Shell.PointFromScreen(new Point(pt.X, pt.Y));
            // ust kenar: hap gorunumunde ekranin ust kenarina kadar olan bosluk da sayilir
            double top = -2 - Shell.Margin.Top;
            return p.X >= -2 && p.Y >= top && p.X <= Shell.ActualWidth + 2 && p.Y <= Shell.ActualHeight + 2;
        }

        // ------------------------------------------------------------------ durum ve animasyon

        private bool ShowMediaCompact() =>
            _s.MediaActivity && _media.HasSession && !string.IsNullOrEmpty(_media.Title) &&
            (_media.IsPlaying || (DateTime.Now - _lastPlayingAt).TotalSeconds < 15);

        private void UpdateView()
        {
            FrameworkElement panel;
            double w, h;
            if (_expanded && _mini) { panel = MiniPanel; w = MiniW; h = MiniH; }
            else if (_expanded) { panel = Expanded; w = ExpandedW; h = ExpandedHeight(); Expanded.Height = h; }
            else if (_alert) { panel = CompactAlert; w = 280; h = 34; }
            else if (DateTime.Now < _hudUntil) { panel = CompactHud; w = 290; h = 32; }
            else if (ShowMediaCompact()) { panel = CompactMedia; w = _timerActive ? 236 : 196; h = 32; }
            else if (_timerActive) { panel = CompactTimer; w = 210; h = 32; }
            else { panel = null; w = IsNotch ? 190 : 160; h = 30; }
            ShowPanel(panel);
            AnimateShell(w, h);
        }

        private double ExpandedHeight()
        {
            if (TabSettings.IsChecked == true)
            {
                PageSettings.Measure(new Size(ExpandedW, double.PositiveInfinity));
                return Math.Ceiling(40 + PageSettings.DesiredSize.Height + 2);
            }
            return TabHome.IsChecked == true ? HomeH : ExpandedH;
        }

        private void AnimateShell(double w, double h)
        {
            if (w == _targetW && h == _targetH) return;
            bool growing = w * h > _targetW * _targetH;
            _targetW = w; _targetH = h;
            var dur = TimeSpan.FromMilliseconds(growing ? 440 : 300);
            IEasingFunction ease = growing
                ? new BackEase { Amplitude = 0.3, EasingMode = EasingMode.EaseOut }
                : new CubicEase { EasingMode = EasingMode.EaseOut };
            Shell.BeginAnimation(WidthProperty, new DoubleAnimation(w, dur) { EasingFunction = ease });
            Shell.BeginAnimation(HeightProperty, new DoubleAnimation(h, dur) { EasingFunction = ease });
            double r = IsNotch ? (_expanded ? 24 : 12) : (_expanded ? 26 : h / 2);
            BeginAnimation(RadiusProperty, new DoubleAnimation(r, dur) { EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut } });
        }

        private void ShowPanel(FrameworkElement panel)
        {
            if (_shown == panel) return;
            var old = _shown;
            _shown = panel;
            if (old != null)
            {
                var fadeOut = new DoubleAnimation(0, TimeSpan.FromMilliseconds(90));
                fadeOut.Completed += (s, e) => { if (_shown != old) old.Visibility = Visibility.Collapsed; };
                old.BeginAnimation(OpacityProperty, fadeOut);
            }
            if (panel != null)
            {
                panel.BeginAnimation(OpacityProperty, null);
                panel.Opacity = 0;
                panel.Visibility = Visibility.Visible;
                panel.BeginAnimation(OpacityProperty, new DoubleAnimation(0, 1, TimeSpan.FromMilliseconds(220))
                {
                    BeginTime = TimeSpan.FromMilliseconds(panel == Expanded || panel == MiniPanel ? 150 : 90),
                });
            }
        }

        /// <summary>mini: sade mod (yalnizca muzik ve ses). Sade moddayken tam acma istenirse buyur.</summary>
        private void Expand(RadioButton tab = null, bool mini = false)
        {
            if (tab != null) tab.IsChecked = true;
            if (_expanded)
            {
                if (_mini && !mini)
                {
                    _mini = false;
                    RefreshActivePage();
                    UpdateView();
                }
                return;
            }
            _expanded = true;
            _mini = mini;
            _outsideSince = DateTime.MaxValue;
            RefreshActivePage();
            UpdateVolumeSliders(force: true);
            UpdateView();
        }

        private void Collapse()
        {
            if (!_expanded) return;
            _expanded = false;
            _mini = false;
            UpdateView();
        }

        // ------------------------------------------------------------------ tam ekran ve kendiliginden gizleme

        /// <summary>
        /// On plandaki pencere ana ekrani tamamen kapliyor mu (oyun, F11 tarayici, tam ekran video)?
        /// Bildirim durumu da kontrol edilir (D3D tam ekran, sunum modu).
        /// </summary>
        private bool IsFullscreenForeground()
        {
            if (Native.SHQueryUserNotificationState(out int st) == 0 && (st == 2 || st == 3 || st == 4)) return true;

            var fg = Native.GetForegroundWindow();
            if (fg == IntPtr.Zero || fg == _hwnd || fg == Native.GetShellWindow()) return false;
            var cls = new System.Text.StringBuilder(64);
            Native.GetClassName(fg, cls, cls.Capacity);
            string c = cls.ToString();
            if (c == "Progman" || c == "WorkerW" || c == "Shell_TrayWnd" || c == "Shell_SecondaryTrayWnd") return false;

            var mon = Native.MonitorFromWindow(fg, Native.MONITOR_DEFAULTTONEAREST);
            var mi = new Native.MONITORINFO { cbSize = System.Runtime.InteropServices.Marshal.SizeOf<Native.MONITORINFO>() };
            if (!Native.GetMonitorInfo(mon, ref mi) || (mi.dwFlags & Native.MONITORINFOF_PRIMARY) == 0) return false;
            if (!Native.GetWindowRect(fg, out var r)) return false;
            var m = mi.rcMonitor;
            bool covers = r.Left <= m.Left && r.Top <= m.Top && r.Right >= m.Right && r.Bottom >= m.Bottom;
            if (!covers) return false;
            // gorev cubugu otomatik gizliyken ekrani kaplayan normal "buyutulmus" pencereler tam ekran sayilmaz
            long style = Native.GetWindowLongPtr(fg, Native.GWL_STYLE).ToInt64();
            if (Native.IsZoomed(fg) && (style & Native.WS_CAPTION) == Native.WS_CAPTION) return false;
            return true;
        }

        private void CheckFullscreen()
        {
            bool hide = _s.HideInFullscreen && !_dragInside && DateTime.Now >= _pinnedUntil && IsFullscreenForeground();
            if (hide && Visibility == Visibility.Visible)
            {
                if (_expanded) { _expanded = false; _mini = false; UpdateView(); }
                Visibility = Visibility.Hidden;
            }
            else if (!hide && Visibility != Visibility.Visible)
            {
                Visibility = Visibility.Visible;
                SetTopmost();
            }
        }

        private void SetTopmost()
        {
            if (_hwnd != IntPtr.Zero)
                Native.SetWindowPos(_hwnd, Native.HWND_TOPMOST, 0, 0, 0, 0,
                    Native.SWP_NOMOVE | Native.SWP_NOSIZE | Native.SWP_NOACTIVATE);
        }

        /// <summary>Imlec ekranin en ustunde, adanin hizasinda mi (ya da adanin uzerinde mi)?</summary>
        private bool CursorInRevealZone()
        {
            if (!IsVisible || PresentationSource.FromVisual(this) == null) return false;
            if (!Native.GetCursorPos(out var pt)) return false;
            var p = PointFromScreen(new Point(pt.X, pt.Y));
            if (p.X < 0 || p.X > ActualWidth || p.Y < -2) return false;
            double half = Math.Max(130, Shell.ActualWidth / 2 + 20);
            if (p.Y <= 6 && Math.Abs(p.X - ActualWidth / 2) <= half) return true;
            return !_hiddenUp && IsCursorOverShell();
        }

        /// <summary>Kendiliginden gizle: bosta iken ada yukari kayar; imleci ekranin ustune goturunce iner.</summary>
        private void UpdateAutoHide()
        {
            bool hide = false;
            if (_s.AutoHide)
            {
                if (CursorInRevealZone() || _dragInside) _revealHold = DateTime.Now.AddMilliseconds(900);
                // muzik ya da zamanlayici varken de saklanir; yalnizca acik menu, ses gostergesi ve uyari gorunur kalir
                hide = !_expanded && !_alert && DateTime.Now >= _hudUntil && DateTime.Now > _revealHold;
            }
            if (hide == _hiddenUp) return;
            _hiddenUp = hide;
            double y = hide ? -(Shell.ActualHeight + Shell.Margin.Top + 6) : 0;
            ShellShift.BeginAnimation(TranslateTransform.YProperty,
                new DoubleAnimation(y, TimeSpan.FromMilliseconds(hide ? 280 : 200)) { EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut } });
        }

        public void OpenTab(string name)
        {
            var tab = name switch
            {
                "settings" => TabSettings,
                "clipboard" => TabClip,
                _ => TabHome,
            };
            if (Visibility != Visibility.Visible) Visibility = Visibility.Visible;
            _pinnedUntil = DateTime.Now.AddSeconds(6);
            Expand(tab);
        }

        // ------------------------------------------------------------------ zamanlayicilar

        private void OnTick()
        {
            var now = DateTime.Now;
            if (++_tickCount % 2 == 0) CheckFullscreen();
            if (_timerActive && !_timerPaused && now >= _timerEnd) TimerFinished();
            else if (_timerActive) UpdateTimerUi();

            if (_alert && (now - _alertSince).TotalSeconds > 30) DismissAlert();
            if (_titleFlashUntil != DateTime.MinValue && now > _titleFlashUntil) { _titleFlashUntil = DateTime.MinValue; UpdateTabTitle(); }

            if (_expanded)
            {
                if (TabHome.IsChecked == true) UpdateProgress();
                // MouseLeave kacirilirsa diye: imlec bir sure disarida kalirsa kapan
                if (!_dragInside && !_draggingOut && now >= _pinnedUntil)
                {
                    if (IsCursorOverShell()) _outsideSince = DateTime.MaxValue;
                    else if (_outsideSince == DateTime.MaxValue) _outsideSince = now;
                    else if ((now - _outsideSince).TotalMilliseconds > 900) Collapse();
                }
            }
            else
            {
                UpdateView();
            }
        }

        private void OnSlowTick()
        {
            // medya olaylarla izlenir; bu yalnizca kacan bir olaya karsi seyrek bir yedek kontrol
            if (++_slowCount % 5 == 0) _media.Select();
            _stats.Sample();
            if (_expanded && TabStats.IsChecked == true) RenderStats();

            if (Visibility == Visibility.Visible) SetTopmost();
        }

        // ------------------------------------------------------------------ fare ve surukle-birak

        private void Shell_MouseEnter(object sender, MouseEventArgs e)
        {
            _leaveTimer.Stop();
            _outsideSince = DateTime.MaxValue;
            if (!_expanded && _s.ExpandOnHover && !_alert && DateTime.Now >= _noHoverUntil) _hoverTimer.Start();
        }

        private void Shell_MouseLeave(object sender, MouseEventArgs e)
        {
            _hoverTimer.Stop();
            if (_expanded) _leaveTimer.Start();
        }

        private void Shell_MouseLeftButtonUp(object sender, MouseButtonEventArgs e)
        {
            if (_alert) { DismissAlert(); e.Handled = true; return; }
            if (!_expanded || _mini) { Expand(); e.Handled = true; } // sade moddayken tiklama tam menuyu acar
        }

        private void Shell_MouseWheel(object sender, MouseWheelEventArgs e)
        {
            if (_expanded) return;
            // tekerlek sesi degistirir; bu sirada ada acilmasin
            _hoverTimer.Stop();
            _noHoverUntil = DateTime.Now.AddSeconds(2);
            _volume.Step(e.Delta > 0 ? 0.02f : -0.02f);
            _volume.Poll();
            e.Handled = true;
        }

        private static bool HasFiles(DragEventArgs e) => e.Data.GetDataPresent(DataFormats.FileDrop);

        private void Shell_DragEnter(object sender, DragEventArgs e)
        {
            if (!_draggingOut && HasFiles(e))
            {
                _dragInside = true;
                _leaveTimer.Stop();
                Expand(TabShelf);
                ShelfFrame.Stroke = FrameActive;
                e.Effects = DragDropEffects.Copy;
            }
            else e.Effects = DragDropEffects.None;
            e.Handled = true;
        }

        private void Shell_DragOver(object sender, DragEventArgs e)
        {
            bool ok = !_draggingOut && HasFiles(e);
            if (ok) _dragInside = true;
            e.Effects = ok ? DragDropEffects.Copy : DragDropEffects.None;
            e.Handled = true;
        }

        private void Shell_DragLeave(object sender, DragEventArgs e)
        {
            _dragInside = false;
            ShelfFrame.Stroke = FrameIdle;
            _leaveTimer.Start();
        }

        private void Shell_Drop(object sender, DragEventArgs e)
        {
            _dragInside = false;
            ShelfFrame.Stroke = FrameIdle;
            e.Handled = true;
            if (_draggingOut || !HasFiles(e)) return;
            if (e.Data.GetData(DataFormats.FileDrop) is string[] files)
            {
                foreach (var f in files)
                    if (!_s.Shelf.Contains(f, StringComparer.OrdinalIgnoreCase)) _s.Shelf.Add(f);
                _s.Save();
                RenderShelf();
            }
        }

        // ------------------------------------------------------------------ sekmeler

        private void Tab_Checked(object sender, RoutedEventArgs e)
        {
            if (PageSettings == null || TabTitle == null) return; // InitializeComponent sirasinda
            PageHome.Visibility = Vis(TabHome);
            PageTimer.Visibility = Vis(TabTimer);
            PageClip.Visibility = Vis(TabClip);
            PageShelf.Visibility = Vis(TabShelf);
            PageStats.Visibility = Vis(TabStats);
            PageSettings.Visibility = Vis(TabSettings);
            UpdateTabTitle();
            RefreshActivePage();
            if (_expanded && !_mini) UpdateView(); // sekmeye gore yukseklik degisir
        }

        private Dictionary<string, RadioButton> TabButtons => new Dictionary<string, RadioButton>
        {
            ["home"] = TabHome,
            ["timer"] = TabTimer,
            ["clip"] = TabClip,
            ["shelf"] = TabShelf,
            ["stats"] = TabStats,
        };

        /// <summary>Ust cubuktaki sekmeleri ayarlardaki siraya dizer, gizlenenleri saklar.</summary>
        private void ApplyTabLayout()
        {
            var map = TabButtons;
            TabStrip.Children.Clear();
            foreach (var id in _s.TabOrder)
            {
                var rb = map[id];
                rb.Visibility = _s.HiddenTabs.Contains(id) ? Visibility.Collapsed : Visibility.Visible;
                TabStrip.Children.Add(rb);
            }
            var current = map.FirstOrDefault(kv => kv.Value.IsChecked == true).Key;
            if (current != null && _s.HiddenTabs.Contains(current))
            {
                var first = _s.TabOrder.FirstOrDefault(t => !_s.HiddenTabs.Contains(t));
                (first != null ? map[first] : TabSettings).IsChecked = true;
            }
        }

        /// <summary>Ayarlardaki sekme duzenleyici: simgeye tikla goster/gizle, oklarla sirala.</summary>
        private void RenderTabEditor()
        {
            TabEditor.Children.Clear();
            TabEditor.Columns = _s.TabOrder.Count;
            var iconFont = (FontFamily)FindResource("IconFont");
            var iconBtn = (Style)FindResource("IconBtn");
            for (int i = 0; i < _s.TabOrder.Count; i++)
            {
                string id = _s.TabOrder[i];
                bool hidden = _s.HiddenTabs.Contains(id);
                var info = TabInfo[id];

                var g = new Grid();
                g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(16) });
                g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(16) });

                var left = new Button { Style = iconBtn, Content = "", FontSize = 8, Width = 16, Height = 36, IsEnabled = i > 0 };
                var right = new Button { Style = iconBtn, Content = "", FontSize = 8, Width = 16, Height = 36, IsEnabled = i < _s.TabOrder.Count - 1 };
                Grid.SetColumn(right, 2);
                left.Click += (s, e) => MoveTab(id, -1);
                right.Click += (s, e) => MoveTab(id, +1);

                var content = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center };
                content.Children.Add(new TextBlock { FontFamily = iconFont, Text = info.Glyph, FontSize = 14, HorizontalAlignment = HorizontalAlignment.Center });
                content.Children.Add(new TextBlock
                {
                    FontFamily = new FontFamily("Segoe UI Variable Text, Segoe UI"),
                    Text = info.Name,
                    FontSize = 10,
                    Margin = new Thickness(0, 2, 0, 0),
                    HorizontalAlignment = HorizontalAlignment.Center,
                    TextDecorations = hidden ? TextDecorations.Strikethrough : null,
                });
                var toggle = new Button { Style = iconBtn, Content = content, Width = double.NaN, Height = 40, Opacity = hidden ? 0.35 : 1 };
                Grid.SetColumn(toggle, 1);
                toggle.Click += (s, e) =>
                {
                    if (_s.HiddenTabs.Contains(id)) _s.HiddenTabs.Remove(id); else _s.HiddenTabs.Add(id);
                    TabsChanged();
                };

                g.Children.Add(left);
                g.Children.Add(toggle);
                g.Children.Add(right);
                TabEditor.Children.Add(new Border
                {
                    CornerRadius = new CornerRadius(9),
                    Background = CardBrush,
                    Margin = new Thickness(2, 0, 2, 0),
                    Padding = new Thickness(1, 2, 1, 2),
                    Child = g,
                });
            }
        }

        private void MoveTab(string id, int delta)
        {
            int i = _s.TabOrder.IndexOf(id), j = i + delta;
            if (i < 0 || j < 0 || j >= _s.TabOrder.Count) return;
            (_s.TabOrder[i], _s.TabOrder[j]) = (_s.TabOrder[j], _s.TabOrder[i]);
            TabsChanged();
        }

        private void TabsChanged()
        {
            _s.Save();
            ApplyTabLayout();
            RenderTabEditor();
        }

        private static Visibility Vis(RadioButton r) => r.IsChecked == true ? Visibility.Visible : Visibility.Collapsed;

        private void UpdateTabTitle()
        {
            if (_titleFlashUntil != DateTime.MinValue) return;
            TabTitle.Foreground = SecondaryBrush;
            TabTitle.Text =
                TabHome.IsChecked == true ? "Müzik" :
                TabTimer.IsChecked == true ? "Zamanlayıcı" :
                TabClip.IsChecked == true ? "Pano" :
                TabShelf.IsChecked == true ? "Raf" :
                TabStats.IsChecked == true ? "Sistem" : "Ayarlar";
        }

        private void FlashTitle(string text)
        {
            _titleFlashUntil = DateTime.MinValue;
            TabTitle.Text = text;
            TabTitle.Foreground = Brushes.LightGreen;
            _titleFlashUntil = DateTime.Now.AddMilliseconds(1300);
        }

        private void RefreshActivePage()
        {
            if (TabHome.IsChecked == true) UpdateProgress();
            if (TabStats.IsChecked == true) Dispatcher.BeginInvoke(new Action(RenderStats), DispatcherPriority.Loaded);
            if (TabTimer.IsChecked == true) UpdateTimerUi();
            UpdateClearButton();
        }

        private void UpdateClearButton()
        {
            bool show = (TabClip.IsChecked == true && _clip.Items.Count > 0) ||
                        (TabShelf.IsChecked == true && _s.Shelf.Count > 0);
            BtnClear.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
        }

        private void BtnClear_Click(object sender, RoutedEventArgs e)
        {
            if (TabClip.IsChecked == true) _clip.Clear();
            else if (TabShelf.IsChecked == true) { _s.Shelf.Clear(); _s.Save(); RenderShelf(); }
            UpdateClearButton();
        }

        // ------------------------------------------------------------------ muzik

        private void OnMediaChanged()
        {
            if (_media.IsPlaying) _lastPlayingAt = DateTime.Now;
            bool has = _media.HasSession && !string.IsNullOrEmpty(_media.Title);
            // kendiliginden gizle acikken sarki degisince ada kisaca iner
            if (has && _media.Title != _lastTitle)
            {
                if (_lastTitle != null && _s.MediaActivity) _revealHold = DateTime.Now.AddSeconds(2.5);
                _lastTitle = _media.Title;
            }
            TitleText.Text = has ? _media.Title : "Çalmıyor";
            ArtistText.Text = has ? _media.Artist : "";
            BtnPlay.Content = _media.IsPlaying ? "" : "";
            BtnPlay.IsEnabled = _media.HasSession;
            BtnNext.IsEnabled = _media.HasSession && _media.CanNext;
            BtnPrev.IsEnabled = _media.HasSession && _media.CanPrevious;
            BtnShuffle.IsEnabled = _media.HasSession && _media.CanShuffle;
            BarsSmall.Playing = BarsLarge.Playing = BarsMini.Playing = _media.IsPlaying;
            MiniTitle.Text = TitleText.Text;
            MiniArtist.Text = ArtistText.Text;
            MiniPlay.Content = BtnPlay.Content;
            MiniPlay.IsEnabled = BtnPlay.IsEnabled;
            MiniNext.IsEnabled = BtnNext.IsEnabled;
            MiniPrev.IsEnabled = BtnPrev.IsEnabled;

            if (_artVersion != _media.ArtVersion)
            {
                _artVersion = _media.ArtVersion;
                SetArt(_media.Art);
            }
            BtnShuffle.Foreground = _media.ShuffleActive ? _accent : IconDefault;
            UpdateProgress();
            if (!_expanded) UpdateView();
        }

        private void SetArt(byte[] bytes)
        {
            BitmapSource img = bytes != null ? LoadImage(bytes) : null;
            if (img != null)
            {
                var brush = new ImageBrush(img) { Stretch = Stretch.UniformToFill };
                brush.Freeze();
                ArtLarge.Background = brush;
                ArtSmall.Background = brush;
                ArtMini.Background = brush;
                ArtLargeGlyph.Visibility = ArtSmallGlyph.Visibility = ArtMiniGlyph.Visibility = Visibility.Collapsed;
                _accent = Frozen(AccentFrom(img));
            }
            else
            {
                ArtLarge.Background = ArtSmall.Background = ArtMini.Background = ArtPlaceholder;
                ArtLargeGlyph.Visibility = ArtSmallGlyph.Visibility = ArtMiniGlyph.Visibility = Visibility.Visible;
                _accent = Brushes.White;
            }
            BarsSmall.BarBrush = BarsLarge.BarBrush = BarsMini.BarBrush = _accent;
            SeekFill.Background = _accent;
            HomeVolume.FillBrush = MiniVolume.FillBrush = _accent;
        }

        private static BitmapSource LoadImage(byte[] bytes)
        {
            try
            {
                var bi = new BitmapImage();
                bi.BeginInit();
                bi.CacheOption = BitmapCacheOption.OnLoad;
                bi.StreamSource = new MemoryStream(bytes);
                bi.DecodePixelWidth = 160;
                bi.EndInit();
                bi.Freeze();
                return bi;
            }
            catch { return null; }
        }

        /// <summary>Kapak resminin baskin, doygun rengini (acilmis haliyle) bulur.</summary>
        private static Color AccentFrom(BitmapSource src)
        {
            try
            {
                BitmapSource s = src;
                if (src.PixelWidth > 24 && src.PixelHeight > 0)
                    s = new TransformedBitmap(src, new ScaleTransform(24.0 / src.PixelWidth, 24.0 / src.PixelHeight));
                var f = new FormatConvertedBitmap(s, PixelFormats.Bgra32, null, 0);
                int w = f.PixelWidth, h = f.PixelHeight;
                var px = new byte[w * h * 4];
                f.CopyPixels(px, w * 4, 0);
                double r = 0, g = 0, b = 0, tw = 0;
                for (int i = 0; i < px.Length; i += 4)
                {
                    double B = px[i], G = px[i + 1], R = px[i + 2];
                    double mx = Math.Max(R, Math.Max(G, B)), mn = Math.Min(R, Math.Min(G, B));
                    double sat = mx <= 0 ? 0 : (mx - mn) / mx;
                    double wt = 0.05 + sat * sat * (mx / 255.0) * 4;
                    r += R * wt; g += G * wt; b += B * wt; tw += wt;
                }
                if (tw <= 0) return Colors.White;
                r /= tw; g /= tw; b /= tw;
                double m = Math.Max(r, Math.Max(g, b));
                if (m < 1) return Colors.White;
                double k = 235 / m;
                r *= k; g *= k; b *= k;
                double low = Math.Min(r, Math.Min(g, b));
                if ((235 - low) / 235 < 0.18) return Colors.White; // neredeyse gri: beyaz kullan
                return Color.FromRgb((byte)r, (byte)g, (byte)b);
            }
            catch { return Colors.White; }
        }

        private void UpdateProgress()
        {
            if (!_media.HasSession || _media.Duration <= TimeSpan.Zero)
            {
                ElapsedText.Text = "0:00";
                RemainingText.Text = "-0:00";
                SetBar(SeekDone, SeekLeft, 0);
                return;
            }
            var pos = _media.CurrentPosition;
            var dur = _media.Duration;
            ElapsedText.Text = FormatTime(pos);
            RemainingText.Text = "-" + FormatTime(dur - pos);
            SetBar(SeekDone, SeekLeft, pos.TotalSeconds / dur.TotalSeconds);
        }

        private static void SetBar(ColumnDefinition done, ColumnDefinition left, double f)
        {
            if (double.IsNaN(f)) f = 0;
            f = Math.Clamp(f, 0, 1);
            done.Width = new GridLength(f, GridUnitType.Star);
            left.Width = new GridLength(1 - f, GridUnitType.Star);
        }

        private static string FormatTime(TimeSpan t)
        {
            if (t < TimeSpan.Zero) t = TimeSpan.Zero;
            return t.TotalHours >= 1 ? $"{(int)t.TotalHours}:{t.Minutes:00}:{t.Seconds:00}" : $"{t.Minutes}:{t.Seconds:00}";
        }

        private void SeekBar_MouseLeftButtonDown(object sender, MouseButtonEventArgs e)
        {
            e.Handled = true;
            if (!_media.CanSeek || _media.Duration <= TimeSpan.Zero || SeekBar.ActualWidth <= 0) return;
            double f = Math.Clamp(e.GetPosition(SeekBar).X / SeekBar.ActualWidth, 0, 1);
            _media.Seek(TimeSpan.FromSeconds(_media.Duration.TotalSeconds * f));
        }

        private void BtnPlay_Click(object sender, RoutedEventArgs e) => _media.TogglePlayPause();
        private void BtnNext_Click(object sender, RoutedEventArgs e) => _media.Next();
        private void BtnPrev_Click(object sender, RoutedEventArgs e) => _media.Previous();
        private void BtnShuffle_Click(object sender, RoutedEventArgs e) => _media.ToggleShuffle();

        private void BtnOutput_Click(object sender, RoutedEventArgs e)
        {
            try { Process.Start(new ProcessStartInfo("ms-settings:sound") { UseShellExecute = true }); } catch { }
        }

        // ------------------------------------------------------------------ ses

        private string VolumeGlyph(float v) =>
            _volume.Muted ? "" : v < 0.005f ? "" : v < 0.34f ? "" : v < 0.67f ? "" : "";

        private void OnVolumeChanged()
        {
            UpdateVolumeSliders(force: true);
            if (!_s.VolumeHud) return;
            float v = _volume.Muted ? 0 : _volume.Level;
            ShowHud(VolumeGlyph(v), v);
        }


        private void ShowHud(string glyph, double value)
        {
            HudIcon.Text = glyph;
            HudText.Text = Math.Round(value * 100).ToString();
            SetBar(HudDone, HudLeft, value);
            _hudUntil = DateTime.Now.AddMilliseconds(1600);
            if (!_expanded) UpdateView();
        }

        /// <summary>Muzik sayfasindaki ve sade moddaki ses cubuklarini gunceller (yalnizca gorunurken).</summary>
        private void UpdateVolumeSliders(bool force = false)
        {
            if (!_expanded) return;
            double v = _volume.Muted ? 0 : _volume.Level;
            if (!force && Math.Abs(v - _lastSliderValue) < 0.002) return;
            _lastSliderValue = v;
            if (!HomeVolume.IsDragging) HomeVolume.Value = v;
            if (!MiniVolume.IsDragging) MiniVolume.Value = v;
            HomeVolumeText.Text = Math.Round(v * 100) + "%";
            HomeMute.Content = MiniMute.Content = VolumeGlyph((float)v);
        }

        private void Mute_Click(object sender, RoutedEventArgs e)
        {
            _volume.ToggleMute();
            _volume.Poll();
            UpdateVolumeSliders(force: true);
        }

        // ------------------------------------------------------------------ zamanlayici

        private TimeSpan TimerRemaining => _timerPaused ? _timerLeft : _timerEnd - DateTime.Now;

        private void Preset_Click(object sender, RoutedEventArgs e)
        {
            if (sender is Button b && int.TryParse(b.Tag as string, out int minutes))
                StartTimer(TimeSpan.FromMinutes(minutes));
        }

        private void StartTimer(TimeSpan length)
        {
            _timerTotal = length;
            _timerEnd = DateTime.Now + length;
            _timerActive = true;
            _timerPaused = false;
            BtnTimerPause.Content = "Duraklat";
            if (_alert) DismissAlert();
            UpdateTimerUi();
            UpdateView();
        }

        private void TimerAdd_Click(object sender, RoutedEventArgs e)
        {
            var one = TimeSpan.FromMinutes(1);
            if (_timerPaused) _timerLeft += one; else _timerEnd += one;
            _timerTotal += one;
            UpdateTimerUi();
        }

        private void TimerPause_Click(object sender, RoutedEventArgs e)
        {
            if (_timerPaused) { _timerEnd = DateTime.Now + _timerLeft; _timerPaused = false; }
            else { _timerLeft = _timerEnd - DateTime.Now; _timerPaused = true; }
            BtnTimerPause.Content = _timerPaused ? "Devam" : "Duraklat";
            UpdateTimerUi();
        }

        private void TimerCancel_Click(object sender, RoutedEventArgs e)
        {
            _timerActive = false;
            _timerPaused = false;
            UpdateTimerUi();
            UpdateView();
        }

        private void UpdateTimerUi()
        {
            TimerPresets.Visibility = _timerActive ? Visibility.Collapsed : Visibility.Visible;
            TimerRunning.Visibility = _timerActive ? Visibility.Visible : Visibility.Collapsed;
            CompactMediaTimer.Visibility = _timerActive ? Visibility.Visible : Visibility.Collapsed;
            BarsSmall.Visibility = _timerActive ? Visibility.Collapsed : Visibility.Visible;
            MiniTimer.Visibility = _timerActive ? Visibility.Visible : Visibility.Collapsed;
            BarsMini.Visibility = _timerActive ? Visibility.Collapsed : Visibility.Visible;
            if (!_timerActive) return;
            var rem = TimerRemaining;
            if (rem < TimeSpan.Zero) rem = TimeSpan.Zero;
            int secs = (int)Math.Ceiling(rem.TotalSeconds);
            string text = secs >= 3600 ? $"{secs / 3600}:{secs / 60 % 60:00}:{secs % 60:00}" : $"{secs / 60}:{secs % 60:00}";
            TimerBig.Text = CompactTimerText.Text = CompactMediaTimer.Text = MiniTimer.Text = text;
            SetBar(TimerDone, TimerLeft, _timerTotal.TotalSeconds > 0 ? 1 - rem.TotalSeconds / _timerTotal.TotalSeconds : 1);
        }

        private void TimerFinished()
        {
            _timerActive = false;
            _alert = true;
            _alertSince = DateTime.Now;
            UpdateTimerUi();
            var pulse = new DoubleAnimation(1, 0.25, TimeSpan.FromMilliseconds(500))
            {
                AutoReverse = true,
                RepeatBehavior = RepeatBehavior.Forever,
            };
            Timeline.SetDesiredFrameRate(pulse, 20);
            AlertIcon.BeginAnimation(OpacityProperty, pulse);
            if (_expanded && !IsCursorOverShell()) _expanded = false;
            UpdateView();
            _ = PlayAlarm();
        }

        private async Task PlayAlarm()
        {
            for (int i = 0; i < 3 && _alert; i++)
            {
                SystemSounds.Exclamation.Play();
                await Task.Delay(1000);
            }
        }

        private void DismissAlert()
        {
            _alert = false;
            AlertIcon.BeginAnimation(OpacityProperty, null);
            UpdateView();
        }

        // ------------------------------------------------------------------ pano gecmisi

        private void RenderClip()
        {
            ClipList.Children.Clear();
            ClipEmpty.Visibility = _clip.Items.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            foreach (var item in _clip.Items) ClipList.Children.Add(MakeClipRow(item));
            UpdateClearButton();
        }

        private FrameworkElement MakeClipRow(ClipItem item)
        {
            var row = new Border
            {
                CornerRadius = new CornerRadius(8),
                Background = CardBrush,
                Padding = new Thickness(10, 4, 4, 4),
                Margin = new Thickness(0, 0, 0, 4),
                Cursor = Cursors.Hand,
            };
            var g = new Grid();
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(22) });
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var icon = new TextBlock
            {
                FontFamily = (FontFamily)FindResource("IconFont"),
                Text = item.IsFiles ? "" : "",
                FontSize = 12,
                Foreground = SecondaryBrush,
                VerticalAlignment = VerticalAlignment.Center,
            };
            string text = item.IsFiles
                ? (item.Files.Count == 1
                    ? DisplayName(item.Files[0])
                    : $"{item.Files.Count} dosya: " + string.Join(", ", item.Files.Take(3).Select(DisplayName)))
                : OneLine(item.Text);
            var label = new TextBlock
            {
                Text = text,
                FontSize = 12.5,
                TextTrimming = TextTrimming.CharacterEllipsis,
                VerticalAlignment = VerticalAlignment.Center,
            };
            Grid.SetColumn(label, 1);
            var time = new TextBlock
            {
                Text = item.Time.ToString("HH:mm"),
                FontSize = 11,
                Foreground = SecondaryBrush,
                Margin = new Thickness(8, 0, 4, 0),
                VerticalAlignment = VerticalAlignment.Center,
            };
            Grid.SetColumn(time, 2);
            var del = new Button
            {
                Style = (Style)FindResource("IconBtn"),
                Content = "",
                FontSize = 9,
                Width = 22,
                Height = 22,
                Opacity = 0,
            };
            Grid.SetColumn(del, 3);
            del.Click += (s, e) => _clip.Remove(item);

            g.Children.Add(icon);
            g.Children.Add(label);
            g.Children.Add(time);
            g.Children.Add(del);
            row.Child = g;

            row.MouseEnter += (s, e) => { row.Background = HoverBrush; del.Opacity = 1; };
            row.MouseLeave += (s, e) => { row.Background = CardBrush; del.Opacity = 0; };
            row.MouseLeftButtonUp += (s, e) =>
            {
                if (e.Handled) return;
                e.Handled = true;
                if (_clip.CopyBack(item)) FlashTitle("Kopyalandı ✓");
            };
            return row;
        }

        private static string OneLine(string s)
        {
            s = Regex.Replace(s ?? "", @"\s+", " ").Trim();
            return s.Length > 200 ? s.Substring(0, 200) : s;
        }

        private static string DisplayName(string path)
        {
            var name = System.IO.Path.GetFileName(path.TrimEnd('\\'));
            return string.IsNullOrEmpty(name) ? path : name;
        }

        // ------------------------------------------------------------------ raf

        private void RenderShelf()
        {
            ShelfPanel.Children.Clear();
            ShelfEmpty.Visibility = _s.Shelf.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            foreach (var p in _s.Shelf.ToList()) ShelfPanel.Children.Add(MakeShelfTile(p));
            UpdateClearButton();
        }

        private FrameworkElement MakeShelfTile(string path)
        {
            var tile = new Border
            {
                Width = 80,
                CornerRadius = new CornerRadius(8),
                Background = Brushes.Transparent,
                Margin = new Thickness(2),
                Padding = new Thickness(4, 6, 4, 4),
                Cursor = Cursors.Hand,
            };
            var g = new Grid();
            var stack = new StackPanel();
            stack.Children.Add(new Image { Source = GetIcon(path), Width = 34, Height = 34, Margin = new Thickness(0, 0, 0, 4) });
            stack.Children.Add(new TextBlock
            {
                Text = DisplayName(path),
                FontSize = 11,
                TextAlignment = TextAlignment.Center,
                TextWrapping = TextWrapping.Wrap,
                TextTrimming = TextTrimming.CharacterEllipsis,
                MaxHeight = 30,
            });
            g.Children.Add(stack);
            var del = new Button
            {
                Style = (Style)FindResource("IconBtn"),
                Content = "",
                FontSize = 8,
                Width = 18,
                Height = 18,
                Opacity = 0,
                HorizontalAlignment = HorizontalAlignment.Right,
                VerticalAlignment = VerticalAlignment.Top,
                Margin = new Thickness(0, -4, -2, 0),
            };
            del.Click += (s, e) => { _s.Shelf.Remove(path); _s.Save(); RenderShelf(); };
            g.Children.Add(del);
            tile.Child = g;

            tile.MouseEnter += (s, e) => { tile.Background = TileHover; del.Opacity = 1; };
            tile.MouseLeave += (s, e) => { tile.Background = Brushes.Transparent; del.Opacity = 0; };

            Point start = default;
            bool down = false;
            tile.PreviewMouseLeftButtonDown += (s, e) =>
            {
                if (e.OriginalSource is DependencyObject d && IsInside(d, del)) return;
                if (e.ClickCount == 2)
                {
                    down = false;
                    try { Process.Start(new ProcessStartInfo(path) { UseShellExecute = true }); } catch { }
                    e.Handled = true;
                    return;
                }
                start = e.GetPosition(this);
                down = true;
            };
            tile.PreviewMouseLeftButtonUp += (s, e) => down = false;
            tile.MouseMove += (s, e) =>
            {
                if (!down || e.LeftButton != MouseButtonState.Pressed) return;
                var p = e.GetPosition(this);
                if (Math.Abs(p.X - start.X) < SystemParameters.MinimumHorizontalDragDistance &&
                    Math.Abs(p.Y - start.Y) < SystemParameters.MinimumVerticalDragDistance) return;
                down = false;
                DragOut(tile, path);
            };
            return tile;
        }

        private static bool IsInside(DependencyObject d, DependencyObject ancestor)
        {
            while (d != null)
            {
                if (d == ancestor) return true;
                d = d is Visual || d is System.Windows.Media.Media3D.Visual3D ? VisualTreeHelper.GetParent(d) : LogicalTreeHelper.GetParent(d);
            }
            return false;
        }

        private void DragOut(FrameworkElement source, string path)
        {
            _draggingOut = true;
            try
            {
                var data = new DataObject(DataFormats.FileDrop, new[] { path });
                DragDrop.DoDragDrop(source, data, DragDropEffects.Copy | DragDropEffects.Move | DragDropEffects.Link);
            }
            catch { }
            finally { _draggingOut = false; }

            // Tasindiysa raftan dus
            if (!File.Exists(path) && !Directory.Exists(path))
            {
                _s.Shelf.Remove(path);
                _s.Save();
                RenderShelf();
            }
        }

        private ImageSource GetIcon(string path)
        {
            if (_iconCache.TryGetValue(path, out var cached)) return cached;
            ImageSource img = null;
            var info = new Native.SHFILEINFO();
            try
            {
                Native.SHGetFileInfo(path, 0, ref info, (uint)System.Runtime.InteropServices.Marshal.SizeOf(info),
                    Native.SHGFI_ICON | Native.SHGFI_LARGEICON);
                if (info.hIcon != IntPtr.Zero)
                {
                    var bs = Imaging.CreateBitmapSourceFromHIcon(info.hIcon, Int32Rect.Empty, BitmapSizeOptions.FromEmptyOptions());
                    bs.Freeze();
                    img = bs;
                }
            }
            catch { }
            finally
            {
                if (info.hIcon != IntPtr.Zero) Native.DestroyIcon(info.hIcon);
            }
            _iconCache[path] = img;
            return img;
        }

        // ------------------------------------------------------------------ sistem

        private void RenderStats()
        {
            CpuText.Text = $"{_stats.Cpu * 100:0}%";
            MemText.Text = $"{_stats.Memory * 100:0}%";
            DownText.Text = "↓ " + StatsService.FormatRate(_stats.Down);
            UpText.Text = "↑ " + StatsService.FormatRate(_stats.Up);
            Spark(CpuLine, CpuGraph, _stats.CpuHistory, 1);
            Spark(MemLine, MemGraph, _stats.MemoryHistory, 1);
            double max = Math.Max(50 * 1024, _stats.NetHistory.DefaultIfEmpty(0).Max());
            Spark(NetLine, NetGraph, _stats.NetHistory, max);
        }

        private static void Spark(Polyline line, Canvas canvas, List<double> data, double max)
        {
            double w = canvas.ActualWidth, h = canvas.ActualHeight;
            if (w <= 0 || h <= 0 || data.Count < 2 || max <= 0) { line.Points = null; return; }
            var pts = new PointCollection();
            double step = w / (StatsService.HistoryLength - 1);
            double x0 = w - step * (data.Count - 1);
            for (int i = 0; i < data.Count; i++)
                pts.Add(new Point(x0 + i * step, h - 2 - (h - 4) * Math.Clamp(data[i] / max, 0, 1)));
            pts.Freeze();
            line.Points = pts;
        }

        // ------------------------------------------------------------------ ayarlar

        private void LoadSettingsUi()
        {
            _loadingSettings = true;
            StylePill.IsChecked = !IsNotch;
            StyleNotch.IsChecked = IsNotch;
            OptHover.IsChecked = _s.ExpandOnHover;
            OptMedia.IsChecked = _s.MediaActivity;
            OptVolume.IsChecked = _s.VolumeHud;
            OptClip.IsChecked = _s.ClipboardHistory;
            OptFullscreen.IsChecked = _s.HideInFullscreen;
            OptMinimal.IsChecked = _s.MinimalHover;
            OptAutoHide.IsChecked = _s.AutoHide;
            try { OptAutoStart.IsChecked = Installer.AutoStart; } catch { }
            VersionText.Text = $"Dinamik Ada {Installer.Version}";
            _loadingSettings = false;
        }

        private void Setting_Changed(object sender, RoutedEventArgs e)
        {
            if (_loadingSettings || OptAutoStart == null || VersionText == null) return;
            string style = StyleNotch.IsChecked == true ? "notch" : "pill";
            bool styleChanged = style != _s.Style;
            _s.Style = style;
            _s.ExpandOnHover = OptHover.IsChecked == true;
            _s.MediaActivity = OptMedia.IsChecked == true;
            _s.VolumeHud = OptVolume.IsChecked == true;
            _s.ClipboardHistory = OptClip.IsChecked == true;
            _s.HideInFullscreen = OptFullscreen.IsChecked == true;
            _s.MinimalHover = OptMinimal.IsChecked == true;
            _s.AutoHide = OptAutoHide.IsChecked == true;
            _clip.Enabled = _s.ClipboardHistory;
            if (!_s.VolumeHud) _hudUntil = DateTime.MinValue;
            if (sender == OptAutoStart)
            {
                try { Installer.SetAutoStart(OptAutoStart.IsChecked == true); } catch { }
            }
            _s.Save();
            if (styleChanged) PlaceWindow();
            else UpdateView();
        }

        private void Quit_Click(object sender, RoutedEventArgs e) => Application.Current.Shutdown();

        private static Brush Frozen(Color c)
        {
            var b = new SolidColorBrush(c);
            b.Freeze();
            return b;
        }
    }
}
