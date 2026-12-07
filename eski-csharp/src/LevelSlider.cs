using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;

namespace DinamikAda
{
    /// <summary>Ince, surukleyerek ayarlanan 0..1 cubugu (ses duzeyi icin).</summary>
    public sealed class LevelSlider : Grid
    {
        private readonly ColumnDefinition _done = new ColumnDefinition { Width = new GridLength(0, GridUnitType.Star) };
        private readonly ColumnDefinition _left = new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) };
        private readonly Border _fill;
        private readonly Grid _track;
        private double _value;

        public bool IsDragging { get; private set; }

        /// <summary>Kullanici surukleyince yeni degerle cagrilir.</summary>
        public event Action<double> UserChanged;

        public LevelSlider()
        {
            Height = 18;
            Background = Brushes.Transparent; // butun yukseklik tiklanabilsin
            Cursor = Cursors.Hand;
            _track = new Grid { Height = 4, VerticalAlignment = VerticalAlignment.Center };
            _track.ColumnDefinitions.Add(_done);
            _track.ColumnDefinitions.Add(_left);
            var back = new Border { CornerRadius = new CornerRadius(2), Background = new SolidColorBrush(Color.FromRgb(0x3A, 0x3A, 0x3C)) };
            Grid.SetColumnSpan(back, 2);
            _fill = new Border { CornerRadius = new CornerRadius(2), Background = Brushes.White };
            _track.Children.Add(back);
            _track.Children.Add(_fill);
            Children.Add(_track);
        }

        public Brush FillBrush
        {
            get => _fill.Background;
            set => _fill.Background = value;
        }

        public double Value
        {
            get => _value;
            set
            {
                _value = Math.Clamp(double.IsNaN(value) ? 0 : value, 0, 1);
                _done.Width = new GridLength(_value, GridUnitType.Star);
                _left.Width = new GridLength(1 - _value, GridUnitType.Star);
            }
        }

        private void SetFromMouse(MouseEventArgs e)
        {
            if (ActualWidth <= 0) return;
            Value = e.GetPosition(this).X / ActualWidth;
            UserChanged?.Invoke(_value);
        }

        protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e)
        {
            IsDragging = true;
            CaptureMouse();
            SetFromMouse(e);
            e.Handled = true;
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            if (IsDragging) SetFromMouse(e);
        }

        protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
        {
            if (IsDragging) { IsDragging = false; ReleaseMouseCapture(); }
            e.Handled = true;
        }

        protected override void OnLostMouseCapture(MouseEventArgs e)
        {
            IsDragging = false;
        }
    }
}
