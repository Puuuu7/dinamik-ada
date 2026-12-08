//! Windows medya oturumlari (Spotify, tarayicilar, Medya Oynatici...).
//! Kendi is parcaciginda calisir: oturum nesneleri orada tutulur, olaylarla guncellenir,
//! sonuc paylasilan bir duruma yazilir ve pencereye mesaj gonderilir.

use crate::util::*;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Clone, Default)]
pub struct MediaState {
    pub has_session: bool,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub shuffle: bool,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_shuffle: bool,
    pub can_seek: bool,
    /// 100 ns birimi
    pub position: i64,
    pub duration: i64,
    pub start: i64,
    /// konumun okundugu an (1601'den bu yana 100 ns)
    pub updated: i64,
    pub art: Option<Arc<Vec<u8>>>,
    pub art_version: u32,
}

impl MediaState {
    /// Son guncellemeden bu yana gecen sureyi ekleyerek tahmini konum (saniye).
    pub fn current_secs(&self) -> f64 {
        let mut p = self.position;
        if self.playing && self.updated > 0 {
            let dt = now_filetime() - self.updated;
            if dt > 0 && dt < 12 * 3600 * 10_000_000 {
                p += dt;
            }
        }
        if self.duration > 0 && p > self.duration {
            p = self.duration;
        }
        p.max(0) as f64 / 1e7
    }
    pub fn duration_secs(&self) -> f64 {
        self.duration.max(0) as f64 / 1e7
    }
}

pub enum Cmd {
    Toggle,
    Next,
    Prev,
    Shuffle,
    /// saniye
    Seek(f64),
}

enum Msg {
    Cmd(Cmd),
    Sessions,
    Select,
    Props(u64),
    Playback(u64),
    Timeline(u64),
}

pub struct Media {
    pub state: Arc<Mutex<MediaState>>,
    tx: Sender<Msg>,
}

pub const WM_MEDIA: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 10;

impl Media {
    pub fn start(hwnd: HWND) -> Media {
        let state = Arc::new(Mutex::new(MediaState::default()));
        let (tx, rx) = channel();
        let st = state.clone();
        let tx2 = tx.clone();
        let h = hwnd.0 as isize;
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut w = Worker { state: st, tx: tx2, rx, hwnd: h, mgr: None, sessions: vec![], tokens: vec![], cur: None, gen: 0, ev: vec![], cur_played: None };
            w.run();
        });
        Media { state, tx }
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(Msg::Cmd(c));
    }

    pub fn snapshot(&self) -> MediaState {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

struct Worker {
    state: Arc<Mutex<MediaState>>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    hwnd: isize,
    mgr: Option<GlobalSystemMediaTransportControlsSessionManager>,
    sessions: Vec<GlobalSystemMediaTransportControlsSession>,
    /// her oturumun "calma durumu degisti" abonelik belirteci
    tokens: Vec<i64>,
    cur: Option<GlobalSystemMediaTransportControlsSession>,
    /// secili oturumun en son calar gorundugu an (sarki gecisinde baska oturuma atlamamak icin)
    cur_played: Option<Instant>,
    gen: u64,
    /// secili oturumun abonelikleri (props, playback, timeline)
    ev: Vec<i64>,
}

fn id(s: &GlobalSystemMediaTransportControlsSession) -> String {
    s.SourceAppUserModelId().map(|h| h.to_string_lossy()).unwrap_or_default()
}

fn playing(s: &GlobalSystemMediaTransportControlsSession) -> bool {
    s.GetPlaybackInfo()
        .and_then(|i| i.PlaybackStatus())
        .map(|p| p == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing || p == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Changing)
        .unwrap_or(false)
}

impl Worker {
    fn notify(&self) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.hwnd as _)), WM_MEDIA, WPARAM(0), LPARAM(0));
        }
    }

    fn run(&mut self) {
        let mgr = match GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|op| op.join()) {
            Ok(m) => m,
            Err(e) => {
                log(&format!("Medya yoneticisi alinamadi: {e}"));
                return;
            }
        };
        let tx = self.tx.clone();
        let _ = mgr.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Msg::Sessions);
            Ok(())
        }));
        let tx = self.tx.clone();
        let _ = mgr.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Msg::Select);
            Ok(())
        }));
        self.mgr = Some(mgr);
        self.refresh();
        self.select();

        let mut props_due: Option<Instant> = None;
        let mut select_due: Option<Instant> = None;
        loop {
            let wait = [props_due, select_due]
                .iter()
                .flatten()
                .map(|t| t.saturating_duration_since(Instant::now()))
                .min()
                .unwrap_or(Duration::from_secs(5));
            match self.rx.recv_timeout(wait) {
                Ok(Msg::Cmd(c)) => self.command(c),
                Ok(Msg::Sessions) => {
                    self.refresh();
                    select_due = Some(Instant::now() + Duration::from_millis(30));
                }
                Ok(Msg::Select) => {
                    select_due.get_or_insert(Instant::now() + Duration::from_millis(30));
                }
                Ok(Msg::Props(g)) if g == self.gen => {
                    // sarki degisirken bilgiler parca parca gelir: kisa bekleme
                    props_due = Some(Instant::now() + Duration::from_millis(250));
                }
                Ok(Msg::Playback(g)) if g == self.gen => {
                    self.read_playback();
                    self.read_timeline();
                    self.notify();
                    select_due.get_or_insert(Instant::now() + Duration::from_millis(30));
                }
                Ok(Msg::Timeline(g)) if g == self.gen => {
                    self.read_timeline();
                    self.notify();
                }
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {
                    let now = Instant::now();
                    if select_due.is_some_and(|t| t <= now) {
                        select_due = None;
                        self.select();
                    }
                    if props_due.is_some_and(|t| t <= now) {
                        props_due = None;
                        self.read_props();
                        self.notify();
                    }
                    if props_due.is_none() && select_due.is_none() {
                        // kacan bir olaya karsi seyrek yedek kontrol (bazi sistemlerde SessionsChanged gelmiyor)
                        if self.sessions_changed() {
                            self.refresh();
                        }
                        self.select();
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn sessions_changed(&self) -> bool {
        let Some(mgr) = &self.mgr else { return false };
        let Ok(list) = mgr.GetSessions() else { return false };
        let n = list.Size().unwrap_or(0);
        if n as usize != self.sessions.len() {
            return true;
        }
        (0..n).any(|i| list.GetAt(i).map(|s| !self.sessions.iter().any(|x| id(x) == id(&s))).unwrap_or(false))
    }

    fn refresh(&mut self) {
        let Some(mgr) = &self.mgr else { return };
        let Ok(list) = mgr.GetSessions() else { return };
        for (s, t) in self.sessions.iter().zip(&self.tokens) {
            let _ = s.RemovePlaybackInfoChanged(*t);
        }
        let mut fresh = vec![];
        let n = list.Size().unwrap_or(0);
        for i in 0..n {
            if let Ok(s) = list.GetAt(i) {
                fresh.push(s);
            }
        }
        // ayni uygulamanin secili oturumu ayni nesne olarak kalsin
        if let Some(cur) = &self.cur {
            let cid = id(cur);
            if let Some(x) = fresh.iter_mut().find(|x| id(x) == cid) {
                *x = cur.clone();
            }
        }
        self.tokens.clear();
        for s in &fresh {
            let tx = self.tx.clone();
            let t = s
                .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = tx.send(Msg::Select);
                    Ok(())
                }))
                .unwrap_or(0);
            self.tokens.push(t);
        }
        self.sessions = fresh;
    }

    /// Calan oturumu tercih eder; yoksa mevcut oturumu korur.
    fn select(&mut self) {
        // Windows'un "su an etkin" saydigi oturum caliyorsa o kazanir (or. Chrome'da sessiz bir sekme varken Spotify baslatilinca)
        if let Some(sys) = self.mgr.as_ref().and_then(|m| m.GetCurrentSession().ok()) {
            if playing(&sys) {
                let sid = id(&sys);
                let mine = self.sessions.iter().find(|s| id(s) == sid).cloned();
                if let Some(p) = mine {
                    if self.cur.as_ref().map(id) != Some(sid) {
                        self.attach(Some(p));
                        return;
                    }
                }
            }
        }
        if let Some(cur) = &self.cur {
            // sarki degisirken oturum kisa sure "calmiyor" gorunur: birkac saniye baska oturuma gecme
            let recent = self.cur_played.is_some_and(|t| t.elapsed() < Duration::from_secs(4));
            if playing(cur) {
                self.cur_played = Some(Instant::now());
            }
            if playing(cur) || recent {
                let was = self.state.lock().map(|s| s.playing).unwrap_or(false);
                if !was {
                    self.read_playback();
                    self.notify();
                }
                return;
            }
        }
        if let Some(p) = self.sessions.iter().find(|s| playing(s)).cloned() {
            self.attach(Some(p));
            return;
        }
        if let Some(cur) = &self.cur {
            let cid = id(cur);
            if self.sessions.iter().any(|s| id(s) == cid) {
                let was = self.state.lock().map(|s| s.playing).unwrap_or(false);
                if was {
                    self.read_playback();
                    self.notify();
                }
                return;
            }
        }
        let current = self.mgr.as_ref().and_then(|m| m.GetCurrentSession().ok()).map(|s| id(&s));
        let pick = current.and_then(|c| self.sessions.iter().find(|s| id(s) == c).cloned()).or_else(|| self.sessions.first().cloned());
        self.attach(pick);
    }

    fn attach(&mut self, s: Option<GlobalSystemMediaTransportControlsSession>) {
        let same = match (&self.cur, &s) {
            (Some(a), Some(b)) => a == b,
            (None, None) => true,
            _ => false,
        };
        if same {
            if self.cur.is_some() {
                self.read_playback();
                self.notify();
            }
            return;
        }
        if let Some(old) = &self.cur {
            if self.ev.len() == 3 {
                let _ = old.RemoveMediaPropertiesChanged(self.ev[0]);
                let _ = old.RemovePlaybackInfoChanged(self.ev[1]);
                let _ = old.RemoveTimelinePropertiesChanged(self.ev[2]);
            }
        }
        self.ev.clear();
        self.gen += 1;
        self.cur_played = if s.as_ref().is_some_and(playing) { Some(Instant::now()) } else { None };
        self.cur = s.clone();
        let Some(s) = s else {
            if let Ok(mut st) = self.state.lock() {
                let v = st.art_version + 1;
                *st = MediaState { art_version: v, ..Default::default() };
            }
            self.notify();
            return;
        };
        let g = self.gen;
        let tx = self.tx.clone();
        let a = s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Msg::Props(g));
            Ok(())
        }));
        let tx = self.tx.clone();
        let b = s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Msg::Playback(g));
            Ok(())
        }));
        let tx = self.tx.clone();
        let c = s.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Msg::Timeline(g));
            Ok(())
        }));
        self.ev = vec![a.unwrap_or(0), b.unwrap_or(0), c.unwrap_or(0)];
        if let Ok(mut st) = self.state.lock() {
            st.has_session = true;
        }
        self.read_playback();
        self.read_timeline();
        self.read_props();
        self.notify();
    }

    fn read_playback(&mut self) {
        let Some(s) = &self.cur else { return };
        let Ok(info) = s.GetPlaybackInfo() else { return };
        let Ok(mut st) = self.state.lock() else { return };
        st.playing = info.PlaybackStatus().map(|p| p == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing).unwrap_or(false);
        st.shuffle = info.IsShuffleActive().and_then(|r| r.Value()).unwrap_or(false);
        if let Ok(c) = info.Controls() {
            st.can_next = c.IsNextEnabled().unwrap_or(false);
            st.can_prev = c.IsPreviousEnabled().unwrap_or(false);
            st.can_shuffle = c.IsShuffleEnabled().unwrap_or(false);
            st.can_seek = c.IsPlaybackPositionEnabled().unwrap_or(false);
        }
    }

    fn read_timeline(&mut self) {
        let Some(s) = &self.cur else { return };
        let Ok(t) = s.GetTimelineProperties() else { return };
        let Ok(mut st) = self.state.lock() else { return };
        let start = t.StartTime().map(|x| x.duration).unwrap_or(0);
        st.start = start;
        st.position = t.Position().map(|x| x.duration).unwrap_or(0) - start;
        st.duration = t.EndTime().map(|x| x.duration).unwrap_or(0) - start;
        st.updated = t.LastUpdatedTime().map(|x| x.universal_time).unwrap_or(0);
    }

    fn read_props(&mut self) {
        let Some(s) = self.cur.clone() else { return };
        let Ok(p) = s.TryGetMediaPropertiesAsync().and_then(|op| op.join()) else { return };
        let title = p.Title().map(|h| h.to_string_lossy()).unwrap_or_default();
        let artist = p.Artist().map(|h| h.to_string_lossy()).unwrap_or_default();
        let artist = if artist.is_empty() { p.AlbumArtist().map(|h| h.to_string_lossy()).unwrap_or_default() } else { artist };
        let mut art: Option<Vec<u8>> = None;
        if let Ok(thumb) = p.Thumbnail() {
            art = (|| -> windows::core::Result<Vec<u8>> {
                let stream = thumb.OpenReadAsync()?.join()?;
                let size = stream.Size()? as u32;
                if size == 0 || size > 20_000_000 {
                    return Ok(vec![]);
                }
                let reader = DataReader::CreateDataReader(&stream)?;
                reader.LoadAsync(size)?.join()?;
                let mut buf = vec![0u8; size as usize];
                reader.ReadBytes(&mut buf)?;
                Ok(buf)
            })()
            .ok()
            .filter(|b| !b.is_empty());
        }
        if self.cur.as_ref() != Some(&s) {
            return;
        }
        let Ok(mut st) = self.state.lock() else { return };
        // gecis sirasinda gelen bos/yarim bilgiyi gosterme
        if title.is_empty() && !st.title.is_empty() {
            return;
        }
        st.title = title;
        st.artist = artist;
        let same = match (&st.art, &art) {
            (Some(a), Some(b)) => a.as_slice() == b.as_slice(),
            (None, None) => true,
            _ => false,
        };
        if !same {
            st.art = art.map(Arc::new);
            st.art_version += 1;
        }
    }

    fn command(&mut self, c: Cmd) {
        let Some(s) = &self.cur else { return };
        // islemler arka planda tamamlanir; sonucunu beklemeye gerek yok
        let _ = match c {
            Cmd::Toggle => s.TryTogglePlayPauseAsync().map(|_| ()),
            Cmd::Next => s.TrySkipNextAsync().map(|_| ()),
            Cmd::Prev => s.TrySkipPreviousAsync().map(|_| ()),
            Cmd::Shuffle => {
                let on = self.state.lock().map(|s| s.shuffle).unwrap_or(false);
                s.TryChangeShuffleActiveAsync(!on).map(|_| ())
            }
            Cmd::Seek(secs) => {
                let start = self.state.lock().map(|s| s.start).unwrap_or(0);
                s.TryChangePlaybackPositionAsync(start + (secs * 1e7) as i64).map(|_| ())
            }
        };
    }
}
