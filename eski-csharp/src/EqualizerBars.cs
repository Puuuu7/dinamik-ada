using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shapes;

namespace DinamikAda
{
    /// <summary>
    /// Muzik calarken oynayan dort kucuk cubuk. Yalnizca ekranda gorunurken ve dusuk kare hiziyla
    /// oynar: saydam pencere her karede yeniden cizildigi icin bu islemci kullanimini dusuk tutar.
    /// </summary>
    public sealed class EqualizerBars : StackPanel
    {
        private const int FrameRate = 24;
        private static readonly int[] Durations = { 420, 330, 510, 380 };
        private static readonly int[] Offsets = { 0, 140, 60, 220 };
        private readonly List<Rectangle> _bars = new List<Rectangle>();
        private readonly List<ScaleTransform> _scales = new List<ScaleTransform>();
        private bool _playing;
        private bool _running;
        private double _barHeight = 14;
        private Brush _brush = Brushes.White;

        public EqualizerBars()
        {
            Orientation = Orientation.Horizontal;
            for (int i = 0; i < 4; i++)
            {
                var st = new ScaleTransform(1, 0.25);
                var r = new Rectangle
                {
                    Width = 3,
                    Height = _barHeight,
                    RadiusX = 1.5,
                    RadiusY = 1.5,
                    Fill = _brush,
                    Margin = new Thickness(1.2, 0, 1.2, 0),
                    RenderTransform = st,
                    RenderTransformOrigin = new Point(0.5, 0.5),
                };
                _bars.Add(r);
                _scales.Add(st);
                Children.Add(r);
            }
            IsVisibleChanged += (s, e) => Apply();
        }

        public double BarHeight
        {
            get => _barHeight;
            set
            {
                _barHeight = value;
                foreach (var r in _bars) { r.Height = value; r.Width = Math.Max(2.5, value / 5.5); r.RadiusX = r.RadiusY = r.Width / 2; }
            }
        }

        public Brush BarBrush
        {
            get => _brush;
            set { _brush = value; foreach (var r in _bars) r.Fill = value; }
        }

        public bool Playing
        {
            get => _playing;
            set
            {
                if (_playing == value) return;
                _playing = value;
                Apply();
            }
        }

        private void Apply()
        {
            bool run = _playing && IsVisible;
            if (run == _running) return;
            _running = run;
            for (int i = 0; i < _scales.Count; i++)
            {
                if (run)
                {
                    var a = new DoubleAnimation(0.22, 1.0, TimeSpan.FromMilliseconds(Durations[i]))
                    {
                        AutoReverse = true,
                        RepeatBehavior = RepeatBehavior.Forever,
                        BeginTime = TimeSpan.FromMilliseconds(Offsets[i]),
                        EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut },
                    };
                    Timeline.SetDesiredFrameRate(a, FrameRate);
                    _scales[i].BeginAnimation(ScaleTransform.ScaleYProperty, a);
                }
                else
                {
                    // durdur ve sabit, kisa cubuklar birak (animasyon saati calismaz)
                    _scales[i].BeginAnimation(ScaleTransform.ScaleYProperty, null);
                    _scales[i].ScaleY = 0.25;
                }
            }
        }
    }
}
