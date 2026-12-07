using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Threading;
using Windows.Foundation;
using Windows.Media.Control;

namespace DinamikAda
{
    /// <summary>
    /// Windows'un medya oturumlarini (Spotify, tarayicilar, Medya Oynatici...) izler.
    /// Tum olaylar ve ozellikler arayuz is parcaciginda (Dispatcher) guncellenir.
    /// Oturum listesi yalnizca Windows "oturumlar degisti" dediginde yeniden alinir ve
    /// nesneler alanlarda tutulur: surekli yeni WinRT sarmalayicisi uretmek, sonlandirici
    /// is parcaciginda cokmeye yol aciyordu.
    /// </summary>
    internal sealed class MediaService
    {
        private readonly Dispatcher _ui;
        private GlobalSystemMediaTransportControlsSessionManager _manager;
        private GlobalSystemMediaTransportControlsSession _session;
        private List<GlobalSystemMediaTransportControlsSession> _sessions = new List<GlobalSystemMediaTransportControlsSession>();
        private int _propsRequest;
        private TimeSpan _startTime;
        private bool _selectQueued;

        public bool HasSession => _session != null;
        public string Title { get; private set; } = "";
        public string Artist { get; private set; } = "";
        public bool IsPlaying { get; private set; }
        public bool ShuffleActive { get; private set; }
        public bool CanShuffle { get; private set; }
        public bool CanNext { get; private set; }
        public bool CanPrevious { get; private set; }
        public bool CanSeek { get; private set; }
        public TimeSpan Position { get; private set; }
        public TimeSpan Duration { get; private set; }
        public DateTimeOffset Updated { get; private set; }
        public byte[] Art { get; private set; }
        public int ArtVersion { get; private set; }

        public event Action Changed;

        public MediaService(Dispatcher ui) { _ui = ui; }

        public async void Start()
        {
            try
            {
                _manager = await GlobalSystemMediaTransportControlsSessionManager.RequestAsync();
            }
            catch
            {
                return;
            }
            _manager.SessionsChanged += OnSessionsChanged;
            _manager.CurrentSessionChanged += OnCurrentChanged;
            RefreshSessions();
            Select();
        }

        private void OnSessionsChanged(GlobalSystemMediaTransportControlsSessionManager m, SessionsChangedEventArgs e) =>
            _ui.BeginInvoke(new Action(() => { RefreshSessions(); Select(); }));

        private void OnCurrentChanged(GlobalSystemMediaTransportControlsSessionManager m, CurrentSessionChangedEventArgs e) =>
            QueueSelect();

        /// <summary>Ayni anda gelen olaylari tek bir secime indirir.</summary>
        private void QueueSelect()
        {
            if (_selectQueued) return;
            _selectQueued = true;
            _ui.BeginInvoke(new Action(() => { _selectQueued = false; Select(); }), DispatcherPriority.Background);
        }

        /// <summary>Oturum listesini yeniler; her oturumun calma durumu degisince secim yeniden yapilir.</summary>
        private void RefreshSessions()
        {
            if (_manager == null) return;
            List<GlobalSystemMediaTransportControlsSession> fresh;
            try { fresh = _manager.GetSessions().ToList(); }
            catch { return; }

            foreach (var old in _sessions)
            {
                try { old.PlaybackInfoChanged -= OnAnyPlayback; } catch { }
            }
            // Ayni uygulamanin oturumunu yeni nesneyle degistirmeyelim: secili oturum ayni kalsin.
            if (_session != null)
            {
                string id = SafeId(_session);
                int i = fresh.FindIndex(x => SafeId(x) == id);
                if (i >= 0) fresh[i] = _session;
            }
            _sessions = fresh;
            foreach (var s in _sessions)
            {
                try { s.PlaybackInfoChanged += OnAnyPlayback; } catch { }
            }
        }

        private void OnAnyPlayback(GlobalSystemMediaTransportControlsSession s, PlaybackInfoChangedEventArgs e) => QueueSelect();

        private static bool Playing(GlobalSystemMediaTransportControlsSession s)
        {
            try { return s.GetPlaybackInfo()?.PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing; }
            catch { return false; }
        }

        /// <summary>Calan oturumu tercih eder; yoksa mevcut oturumu korur.</summary>
        public void Select()
        {
            if (_manager == null) return;
            try
            {
                if (_session != null && Playing(_session))
                {
                    if (!IsPlaying) ReadPlayback();
                    return;
                }
                var playing = _sessions.FirstOrDefault(Playing);
                if (playing != null) { Attach(playing); return; }

                if (_session != null && _sessions.Contains(_session))
                {
                    if (IsPlaying) ReadPlayback();
                    return;
                }
                GlobalSystemMediaTransportControlsSession current = null;
                try
                {
                    string id = SafeId(_manager.GetCurrentSession());
                    if (id != null) current = _sessions.FirstOrDefault(x => SafeId(x) == id);
                }
                catch { }
                Attach(current ?? _sessions.FirstOrDefault());
            }
            catch { }
        }

        private static string SafeId(GlobalSystemMediaTransportControlsSession s)
        {
            try { return s?.SourceAppUserModelId; } catch { return null; }
        }

        private void Attach(GlobalSystemMediaTransportControlsSession s)
        {
            if (ReferenceEquals(s, _session)) { ReadPlayback(); return; }
            if (_session != null)
            {
                try
                {
                    _session.MediaPropertiesChanged -= OnProps;
                    _session.PlaybackInfoChanged -= OnPlayback;
                    _session.TimelinePropertiesChanged -= OnTimeline;
                }
                catch { }
            }
            _session = s;
            if (s == null)
            {
                Title = ""; Artist = ""; IsPlaying = false; Art = null; ArtVersion++;
                Position = Duration = TimeSpan.Zero;
                Changed?.Invoke();
                return;
            }
            try
            {
                s.MediaPropertiesChanged += OnProps;
                s.PlaybackInfoChanged += OnPlayback;
                s.TimelinePropertiesChanged += OnTimeline;
            }
            catch { }
            ReadPlayback();
            ReadTimeline();
            _ = ReadPropsAsync();
        }

        private void OnProps(GlobalSystemMediaTransportControlsSession s, MediaPropertiesChangedEventArgs e) =>
            _ui.BeginInvoke(new Action(() => { if (ReferenceEquals(s, _session)) _ = ReadPropsAsync(); }));

        private void OnPlayback(GlobalSystemMediaTransportControlsSession s, PlaybackInfoChangedEventArgs e) =>
            _ui.BeginInvoke(new Action(() => { if (ReferenceEquals(s, _session)) { ReadPlayback(); ReadTimeline(); } }));

        private void OnTimeline(GlobalSystemMediaTransportControlsSession s, TimelinePropertiesChangedEventArgs e) =>
            _ui.BeginInvoke(new Action(() => { if (ReferenceEquals(s, _session)) ReadTimeline(); }));

        private void ReadPlayback()
        {
            var s = _session;
            if (s == null) return;
            try
            {
                var info = s.GetPlaybackInfo();
                IsPlaying = info.PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing;
                ShuffleActive = info.IsShuffleActive ?? false;
                var c = info.Controls;
                CanNext = c.IsNextEnabled;
                CanPrevious = c.IsPreviousEnabled;
                CanShuffle = c.IsShuffleEnabled;
                CanSeek = c.IsPlaybackPositionEnabled;
            }
            catch { }
            Changed?.Invoke();
        }

        private void ReadTimeline()
        {
            var s = _session;
            if (s == null) return;
            try
            {
                var t = s.GetTimelineProperties();
                _startTime = t.StartTime;
                Position = t.Position - t.StartTime;
                Duration = t.EndTime - t.StartTime;
                Updated = t.LastUpdatedTime;
            }
            catch { }
            Changed?.Invoke();
        }

        private async Task ReadPropsAsync()
        {
            var s = _session;
            if (s == null) return;
            int req = ++_propsRequest;
            try
            {
                // Sarki degisirken bilgiler birkac parca halinde gelir; kisa bir bekleme gereksiz okumalari onler.
                await Task.Delay(120);
                if (req != _propsRequest || !ReferenceEquals(s, _session)) return;
                var p = await s.TryGetMediaPropertiesAsync();
                if (req != _propsRequest || !ReferenceEquals(s, _session) || p == null) return;
                string title = p.Title ?? "";
                string artist = string.IsNullOrEmpty(p.Artist) ? (p.AlbumArtist ?? "") : p.Artist;
                byte[] art = null;
                var thumb = p.Thumbnail;
                if (thumb != null)
                {
                    try
                    {
                        using var ras = await thumb.OpenReadAsync();
                        using var stream = ras.AsStreamForRead();
                        using var ms = new MemoryStream();
                        await stream.CopyToAsync(ms);
                        art = ms.ToArray();
                    }
                    catch { art = null; }
                }
                if (req != _propsRequest) return;
                Title = title;
                Artist = artist;
                if (!SameBytes(art, Art)) { Art = art; ArtVersion++; }
            }
            catch { }
            Changed?.Invoke();
        }

        private static bool SameBytes(byte[] a, byte[] b)
        {
            if (a == null || b == null) return a == b;
            return a.Length == b.Length && a.AsSpan().SequenceEqual(b);
        }

        /// <summary>Son guncellemeden bu yana gecen sureyi ekleyerek tahmini konum.</summary>
        public TimeSpan CurrentPosition
        {
            get
            {
                var p = Position;
                if (IsPlaying && Updated.Year > 2000)
                {
                    var dt = DateTimeOffset.Now - Updated;
                    if (dt > TimeSpan.Zero && dt < TimeSpan.FromHours(12)) p += dt;
                }
                if (Duration > TimeSpan.Zero && p > Duration) p = Duration;
                return p < TimeSpan.Zero ? TimeSpan.Zero : p;
            }
        }

        private async void Run(Func<GlobalSystemMediaTransportControlsSession, IAsyncOperation<bool>> op)
        {
            var s = _session;
            if (s == null) return;
            try { await op(s); } catch { }
        }

        public void TogglePlayPause() => Run(s => s.TryTogglePlayPauseAsync());
        public void Next() => Run(s => s.TrySkipNextAsync());
        public void Previous() => Run(s => s.TrySkipPreviousAsync());
        public void ToggleShuffle() => Run(s => s.TryChangeShuffleActiveAsync(!ShuffleActive));
        public void Seek(TimeSpan pos) => Run(s => s.TryChangePlaybackPositionAsync((_startTime + pos).Ticks));
    }
}
