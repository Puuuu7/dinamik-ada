//! Ada penceresi: kucuk haller, sade menu, acik menu (sekmeler), fare, gizleme, tam ekran, tepsi simgesi.

use crate::anim::*;
use crate::clip::Clip;
use crate::gfx::*;
use crate::installer;
use crate::media::*;
use crate::ole;
use crate::settings::*;
use crate::stats::{self, Stats};
use crate::util::*;
use crate::volume::Volume;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::IImageList;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const EXP_W: f32 = 460.0;
const EXP_H: f32 = 214.0;
const HOME_H: f32 = 240.0;
const SET_H: f32 = 336.0;
/// Centigin ust kenara karisan omuz kavisi (DIP)
const FLARE: f32 = 10.0;
const MINI_W: f32 = 300.0;
const MINI_H: f32 = 80.0;

const ID_FRAME: usize = 1;
const ID_POLL: usize = 2;
const ID_TICK: usize = 3;
const ID_SLOW: usize = 4;

const WM_TRAY: u32 = WM_APP + 1;
const WM_DRAGOUT: u32 = WM_APP + 2;
const WM_CLIPBOARDUPDATE: u32 = 0x031D;

const HOVER: C = C(1.0, 1.0, 1.0, 0.14);
const PRESS: C = C(1.0, 1.0, 1.0, 0.24);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Home,
    Timer,
    Clip,
    Shelf,
    Stats,
    Settings,
}

impl Tab {
    fn from_id(s: &str) -> Tab {
        match s {
            "timer" => Tab::Timer,
            "clip" => Tab::Clip,
            "shelf" => Tab::Shelf,
            "stats" => Tab::Stats,
            _ => Tab::Home,
        }
    }
    fn id(self) -> &'static str {
        match self {
            Tab::Home => "home",
            Tab::Timer => "timer",
            Tab::Clip => "clip",
            Tab::Shelf => "shelf",
            Tab::Stats => "stats",
            Tab::Settings => "settings",
        }
    }
    fn glyph(self) -> u32 {
        match self {
            Tab::Home => 0xE8D6, // nota
            Tab::Timer => 0xE916,
            Tab::Clip => 0xE77F,
            Tab::Shelf => 0xE7B8,
            Tab::Stats => 0xE9D9,
            Tab::Settings => 0xE713,
        }
    }
    fn short(self) -> &'static str {
        match self {
            Tab::Home => "Müzik",
            Tab::Timer => "Sayaç",
            Tab::Clip => "Pano",
            Tab::Shelf => "Raf",
            Tab::Stats => "Sistem",
            Tab::Settings => "Ayarlar",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Tab::Timer => "Zamanlayıcı",
            t => t.short(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Panel {
    Idle,
    Media,
    Hud,
    Timer,
    Alert,
    Mini,
    Expanded,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    None,
    Shell,
    Tab(Tab),
    Clear,
    Play,
    Prev,
    Next,
    Shuffle,
    Output,
    Mute,
    Volume,
    Seek,
    Preset(u32),
    TimerAdd,
    TimerPause,
    TimerCancel,
    ClipRow(usize),
    ClipDel(usize),
    ShelfTile(usize),
    ShelfDel(usize),
    Opt(usize),
    Style(bool),
    TabToggle(usize),
    TabLeft(usize),
    TabRight(usize),
    Quit,
}

struct Tmr {
    end: Instant,
    paused: Option<Duration>,
    total: Duration,
}

impl Tmr {
    fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.end.saturating_duration_since(Instant::now()))
    }
}

pub struct Island {
    hwnd: HWND,
    g: Gfx,
    s: Settings,
    media: Media,
    m: MediaState,
    art: Option<Img>,
    art_ver: u32,
    accent: C,
    vol: Volume,
    clip: Clip,
    stats: Stats,
    autostart: bool,

    expanded: bool,
    mini: bool,
    tab: Tab,
    panel: Panel,
    prev: Option<(Panel, Anim)>,
    fade_in: Anim,
    w: Anim,
    h: Anim,
    rad: Anim,
    hide: Anim,
    hidden_up: bool,
    visible: bool,

    hud_until: Option<Instant>,
    timer: Option<Tmr>,
    alert: Option<Instant>,
    last_playing: Option<Instant>,
    last_title: Option<String>,
    flash: Option<(String, Instant)>,

    hits: Vec<(R, Hit)>,
    hover: Hit,
    down: Hit,
    mouse: (f32, f32),
    origin: (f32, f32),
    vol_rect: R,
    seek_rect: R,
    dragging_vol: bool,
    shelf_down: Option<(usize, f32, f32)>,
    drop_inside: bool,
    dragging_out: bool,
    hover_since: Option<Instant>,
    outside_since: Option<Instant>,
    pinned: Deadline,
    no_hover: Deadline,
    reveal_hold: Deadline,
    clip_scroll: f32,
    shelf_scroll: f32,
    clip_max: f32,
    shelf_max: f32,
    icons: HashMap<String, Option<Img>>,
    frame_ms: u32,
    polls: u32,
    ticks: u32,
    mon: RECT,
    /// tasima: basilan ekran noktasi ve tutma yeri (capaya gore piksel)
    move_press: Option<(i32, i32, f32, f32)>,
    moving: bool,
    tray_msg: u32,
    started: Instant,
}

thread_local! {
    static ISLAND: RefCell<Option<Box<Island>>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Island) -> R) -> Option<R> {
    ISLAND.with(|c| match c.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(|i| f(i)),
        Err(_) => None,
    })
}

pub fn run() {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("DinamikAdaIsland");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: inst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            w!("Dinamik Ada"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(inst.into()),
            None,
        ) else {
            log("Ada penceresi olusturulamadi");
            return;
        };

        let island = Island::new(hwnd);
        ISLAND.with(|c| *c.borrow_mut() = Some(Box::new(island)));
        let _ = AddClipboardFormatListener(hwnd);
        ole::register(hwnd);
        with(|i| {
            i.add_tray();
            i.update_view();
            i.render();
        });
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(Some(hwnd), ID_POLL, 50, None);
        SetTimer(Some(hwnd), ID_TICK, 250, None);
        SetTimer(Some(hwnd), ID_SLOW, 1000, None);

        crate::start_quit_listener(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        ISLAND.with(|c| *c.borrow_mut() = None);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_DRAGOUT => {
            // surukleme kendi mesaj dongusunu calistirir: durum odunc alinmadan yapilmali
            let path = with(|i| {
                let p = i.s.shelf.get(wp.0).cloned();
                if p.is_some() {
                    i.dragging_out = true;
                }
                p
            })
            .flatten();
            if let Some(p) = path {
                ole::drag_out(&p);
                with(|i| {
                    i.dragging_out = false;
                    if !exists(&p) {
                        i.s.shelf.retain(|x| x != &p);
                        i.s.save();
                    }
                    i.outside_since = None;
                    i.redraw();
                });
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            with(|i| i.shutdown());
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => {}
    }
    if let Some(Some(r)) = with(|i| i.handle(msg, wp, lp)) {
        return r;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

impl Island {
    fn new(hwnd: HWND) -> Island {
        let mut s = Settings::load();
        s.shelf.retain(|p| exists(p));
        let mut clip = Clip::new(s.clipboard_history);
        clip.load();
        let idle_w = if s.is_notch() { 190.0 } else { 160.0 };
        let mut i = Island {
            hwnd,
            g: Gfx::new().expect("Direct2D"),
            media: Media::start(hwnd),
            m: MediaState::default(),
            art: None,
            art_ver: 0,
            accent: WHITE,
            vol: Volume::new(),
            clip,
            stats: Stats::new(),
            autostart: installer::autostart(),
            expanded: false,
            mini: false,
            tab: Tab::Home,
            panel: Panel::Idle,
            prev: None,
            fade_in: Anim::new(1.0),
            w: Anim::new(idle_w),
            h: Anim::new(30.0),
            rad: Anim::new(if s.is_notch() { 12.0 } else { 15.0 }),
            hide: Anim::new(0.0),
            hidden_up: false,
            visible: true,
            hud_until: None,
            timer: None,
            alert: None,
            last_playing: None,
            last_title: None,
            flash: None,
            hits: vec![],
            hover: Hit::None,
            down: Hit::None,
            mouse: (-1000.0, -1000.0),
            origin: (0.0, 0.0),
            vol_rect: R::default(),
            seek_rect: R::default(),
            dragging_vol: false,
            shelf_down: None,
            drop_inside: false,
            dragging_out: false,
            hover_since: None,
            outside_since: None,
            move_press: None,
            moving: false,
            pinned: Deadline::NONE,
            no_hover: Deadline::NONE,
            reveal_hold: Deadline::NONE,
            clip_scroll: 0.0,
            shelf_scroll: 0.0,
            clip_max: 0.0,
            shelf_max: 0.0,
            icons: HashMap::new(),
            frame_ms: 0,
            polls: 0,
            ticks: 0,
            mon: RECT::default(),
            tray_msg: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
            started: Instant::now(),
            s,
        };
        i.vol.poll();
        i.update_monitor();
        i.fix_tab();
        i
    }

    fn shutdown(&mut self) {
        unsafe {
            let _ = RemoveClipboardFormatListener(self.hwnd);
            let nid = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.hwnd, uID: 1, ..Default::default() };
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        ole::unregister(self.hwnd);
        self.s.save();
    }

    // ------------------------------------------------------------ mesajlar

    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_TIMER => {
                match wp.0 {
                    ID_FRAME => self.render(),
                    ID_POLL => self.on_poll(),
                    ID_TICK => self.on_tick(),
                    ID_SLOW => self.on_slow(),
                    _ => {}
                }
                Some(LRESULT(0))
            }
            WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_MOUSEMOVE => {
                self.on_move(lp);
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                self.on_down(lp, msg == WM_LBUTTONDBLCLK);
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                self.on_up(lp);
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                let delta = ((wp.0 >> 16) & 0xFFFF) as u16 as i16;
                self.on_wheel(delta as f32 / 120.0);
                Some(LRESULT(0))
            }
            WM_SETCURSOR => {
                let clickable = !matches!(self.hover, Hit::None | Hit::Shell) || (!self.expanded && self.hover == Hit::Shell);
                unsafe {
                    SetCursor(LoadCursorW(None, if clickable { IDC_HAND } else { IDC_ARROW }).ok());
                }
                Some(LRESULT(1))
            }
            WM_CLIPBOARDUPDATE => {
                if self.clip.on_update(self.hwnd) && self.expanded && self.tab == Tab::Clip {
                    self.redraw();
                }
                Some(LRESULT(0))
            }
            WM_MEDIA => {
                self.on_media();
                Some(LRESULT(0))
            }
            ole::WM_DROPEV => Some(LRESULT(self.on_drop(wp.0))),
            WM_TRAY => {
                let ev = (lp.0 & 0xFFFF) as u32;
                if ev == WM_LBUTTONUP {
                    self.open_tab(Tab::Home);
                } else if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU {
                    self.tray_menu();
                }
                Some(LRESULT(0))
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
                self.update_monitor();
                self.redraw();
                None
            }
            WM_CLOSE => {
                // WM_DESTROY burada iç içe gelir ve durum ödünç alınmış olur: kapanış işlerini şimdi yap
                self.shutdown();
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
                Some(LRESULT(0))
            }
            m if m == self.tray_msg && m != 0 => {
                self.add_tray();
                None
            }
            _ => None,
        }
    }

    // ------------------------------------------------------------ tepsi simgesi

    fn add_tray(&mut self) {
        unsafe {
            let inst = GetModuleHandleW(None).unwrap_or_default();
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: WM_TRAY,
                hIcon: LoadIconW(Some(inst.into()), PCWSTR(1 as _)).unwrap_or_default(),
                ..Default::default()
            };
            let tip = wide("Dinamik Ada");
            nid.szTip[..tip.len()].copy_from_slice(&tip);
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        }
    }

    fn tray_menu(&mut self) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let _ = AppendMenuW(menu, MF_STRING, 1, w!("Ayarlar"));
            let _ = AppendMenuW(menu, MF_STRING, 2, w!("Pano geçmişi"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, 3, w!("Çıkış"));
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, None, self.hwnd, None);
            let _ = DestroyMenu(menu);
            match cmd.0 {
                1 => self.open_tab(Tab::Settings),
                2 => self.open_tab(Tab::Clip),
                3 => {
                    let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                _ => {}
            }
        }
    }

    pub fn open_tab(&mut self, t: Tab) {
        if !self.visible {
            self.set_visible(true);
        }
        self.pinned = Deadline::after(6000);
        self.expand(Some(t), false);
    }

    // ------------------------------------------------------------ durum

    fn floating(&self) -> bool {
        self.s.movable && self.s.pos.is_some()
    }

    /// Centik bicimi yalnizca ekranin ustune yapisikken.
    fn notch(&self) -> bool {
        self.s.is_notch() && !self.floating()
    }

    /// Adanin ust-orta noktasi (ekran pikseli). Tasinmissa ekran icinde tutulur.
    fn anchor(&self) -> (f32, f32) {
        let k = self.k();
        let center = (self.mon.left + self.mon.right) as f32 / 2.0;
        match self.s.pos.filter(|_| self.s.movable) {
            None => (center, self.mon.top as f32),
            Some([x, y]) => {
                let half = (self.w.value() / 2.0 + 2.0) * k;
                let hh = (self.h.value() + 2.0) * k;
                let cx = (self.mon.left as f32 + x * k).clamp(self.mon.left as f32 + half, (self.mon.right as f32 - half).max(self.mon.left as f32 + half));
                let top = (self.mon.top as f32 + y * k).clamp(self.mon.top as f32, (self.mon.bottom as f32 - hh).max(self.mon.top as f32));
                (cx, top)
            }
        }
    }

    fn top_gap(&self) -> f32 {
        if self.notch() || self.floating() {
            0.0
        } else {
            7.0
        }
    }

    fn visible_tabs(&self) -> Vec<Tab> {
        self.s.tab_order.iter().filter(|t| !self.s.hidden_tabs.contains(t)).map(|t| Tab::from_id(t)).collect()
    }

    fn fix_tab(&mut self) {
        if self.tab != Tab::Settings && self.s.hidden_tabs.iter().any(|t| t == self.tab.id()) {
            self.tab = self.visible_tabs().first().copied().unwrap_or(Tab::Settings);
        }
    }

    fn hud_active(&self) -> bool {
        self.hud_until.is_some_and(|t| Instant::now() < t)
    }

    fn show_media_compact(&self) -> bool {
        self.s.media_activity
            && self.m.has_session
            && !self.m.title.is_empty()
            && (self.m.playing || self.last_playing.is_some_and(|t| t.elapsed() < Duration::from_secs(15)))
    }

    fn expanded_height(&self) -> f32 {
        match self.tab {
            Tab::Home => HOME_H,
            Tab::Settings => SET_H,
            _ => EXP_H,
        }
    }

    /// Bosta: yalnizca gorunum degistiyse ya da calisan sayac varsa ciz (her ceyrek saniye bos cizim yapma).
    fn refresh_view(&mut self) {
        let (p, w, h) = self.view_target();
        let running = self.timer.as_ref().is_some_and(|t| t.paused.is_none());
        let changed = p != self.panel || (self.w.target() - w).abs() > 0.01 || (self.h.target() - h).abs() > 0.01;
        if changed || (running && !self.hidden_up && self.visible) {
            self.update_view();
        }
    }

    fn view_target(&self) -> (Panel, f32, f32) {
        if self.expanded && self.mini {
            (Panel::Mini, MINI_W, MINI_H)
        } else if self.expanded {
            (Panel::Expanded, EXP_W, self.expanded_height())
        } else if self.alert.is_some() {
            (Panel::Alert, 250.0, 34.0)
        } else if self.hud_active() {
            (Panel::Hud, 250.0, 32.0)
        } else if self.show_media_compact() {
            (Panel::Media, if self.timer.is_some() { 236.0 } else { 196.0 }, 32.0)
        } else if self.timer.is_some() {
            (Panel::Timer, 170.0, 32.0)
        } else {
            (Panel::Idle, if self.s.is_notch() { 190.0 } else { 160.0 }, 30.0)
        }
    }

    fn update_view(&mut self) {
        let (p, w, h) = self.view_target();
        if p != self.panel {
            let old = self.panel;
            let mut out = Anim::new(self.fade_in.value());
            out.go(0.0, 90, Ease::Linear);
            self.prev = if old == Panel::Idle { None } else { Some((old, out)) };
            self.panel = p;
            self.fade_in.set(0.0);
            let delay = if matches!(p, Panel::Expanded | Panel::Mini) { 150 } else { 90 };
            self.fade_in.go_delayed(1.0, 220, delay, Ease::Linear);
        }
        self.animate_shell(w, h);
        self.redraw();
    }

    fn animate_shell(&mut self, w: f32, h: f32) {
        let (tw, th) = (self.w.target(), self.h.target());
        if (tw - w).abs() < 0.01 && (th - h).abs() < 0.01 {
            return;
        }
        let growing = w * h > tw * th;
        let (ms, e) = if growing { (440, Ease::Back) } else { (300, Ease::Cubic) };
        self.w.go(w, ms, e);
        self.h.go(h, ms, e);
        let r = if self.notch() {
            if self.expanded {
                24.0
            } else {
                12.0
            }
        } else if self.expanded {
            26.0
        } else {
            h / 2.0
        };
        self.rad.go(r, ms, Ease::Cubic);
    }

    fn expand(&mut self, tab: Option<Tab>, mini: bool) {
        if let Some(t) = tab {
            self.tab = t;
            self.fix_tab();
        }
        if self.expanded {
            if self.mini && !mini {
                self.mini = false;
            }
            self.update_view();
            return;
        }
        self.expanded = true;
        self.mini = mini;
        self.outside_since = None;
        self.vol.poll();
        self.update_view();
    }

    fn collapse(&mut self) {
        if !self.expanded {
            return;
        }
        self.expanded = false;
        self.mini = false;
        self.hover = Hit::None;
        self.update_view();
    }

    // ------------------------------------------------------------ zamanlayicilar

    fn animating(&self) -> bool {
        !(self.w.done() && self.h.done() && self.rad.done() && self.hide.done() && self.fade_in.done() && self.prev.is_none())
    }

    /// Cizim temposu: animasyon varken 60, muzik cubuklari/uyari varken ~15 kare/sn, yoksa hic.
    fn schedule(&mut self) {
        let bars = self.m.playing && self.visible && !self.hidden_up && matches!(self.panel, Panel::Media | Panel::Mini | Panel::Expanded);
        let ms = if self.animating() {
            16
        } else if bars || self.alert.is_some() || (self.expanded && self.tab == Tab::Home && self.m.playing) {
            // ses cubuklari ve ilerleme cubugu icin ~15 kare/sn yeterli
            66
        } else {
            0
        };
        if ms != self.frame_ms {
            unsafe {
                if ms == 0 {
                    let _ = KillTimer(Some(self.hwnd), ID_FRAME);
                } else {
                    SetTimer(Some(self.hwnd), ID_FRAME, ms, None);
                }
            }
            self.frame_ms = ms;
        }
    }

    fn redraw(&mut self) {
        // en kisa yoldan bir kare ciz, devami zamanlayiciyla
        self.render();
    }

    fn on_poll(&mut self) {
        self.polls += 1;
        let now = Instant::now();
        let over = self.cursor_over();
        if !self.expanded {
            if over && self.s.expand_on_hover && self.alert.is_none() && !self.no_hover.active() && self.visible && !self.hidden_up {
                let t = *self.hover_since.get_or_insert(now);
                if now.duration_since(t) >= Duration::from_millis(140) {
                    self.hover_since = None;
                    // muzik caliyorsa dogrudan muzik sekmesi
                    let tab = if self.m.playing && !self.s.hidden_tabs.iter().any(|t| t == Tab::Home.id()) { Some(Tab::Home) } else { None };
                    self.expand(tab, self.s.minimal_hover);
                }
            } else {
                self.hover_since = None;
            }
        } else if over || self.moving || self.drop_inside || self.dragging_out || self.dragging_vol || self.pinned.active() {
            self.outside_since = None;
        } else {
            let t = *self.outside_since.get_or_insert(now);
            if now.duration_since(t) > Duration::from_millis(380) {
                self.outside_since = None;
                self.collapse();
            }
        }
        if !over && self.hover != Hit::None && !self.dragging_vol {
            self.hover = Hit::None;
            self.redraw();
        }
        if self.polls % 3 == 0 {
            let before = (self.vol.level, self.vol.muted);
            let changed = self.vol.poll();
            if changed && self.s.volume_hud && !self.dragging_vol {
                self.hud_until = Some(now + Duration::from_millis(1600));
                if !self.expanded {
                    self.update_view();
                }
            }
            if before != (self.vol.level, self.vol.muted) && self.expanded {
                self.redraw();
            }
        }
        self.update_auto_hide();
    }

    fn on_tick(&mut self) {
        self.ticks += 1;
        if self.ticks % 2 == 0 {
            self.check_fullscreen();
        }
        if let Some(t) = &self.timer {
            if t.paused.is_none() && t.left().is_zero() {
                self.timer_finished();
            }
        }
        if self.alert.is_some_and(|t| t.elapsed() > Duration::from_secs(30)) {
            self.alert = None;
        }
        if self.flash.as_ref().is_some_and(|(_, t)| Instant::now() > *t) {
            self.flash = None;
        }
        if self.expanded {
            // muzik calarken kare zamanlayicisi zaten ciziyor; sayac sekmesi yalnizca sayac isliyorken degisir
            let timer_live = self.tab == Tab::Timer && !self.mini && self.timer.as_ref().is_some_and(|t| t.paused.is_none());
            if timer_live && self.frame_ms == 0 {
                self.redraw();
            }
        } else {
            self.refresh_view();
        }
    }

    fn on_slow(&mut self) {
        self.stats.sample();
        if self.expanded && !self.mini && self.tab == Tab::Stats {
            self.redraw();
        }
        if self.visible {
            unsafe {
                let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    // ------------------------------------------------------------ muzik

    fn on_media(&mut self) {
        let m = self.media.snapshot();
        if m.playing {
            self.last_playing = Some(Instant::now());
        }
        let has = m.has_session && !m.title.is_empty();
        if has && self.last_title.as_deref() != Some(m.title.as_str()) {
            // kendiliginden gizle acikken sarki degisince ada kisaca iner
            if self.last_title.is_some() && self.s.media_activity {
                self.reveal_hold = Deadline::after(2500);
            }
            self.last_title = Some(m.title.clone());
        }
        if m.art_version != self.art_ver {
            self.art_ver = m.art_version;
            self.art = m.art.as_ref().and_then(|b| self.g.decode(b, 160));
            self.accent = self.art.as_ref().map(|a| self.g.accent(a)).unwrap_or(WHITE);
        }
        self.m = m;
        if self.expanded {
            self.redraw();
        } else {
            self.update_view();
        }
    }

    // ------------------------------------------------------------ zamanlayici

    fn start_timer(&mut self, mins: u32) {
        let d = Duration::from_secs(mins as u64 * 60);
        self.timer = Some(Tmr { end: Instant::now() + d, paused: None, total: d });
        self.alert = None;
        self.update_view();
    }

    fn timer_finished(&mut self) {
        self.timer = None;
        self.alert = Some(Instant::now());
        if self.expanded && !self.cursor_over() {
            self.expanded = false;
            self.mini = false;
        }
        std::thread::spawn(|| {
            for _ in 0..3 {
                unsafe {
                    let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONEXCLAMATION);
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        self.update_view();
    }

    fn fmt_timer(d: Duration) -> String {
        let secs = (d.as_millis() as u64).div_ceil(1000);
        if secs >= 3600 {
            format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
        } else {
            format!("{}:{:02}", secs / 60, secs % 60)
        }
    }

    // ------------------------------------------------------------ ekran, tam ekran, gizleme

    fn update_monitor(&mut self) {
        unsafe {
            let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(mon, &mut mi).as_bool() {
                self.mon = mi.rcMonitor;
            }
            let mut dx = 96u32;
            let mut dy = 96u32;
            if windows::Win32::UI::HiDpi::GetDpiForMonitor(mon, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() {
                self.g.dpi = dx as f32;
            }
        }
    }

    fn k(&self) -> f32 {
        self.g.dpi / 96.0
    }

    /// Imlec adanin ustunde mi? Hap gorunumunde ekranin ust kenari ile ada arasindaki bosluk da sayilir.
    fn cursor_over(&self) -> bool {
        if !self.visible || self.hidden_up {
            return false;
        }
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return false;
        }
        let k = self.k();
        let (cx, top) = self.anchor();
        let x = (pt.x as f32 - cx) / k;
        let y = (pt.y as f32 - top) / k;
        let w = self.w.value();
        let h = self.h.value();
        let bottom = self.top_gap() + h + self.hide.value();
        x >= -w / 2.0 - 2.0 && x <= w / 2.0 + 2.0 && y >= -1.0 && y <= bottom + 2.0
    }

    fn cursor_in_reveal_zone(&self) -> bool {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return false;
        }
        if self.floating() {
            return self.cursor_over();
        }
        let k = self.k();
        let cx = (self.mon.left + self.mon.right) as f32 / 2.0;
        let x = (pt.x as f32 - cx) / k;
        let y = (pt.y - self.mon.top) as f32 / k;
        let half = (self.w.value() / 2.0 + 20.0).max(130.0);
        (y <= 6.0 && y >= -2.0 && x.abs() <= half) || (!self.hidden_up && self.cursor_over())
    }

    fn update_auto_hide(&mut self) {
        let mut hide = false;
        if self.s.auto_hide && self.visible && !self.floating() {
            if self.cursor_in_reveal_zone() || self.drop_inside {
                self.reveal_hold = Deadline::after(900);
            }
            // muzik ya da zamanlayici varken de saklanir; yalnizca acik menu, ses gostergesi ve uyari gorunur kalir
            hide = !self.expanded && self.alert.is_none() && !self.hud_active() && !self.reveal_hold.active();
        }
        if hide == self.hidden_up {
            return;
        }
        self.hidden_up = hide;
        let y = if hide { -(self.h.target() + self.top_gap() + 6.0) } else { 0.0 };
        self.hide.go(y, if hide { 280 } else { 200 }, Ease::Cubic);
        self.redraw();
    }

    fn set_visible(&mut self, v: bool) {
        if v == self.visible {
            return;
        }
        self.visible = v;
        unsafe {
            let _ = ShowWindow(self.hwnd, if v { SW_SHOWNOACTIVATE } else { SW_HIDE });
            if v {
                let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        if v {
            self.redraw();
        }
    }

    fn check_fullscreen(&mut self) {
        let hide = self.s.hide_in_fullscreen && !self.drop_inside && !self.pinned.active() && is_fullscreen(self.hwnd);
        if hide && self.visible {
            if self.expanded {
                self.expanded = false;
                self.mini = false;
                self.update_view();
            }
            self.set_visible(false);
        } else if !hide && !self.visible {
            self.set_visible(true);
        }
    }

    // ------------------------------------------------------------ fare

    fn local(&self, lp: LPARAM) -> (f32, f32) {
        let x = (lp.0 & 0xFFFF) as u16 as i16 as f32;
        let y = ((lp.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
        let k = self.k();
        (x / k - self.origin.0, y / k - self.origin.1)
    }

    fn hit_at(&self, x: f32, y: f32) -> Hit {
        for (r, h) in self.hits.iter().rev() {
            if r.contains(x, y) {
                return *h;
            }
        }
        let w = self.w.value();
        let h = self.h.value();
        if x >= -1.0 && x <= w + 1.0 && y >= -self.top_gap() - 1.0 && y <= h + 1.0 {
            Hit::Shell
        } else {
            Hit::None
        }
    }

    fn on_move(&mut self, lp: LPARAM) {
        let (x, y) = self.local(lp);
        self.mouse = (x, y);
        if self.dragging_vol {
            self.set_volume_from(x);
            return;
        }
        if let Some((px, py, gx, gy)) = self.move_press {
            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                if !self.moving && ((pt.x - px).abs() > 4 || (pt.y - py).abs() > 4) {
                    self.moving = true;
                    self.hover = Hit::None;
                }
                if self.moving {
                    self.move_to(pt.x as f32 - gx, pt.y as f32 - gy);
                    return;
                }
            }
        }
        if let Some((idx, sx, sy)) = self.shelf_down {
            if (x - sx).abs() > 4.0 || (y - sy).abs() > 4.0 {
                self.shelf_down = None;
                self.down = Hit::None;
                unsafe {
                    let _ = ReleaseCapture();
                    let _ = PostMessageW(Some(self.hwnd), WM_DRAGOUT, WPARAM(idx), LPARAM(0));
                }
                return;
            }
        }
        let h = self.hit_at(x, y);
        if h != self.hover {
            self.hover = h;
            self.redraw();
        }
    }

    /// Tasima sirasinda: ust-orta noktayi yeni yere koyar; ekranin ust ortasina yaklasinca yerine oturur.
    fn move_to(&mut self, cx: f32, top: f32) {
        let k = self.k();
        let center = (self.mon.left + self.mon.right) as f32 / 2.0;
        let snap = (top - self.mon.top as f32) < 16.0 * k && (cx - center).abs() < 90.0 * k;
        self.s.pos = if snap { None } else { Some([(cx - self.mon.left as f32) / k, (top - self.mon.top as f32) / k]) };
        self.hidden_up = false;
        self.hide.set(0.0);
        self.redraw();
    }

    fn set_volume_from(&mut self, x: f32) {
        let r = self.vol_rect;
        if r.w <= 0.0 {
            return;
        }
        let v = ((x - r.x) / r.w).clamp(0.0, 1.0);
        self.vol.set(v);
        self.redraw();
    }

    fn on_down(&mut self, lp: LPARAM, dbl: bool) {
        let (x, y) = self.local(lp);
        self.mouse = (x, y);
        let h = self.hit_at(x, y);
        self.down = h;
        unsafe {
            SetCapture(self.hwnd);
        }
        self.move_press = None;
        if h == Hit::Shell && self.s.movable {
            if dbl && self.floating() {
                // cift tik: ekranin ust ortasina geri don
                self.s.pos = None;
                self.s.save();
                self.down = Hit::None;
            } else {
                let mut pt = POINT::default();
                if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                    let (cx, top) = self.anchor();
                    self.move_press = Some((pt.x, pt.y, pt.x as f32 - cx, pt.y as f32 - top));
                }
            }
        }
        match h {
            Hit::Volume => {
                self.dragging_vol = true;
                self.set_volume_from(x);
            }
            Hit::Seek => {
                let r = self.seek_rect;
                if self.m.can_seek && self.m.duration > 0 && r.w > 0.0 {
                    let f = ((x - r.x) / r.w).clamp(0.0, 1.0) as f64;
                    self.media.send(Cmd::Seek(self.m.duration_secs() * f));
                }
            }
            Hit::ShelfTile(i) => {
                if dbl {
                    if let Some(p) = self.s.shelf.get(i) {
                        shell_open(p);
                    }
                    self.down = Hit::None;
                } else {
                    self.shelf_down = Some((i, x, y));
                }
            }
            _ => {}
        }
        self.redraw();
    }

    fn on_up(&mut self, lp: LPARAM) {
        unsafe {
            let _ = ReleaseCapture();
        }
        let (x, y) = self.local(lp);
        let h = self.hit_at(x, y);
        let down = self.down;
        self.down = Hit::None;
        self.shelf_down = None;
        self.move_press = None;
        if self.moving {
            self.moving = false;
            self.s.save();
            self.redraw();
            return;
        }
        if self.dragging_vol {
            self.dragging_vol = false;
            self.redraw();
            return;
        }
        if h == down && h != Hit::None {
            self.activate(h);
        }
        self.redraw();
    }

    fn on_wheel(&mut self, steps: f32) {
        if !self.expanded {
            // tekerlek sesi degistirir; bu sirada ada acilmasin
            self.hover_since = None;
            self.no_hover = Deadline::after(2000);
            self.vol.step(steps * 0.02);
            self.vol.poll();
            if self.s.volume_hud {
                self.hud_until = Some(Instant::now() + Duration::from_millis(1600));
            }
            self.update_view();
            return;
        }
        if self.mini {
            return;
        }
        match self.tab {
            Tab::Clip => self.clip_scroll = (self.clip_scroll - steps * 40.0).clamp(0.0, self.clip_max),
            Tab::Shelf => self.shelf_scroll = (self.shelf_scroll - steps * 40.0).clamp(0.0, self.shelf_max),
            _ => return,
        }
        self.redraw();
    }

    fn on_drop(&mut self, kind: usize) -> isize {
        match kind {
            ole::DROP_ENTER => {
                if self.dragging_out {
                    return 0;
                }
                self.drop_inside = true;
                self.expand(Some(Tab::Shelf), false);
                1
            }
            ole::DROP_OVER => self.drop_inside as isize,
            ole::DROP_LEAVE => {
                self.drop_inside = false;
                self.redraw();
                0
            }
            ole::DROP_DROP => {
                self.drop_inside = false;
                let files = std::mem::take(&mut *ole::DROPPED.lock().unwrap());
                for f in files {
                    if !self.s.shelf.iter().any(|x| x.eq_ignore_ascii_case(&f)) {
                        self.s.shelf.push(f);
                    }
                }
                self.s.save();
                self.redraw();
                1
            }
            _ => 0,
        }
    }

    fn activate(&mut self, h: Hit) {
        match h {
            Hit::Shell => {
                if self.alert.is_some() {
                    self.alert = None;
                    self.update_view();
                } else if !self.expanded || self.mini {
                    // sade moddayken tiklama tam menuyu acar
                    self.expand(None, false);
                }
            }
            Hit::Tab(t) => {
                self.tab = t;
                self.update_view();
            }
            Hit::Play => self.media.send(Cmd::Toggle),
            Hit::Prev => self.media.send(Cmd::Prev),
            Hit::Next => self.media.send(Cmd::Next),
            Hit::Shuffle => self.media.send(Cmd::Shuffle),
            Hit::Output => shell_open("ms-settings:sound"),
            Hit::Mute => {
                self.vol.toggle_mute();
                self.vol.poll();
            }
            Hit::Preset(m) => self.start_timer(m),
            Hit::TimerAdd => {
                if let Some(t) = &mut self.timer {
                    let one = Duration::from_secs(60);
                    match &mut t.paused {
                        Some(p) => *p += one,
                        None => t.end += one,
                    }
                    t.total += one;
                }
            }
            Hit::TimerPause => {
                if let Some(t) = &mut self.timer {
                    match t.paused {
                        Some(p) => {
                            t.end = Instant::now() + p;
                            t.paused = None;
                        }
                        None => t.paused = Some(t.left()),
                    }
                }
            }
            Hit::TimerCancel => {
                self.timer = None;
                self.update_view();
            }
            Hit::ClipRow(i) => {
                if self.clip.copy_back(self.hwnd, i) {
                    self.flash = Some(("Kopyalandı ✓".into(), Instant::now() + Duration::from_millis(1300)));
                }
            }
            Hit::ClipDel(i) => self.clip.remove(i),
            Hit::ShelfTile(_) => {}
            Hit::ShelfDel(i) => {
                if i < self.s.shelf.len() {
                    self.s.shelf.remove(i);
                    self.s.save();
                }
            }
            Hit::Clear => {
                match self.tab {
                    Tab::Clip => self.clip.clear(),
                    Tab::Shelf => {
                        self.s.shelf.clear();
                        self.s.save();
                    }
                    _ => {}
                }
            }
            Hit::Opt(o) => self.toggle_option(o),
            Hit::Style(notch) => {
                let st = if notch { "notch" } else { "pill" };
                if self.s.style != st {
                    self.s.style = st.into();
                    self.s.save();
                    // yeni gorunume gore koseler ve boyut
                    self.w.set(self.w.value());
                    self.update_view();
                    let r = if notch { 24.0 } else { 26.0 };
                    self.rad.go(r, 200, Ease::Cubic);
                }
            }
            Hit::TabToggle(i) => {
                if let Some(id) = self.s.tab_order.get(i).cloned() {
                    if let Some(p) = self.s.hidden_tabs.iter().position(|x| *x == id) {
                        self.s.hidden_tabs.remove(p);
                    } else {
                        self.s.hidden_tabs.push(id);
                    }
                    self.s.save();
                }
            }
            Hit::TabLeft(i) | Hit::TabRight(i) => {
                let j = if matches!(h, Hit::TabLeft(_)) { i.wrapping_sub(1) } else { i + 1 };
                if j < self.s.tab_order.len() && i < self.s.tab_order.len() {
                    self.s.tab_order.swap(i, j);
                    self.s.save();
                }
            }
            Hit::Quit => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            Hit::Volume | Hit::Seek | Hit::None => {}
        }
        self.redraw();
    }

    fn option(&self, o: usize) -> (&'static str, bool) {
        let s = &self.s;
        match o {
            0 => ("Üzerine gelince aç", s.expand_on_hover),
            1 => ("Sade açılır menü", s.minimal_hover),
            2 => ("Kendiliğinden gizle", s.auto_hide),
            3 => ("Tam ekranda gizle", s.hide_in_fullscreen),
            4 => ("Müzik etkinliği", s.media_activity),
            5 => ("Ses göstergesi", s.volume_hud),
            6 => ("Pano geçmişi", s.clipboard_history),
            8 => ("Taşınabilir", s.movable),
            _ => ("Windows ile başlat", self.autostart),
        }
    }

    fn toggle_option(&mut self, o: usize) {
        let s = &mut self.s;
        match o {
            0 => s.expand_on_hover = !s.expand_on_hover,
            1 => s.minimal_hover = !s.minimal_hover,
            2 => s.auto_hide = !s.auto_hide,
            3 => s.hide_in_fullscreen = !s.hide_in_fullscreen,
            4 => s.media_activity = !s.media_activity,
            5 => {
                s.volume_hud = !s.volume_hud;
                if !s.volume_hud {
                    self.hud_until = None;
                }
            }
            6 => {
                s.clipboard_history = !s.clipboard_history;
                self.clip.enabled = s.clipboard_history;
            }
            8 => {
                s.movable = !s.movable;
                self.hidden_up = false;
                self.hide.set(0.0);
            }
            _ => {
                let on = !self.autostart;
                installer::set_autostart(on, &exe_path());
                self.autostart = installer::autostart();
            }
        }
        self.s.save();
    }

    // ------------------------------------------------------------ cizim

    pub fn render(&mut self) {
        let now = Instant::now();
        if let Some((_, a)) = &self.prev {
            if a.done() {
                self.prev = None;
            }
        }
        let k = self.k();
        let w = self.w.at(now);
        let h = self.h.at(now);
        let rad = self.rad.at(now);
        let top = self.top_gap();
        let hide = self.hide.at(now);
        let (cx, anchor_top) = self.anchor();

        // pencere = ada (+ ustteki bosluk); gizliyken gorunen kisim kadar
        let total_h = (top + h + hide + 2.0).max(0.0);
        // centikte omuzlar adanin iki yanina tasar: pencere o kadar genis
        let margin = if self.notch() { 2.0 + FLARE } else { 2.0 };
        let win_w = ((w + margin * 2.0) * k).ceil() as i32;
        let win_h = (total_h * k).ceil().max(1.0) as i32;
        let x = (cx - win_w as f32 / 2.0).round() as i32;
        let y = anchor_top.round() as i32;
        self.origin = (margin, top + hide);

        if self.g.begin(win_w, win_h).is_err() {
            return;
        }
        self.hits.clear();
        let full_hidden = total_h <= 2.5;
        if !full_hidden {
            self.g.translate(margin, top + hide);
            // hap gorunumunde ust bosluk da tiklanabilir (neredeyse saydam)
            if top > 0.0 && hide > -0.5 {
                self.g.fill(R::new(0.0, -top, w, top + 1.0), 0.0, C(0.0, 0.0, 0.0, 1.0 / 255.0));
            }
            let shape = if self.notch() { self.g.notch_shape(R::new(0.0, 0.0, w, h), rad, FLARE) } else { self.g.shape(R::new(0.0, 0.0, w, h), rad, rad) };
            if let Some(shape) = shape {
                self.g.fill_geo(&shape, BLACK);
                self.g.push(Some(&shape), 1.0);
                if let Some((p, a)) = self.prev {
                    let op = a.at(now);
                    if op > 0.01 {
                        self.draw_panel(p, w, h, op, false);
                    }
                }
                let op = self.fade_in.at(now);
                self.draw_panel(self.panel, w, h, op, true);
                self.g.pop();
            }
        }
        self.g.present(self.hwnd, x, y, win_w, win_h);
        self.schedule();
    }

    fn draw_panel(&mut self, p: Panel, w: f32, h: f32, op: f32, live: bool) {
        if op <= 0.005 && !live {
            return;
        }
        // eski paneller tiklanamaz: kayitlari sonradan at
        let mark = self.hits.len();
        self.g.push(None, op.clamp(0.0, 1.0));
        match p {
            Panel::Idle => {}
            Panel::Media => self.draw_compact_media(R::new(0.0, 0.0, w, h)),
            Panel::Hud => self.draw_hud(R::new(0.0, 0.0, w, h)),
            Panel::Timer => self.draw_compact_timer(R::new(0.0, 0.0, w, h)),
            Panel::Alert => self.draw_alert(R::new(0.0, 0.0, w, h)),
            Panel::Mini => self.draw_mini(R::new((w - MINI_W) / 2.0, 0.0, MINI_W, MINI_H)),
            Panel::Expanded => {
                let eh = self.expanded_height();
                self.draw_expanded(R::new((w - EXP_W) / 2.0, 0.0, EXP_W, eh));
            }
        }
        self.g.pop();
        if !live {
            self.hits.truncate(mark);
        }
    }

    fn bg(&self, hit: Hit) -> C {
        if self.down == hit && self.hover == hit {
            PRESS
        } else if self.hover == hit {
            HOVER
        } else {
            C(0.0, 0.0, 0.0, 0.0)
        }
    }

    fn btn(&mut self, r: R, hit: Hit, glyph: u32, size: f32, color: C, enabled: bool) {
        if enabled {
            let b = self.bg(hit);
            self.g.fill(r, 8.0, b);
            self.hits.push((r, hit));
        }
        self.g.glyph(glyph, r, size, if enabled { color } else { color.a(0.35) });
    }

    fn small_btn(&mut self, r: R, hit: Hit, text: &str) {
        let c = if self.hover == hit { C::hex(0x2C2C2E) } else { CARD };
        self.g.fill(r, 10.0, c);
        self.g.stroke(r.inset(0.5, 0.5, 0.5, 0.5), 10.0, CARD_LINE, 1.0, false);
        self.g.text(text, r, T::ui(12.0, WHITE).center());
        self.hits.push((r, hit));
    }

    fn bars(&mut self, right: f32, cy: f32, bar_h: f32) -> f32 {
        let bw = (bar_h / 5.5).max(2.5);
        let gap = 2.0;
        let n = 4;
        let total = n as f32 * bw + (n - 1) as f32 * gap;
        let t = self.started.elapsed().as_secs_f32();
        let speeds = [7.3f32, 9.1, 6.4, 8.2];
        let phases = [0.0f32, 1.7, 3.1, 4.6];
        for i in 0..n {
            let s = if self.m.playing { 0.3 + 0.7 * (0.5 + 0.5 * (t * speeds[i] + phases[i]).sin()) } else { 0.3 };
            let bh = (bar_h * s).max(bw);
            let x = right - total + i as f32 * (bw + gap);
            self.g.fill(R::new(x, cy - bh / 2.0, bw, bh), bw / 2.0, self.accent);
        }
        total
    }

    fn art_box(&mut self, r: R, radius: f32, glyph_size: f32) {
        if let Some(img) = self.art.as_mut() {
            self.g.image(img, r, radius, 1.0);
        } else {
            self.g.fill(r, radius, C::hex(0x2C2C2E));
            self.g.glyph(0xE8D6, r, glyph_size, SECONDARY);
        }
    }

    fn draw_compact_media(&mut self, r: R) {
        self.art_box(R::new(r.x + 6.0, r.cy() - 11.0, 22.0, 22.0), 6.0, 11.0);
        if let Some(t) = &self.timer {
            let s = Self::fmt_timer(t.left());
            self.g.text(&s, r.inset(0.0, 0.0, 14.0, 0.0), T::ui(13.0, ORANGE).bold().right());
        } else {
            self.bars(r.r() - 14.0, r.cy(), 14.0);
        }
    }

    fn draw_hud(&mut self, r: R) {
        let v = self.vol.shown();
        let inner = r.inset(14.0, 0.0, 14.0, 0.0);
        self.g.glyph(self.vol.glyph(), R::new(inner.x, inner.y, 24.0, inner.h), 14.0, WHITE);
        let bar = R::new(inner.x + 28.0, inner.cy() - 2.5, inner.w - 28.0 - 42.0, 5.0);
        self.g.fill(bar, 2.5, TRACK);
        self.g.fill(R::new(bar.x, bar.y, bar.w * v, bar.h), 2.5, WHITE);
        let txt = format!("{}", (v * 100.0).round() as i32);
        self.g.text(&txt, R::new(inner.r() - 34.0, inner.y, 34.0, inner.h), T::ui(12.0, WHITE).bold().right());
    }

    fn draw_compact_timer(&mut self, r: R) {
        let Some(t) = &self.timer else { return };
        let s = Self::fmt_timer(t.left());
        self.g.glyph(0xE916, R::new(r.x + 12.0, r.y, 18.0, r.h), 14.0, ORANGE);
        self.g.text(&s, r.inset(0.0, 0.0, 14.0, 0.0), T::ui(13.0, ORANGE).bold().right());
    }

    fn draw_alert(&mut self, r: R) {
        let t = self.alert.map(|a| a.elapsed().as_secs_f32()).unwrap_or(0.0);
        let pulse = 0.625 + 0.375 * (t * std::f32::consts::TAU).cos();
        self.g.glyph(0xE916, R::new(r.x + 12.0, r.y, 18.0, r.h), 15.0, ORANGE.a(pulse));
        self.g.text("Süre doldu", r, T::ui(13.0, ORANGE).bold().center());
        self.g.glyph(0xE711, R::new(r.r() - 28.0, r.y, 18.0, r.h), 11.0, SECONDARY);
    }

    fn draw_mini(&mut self, o: R) {
        self.art_box(R::new(o.x + 14.0, o.y + 14.0, 32.0, 32.0), 8.0, 14.0);
        let has = self.m.has_session && !self.m.title.is_empty();
        let title = if has { self.m.title.clone() } else { "Çalmıyor".into() };
        let artist = if has { self.m.artist.clone() } else { String::new() };
        let tx = R::new(o.x + 54.0, o.y + 12.0, o.w - 54.0 - 40.0, 18.0);
        self.g.text(&title, tx, T::ui(12.5, WHITE).bold());
        self.g.text(&artist, tx.off(0.0, 17.0), T::ui(11.0, SECONDARY));
        if let Some(t) = &self.timer {
            let s = Self::fmt_timer(t.left());
            self.g.text(&s, R::new(o.r() - 70.0, o.y + 20.0, 54.0, 20.0), T::ui(12.0, ORANGE).bold().right());
        } else {
            self.bars(o.r() - 16.0, o.y + 30.0, 13.0);
        }
        // alt satir: onceki/oynat/sonraki, sessiz, ses cubugu
        let row = R::new(o.x + 8.0, o.y + 46.0, o.w - 24.0, 32.0);
        let on = self.m.has_session;
        let (np, nn) = (on && self.m.can_prev, on && self.m.can_next);
        self.btn(R::new(row.x, row.y + 1.0, 34.0, 30.0), Hit::Prev, 0xE892, 13.0, WHITE, np);
        let play = if self.m.playing { 0xF8AE } else { 0xF5B0 };
        self.btn(R::new(row.x + 34.0, row.y + 1.0, 34.0, 30.0), Hit::Play, play, 16.0, WHITE, on);
        self.btn(R::new(row.x + 68.0, row.y + 1.0, 34.0, 30.0), Hit::Next, 0xE893, 13.0, WHITE, nn);
        let mx = row.x + 102.0 + 12.0;
        self.btn(R::new(mx, row.y + 3.0, 26.0, 26.0), Hit::Mute, self.vol.glyph(), 12.0, WHITE, true);
        let sl = R::new(mx + 30.0, row.y, row.r() - mx - 30.0, row.h);
        self.slider(sl);
    }

    fn slider(&mut self, r: R) {
        self.vol_rect = r;
        let v = self.vol.shown();
        let active = self.hover == Hit::Volume || self.dragging_vol;
        let th = if active { 6.0 } else { 4.0 };
        let bar = R::new(r.x, r.cy() - th / 2.0, r.w, th);
        self.g.fill(bar, th / 2.0, TRACK);
        self.g.fill(R::new(bar.x, bar.y, (bar.w * v).max(th), th), th / 2.0, self.accent);
        self.hits.push((r, Hit::Volume));
    }

    fn draw_expanded(&mut self, o: R) {
        self.draw_tab_bar(o);
        let body = R::new(o.x, o.y + 40.0, o.w, o.h - 40.0);
        match self.tab {
            Tab::Home => self.draw_home(body),
            Tab::Timer => self.draw_timer(body),
            Tab::Clip => self.draw_clip(body),
            Tab::Shelf => self.draw_shelf(body),
            Tab::Stats => self.draw_stats(body),
            Tab::Settings => self.draw_settings(body),
        }
    }

    fn draw_tab_bar(&mut self, o: R) {
        let bar = R::new(o.x + 14.0, o.y + 8.0, o.w - 28.0, 26.0);
        let mut x = bar.x;
        for t in self.visible_tabs() {
            let r = R::new(x, bar.y, 32.0, 26.0);
            self.tab_btn(r, t);
            x += 36.0;
        }
        self.tab_btn(R::new(bar.r() - 32.0, bar.y, 32.0, 26.0), Tab::Settings);
        let (text, color) = match &self.flash {
            Some((s, _)) => (s.clone(), C::hex(0x90EE90)),
            None => (self.tab.title().to_string(), SECONDARY),
        };
        self.g.text(&text, R::new(bar.x + 60.0, bar.y, bar.w - 60.0, bar.h), T::ui(12.0, color).center());
        let show_clear = (self.tab == Tab::Clip && !self.clip.items.is_empty()) || (self.tab == Tab::Shelf && !self.s.shelf.is_empty());
        if show_clear {
            self.btn(R::new(bar.r() - 32.0 - 38.0, bar.y, 30.0, 26.0), Hit::Clear, 0xE74D, 13.0, C::hexa(0xFFFFFF, 0.9), true);
        }
    }

    fn tab_btn(&mut self, r: R, t: Tab) {
        let checked = self.tab == t;
        let hit = Hit::Tab(t);
        let bg = if checked {
            C(1.0, 1.0, 1.0, 0.2)
        } else if self.hover == hit {
            C(1.0, 1.0, 1.0, 0.1)
        } else {
            C(0.0, 0.0, 0.0, 0.0)
        };
        self.g.fill(r, 7.0, bg);
        let fg = if checked {
            WHITE
        } else if self.hover == hit {
            C(1.0, 1.0, 1.0, 0.87)
        } else {
            C(1.0, 1.0, 1.0, 0.6)
        };
        self.g.glyph(t.glyph(), r, 14.0, fg);
        self.hits.push((r, hit));
    }

    fn draw_home(&mut self, b: R) {
        let c = b.inset(18.0, 4.0, 18.0, 10.0);
        // satir 1: kapak, baslik, sanatci, cubuklar
        self.art_box(R::new(c.x, c.y + 1.0, 58.0, 58.0), 12.0, 24.0);
        let has = self.m.has_session && !self.m.title.is_empty();
        let title = if has { self.m.title.clone() } else { "Çalmıyor".into() };
        let artist = if has { self.m.artist.clone() } else { String::new() };
        let tx = R::new(c.x + 72.0, c.y + 10.0, c.w - 72.0 - 40.0, 20.0);
        self.g.text(&title, tx, T::ui(15.0, WHITE).bold());
        self.g.text(&artist, tx.off(0.0, 21.0), T::ui(13.0, SECONDARY));
        self.bars(c.r(), c.y + 30.0, 18.0);

        // satir 2: ilerleme
        let row = R::new(c.x, c.y + 60.0, c.w, 30.0);
        let (pos, dur) = (self.m.current_secs(), self.m.duration_secs());
        let (el, rem, f) = if self.m.has_session && dur > 0.0 {
            (fmt_secs(pos), format!("-{}", fmt_secs(dur - pos)), (pos / dur) as f32)
        } else {
            ("0:00".into(), "-0:00".into(), 0.0)
        };
        self.g.text(&el, R::new(row.x, row.y, 40.0, row.h), T::ui(11.0, SECONDARY));
        self.g.text(&rem, R::new(row.r() - 44.0, row.y, 44.0, row.h), T::ui(11.0, SECONDARY).right());
        let seek = R::new(row.x + 44.0, row.cy() - 8.0, row.w - 44.0 - 48.0, 16.0);
        self.seek_rect = seek;
        let th = if self.hover == Hit::Seek && self.m.can_seek { 6.0 } else { 4.0 };
        let track = R::new(seek.x, seek.cy() - th / 2.0, seek.w, th);
        self.g.fill(track, th / 2.0, TRACK);
        if f > 0.0 {
            self.g.fill(R::new(track.x, track.y, (track.w * f.clamp(0.0, 1.0)).max(th), th), th / 2.0, self.accent);
        }
        if self.m.can_seek {
            self.hits.push((seek, Hit::Seek));
        }

        // satir 3: dugmeler
        let row = R::new(c.x, c.y + 90.0, c.w, c.h - 90.0 - 28.0);
        let on = self.m.has_session;
        let sh_color = if self.m.shuffle { self.accent } else { C::hexa(0xFFFFFF, 0.9) };
        self.btn(R::new(row.x, row.cy() - 15.0, 34.0, 30.0), Hit::Shuffle, 0xE8B1, 14.0, sh_color, on && self.m.can_shuffle);
        let mid = row.cx();
        self.btn(R::new(mid - 27.0 - 10.0 - 46.0, row.cy() - 19.0, 46.0, 38.0), Hit::Prev, 0xE892, 18.0, WHITE, on && self.m.can_prev);
        let play = if self.m.playing { 0xF8AE } else { 0xF5B0 };
        self.btn(R::new(mid - 27.0, row.cy() - 21.0, 54.0, 42.0), Hit::Play, play, 22.0, WHITE, on);
        self.btn(R::new(mid + 27.0 + 10.0, row.cy() - 19.0, 46.0, 38.0), Hit::Next, 0xE893, 18.0, WHITE, on && self.m.can_next);
        self.btn(R::new(row.r() - 34.0, row.cy() - 15.0, 34.0, 30.0), Hit::Output, 0xE7F4, 14.0, C::hexa(0xFFFFFF, 0.9), true);

        // satir 4: ses (ortali: sessiz + cubuk + yuzde)
        let row = R::new(c.x, c.b() - 28.0, c.w, 28.0);
        let group = 28.0 + 4.0 + 150.0 + 6.0 + 34.0;
        let gx = row.cx() - group / 2.0;
        self.btn(R::new(gx, row.cy() - 13.0, 28.0, 26.0), Hit::Mute, self.vol.glyph(), 12.0, WHITE, true);
        self.slider(R::new(gx + 32.0, row.y, 150.0, row.h));
        let pct = format!("{}%", (self.vol.shown() * 100.0).round() as i32);
        self.g.text(&pct, R::new(gx + 32.0 + 150.0 + 6.0, row.y, 40.0, row.h), T::ui(11.0, SECONDARY));
    }

    fn draw_timer(&mut self, b: R) {
        if let Some(t) = &self.timer {
            let left = t.left();
            let total = t.total.as_secs_f32().max(0.001);
            let paused = t.paused.is_some();
            let c = b.inset(22.0, 0.0, 22.0, 14.0);
            let s = Self::fmt_timer(left);
            self.g.text(&s, R::new(c.x, c.y, c.w, c.h - 48.0), T::ui(46.0, ORANGE).light().center());
            let bar = R::new(c.x, c.b() - 40.0, c.w, 4.0);
            self.g.fill(bar, 2.0, TRACK);
            let f = (1.0 - left.as_secs_f32() / total).clamp(0.0, 1.0);
            self.g.fill(R::new(bar.x, bar.y, bar.w * f, 4.0), 2.0, ORANGE);
            let labels = [("+1 dk", Hit::TimerAdd), (if paused { "Devam" } else { "Duraklat" }, Hit::TimerPause), ("İptal", Hit::TimerCancel)];
            let widths: Vec<f32> = labels.iter().map(|(l, _)| self.g.measure(l, T::ui(12.0, WHITE)) + 22.0).collect();
            let total_w: f32 = widths.iter().sum::<f32>() + 16.0;
            let mut x = c.cx() - total_w / 2.0;
            for ((l, h), w) in labels.iter().zip(widths) {
                self.small_btn(R::new(x, c.b() - 26.0, w, 24.0), *h, l);
                x += w + 8.0;
            }
        } else {
            let c = b.inset(14.0, 2.0, 14.0, 14.0);
            let presets = [1u32, 3, 5, 10, 15, 30];
            let cw = c.w / 3.0;
            let ch = c.h / 2.0;
            for (i, m) in presets.iter().enumerate() {
                let r = R::new(c.x + (i % 3) as f32 * cw, c.y + (i / 3) as f32 * ch, cw, ch).inset(4.0, 4.0, 4.0, 4.0);
                let hit = Hit::Preset(*m);
                let bgc = if self.down == hit && self.hover == hit {
                    C::hex(0x3A3A3C)
                } else if self.hover == hit {
                    C::hex(0x2C2C2E)
                } else {
                    CARD
                };
                self.g.fill(r, 10.0, bgc);
                self.g.stroke(r.inset(0.5, 0.5, 0.5, 0.5), 10.0, CARD_LINE, 1.0, false);
                self.g.text(&format!("{m} dk"), r, T::ui(13.0, WHITE).bold().center());
                self.hits.push((r, hit));
            }
        }
    }

    fn empty_note(&mut self, r: R, glyph: u32, text: &str) {
        self.g.glyph(glyph, R::new(r.x, r.cy() - 26.0, r.w, 30.0), 24.0, SECONDARY);
        self.g.text(text, R::new(r.x, r.cy() + 8.0, r.w, 20.0), T::ui(12.0, SECONDARY).center());
    }

    fn scrollbar(&mut self, view: R, scroll: f32, content: f32) {
        if content <= view.h {
            return;
        }
        let th = (view.h * view.h / content).max(20.0);
        let y = view.y + (view.h - th) * (scroll / (content - view.h));
        self.g.fill(R::new(view.r() - 4.0, y, 4.0, th), 2.0, C(1.0, 1.0, 1.0, 0.33));
    }

    fn draw_clip(&mut self, b: R) {
        let view = b.inset(14.0, 0.0, 8.0, 12.0);
        if self.clip.items.is_empty() {
            self.empty_note(view, 0xE77F, "Kopyaladıkların burada görünür");
            return;
        }
        let row_h = 30.0;
        let step = 34.0;
        let content = self.clip.items.len() as f32 * step - 4.0;
        self.clip_max = (content - view.h).max(0.0);
        self.clip_scroll = self.clip_scroll.clamp(0.0, self.clip_max);
        self.g.clip(view);
        let list = view.inset(0.0, 0.0, 10.0, 0.0);
        let n = self.clip.items.len();
        for i in 0..n {
            let r = R::new(list.x, list.y + i as f32 * step - self.clip_scroll, list.w, row_h);
            if r.b() < view.y || r.y > view.b() {
                continue;
            }
            let hovered = matches!(self.hover, Hit::ClipRow(j) | Hit::ClipDel(j) if j == i);
            self.g.fill(r, 8.0, if hovered { C::hex(0x2C2C2E) } else { CARD });
            let item = &self.clip.items[i];
            let glyph = if item.is_files() { 0xE8A5 } else { 0xE8C8 };
            let label = item.label();
            let clock = item.clock();
            self.g.glyph(glyph, R::new(r.x + 8.0, r.y, 16.0, r.h), 12.0, SECONDARY);
            let vis = r.inset(0.0, 0.0, 0.0, 0.0);
            let clipped_vis = R::new(vis.x, vis.y.max(view.y), vis.w, (vis.b().min(view.b()) - vis.y.max(view.y)).max(0.0));
            self.hits.push((clipped_vis, Hit::ClipRow(i)));
            self.g.text(&label, R::new(r.x + 32.0, r.y, r.w - 32.0 - 72.0, r.h), T::ui(12.5, WHITE));
            self.g.text(&clock, R::new(r.r() - 70.0, r.y, 40.0, r.h), T::ui(11.0, SECONDARY).right());
            if hovered {
                let d = R::new(r.r() - 26.0, r.cy() - 11.0, 22.0, 22.0);
                self.btn(d, Hit::ClipDel(i), 0xE711, 9.0, WHITE, true);
            }
        }
        self.g.unclip();
        self.scrollbar(view, self.clip_scroll, content);
    }

    fn icon_for(&mut self, path: &str) -> bool {
        if !self.icons.contains_key(path) {
            let img = shell_icon(&self.g, path);
            self.icons.insert(path.to_string(), img);
        }
        self.icons.get(path).is_some_and(|i| i.is_some())
    }

    fn draw_shelf(&mut self, b: R) {
        let frame = b.inset(14.0, 0.0, 14.0, 12.0);
        let stroke = if self.drop_inside { BLUE } else { C::hex(0x48484A) };
        self.g.stroke(frame.inset(0.75, 0.75, 0.75, 0.75), 12.0, stroke, 1.5, true);
        if self.s.shelf.is_empty() {
            self.empty_note(frame, 0xE7B8, "Dosyaları buraya sürükle");
            return;
        }
        let view = frame.inset(6.0, 6.0, 6.0, 6.0);
        let tile_w = 82.0;
        let tile_h = 80.0;
        let cols = ((view.w - 8.0) / tile_w).floor().max(1.0) as usize;
        let n = self.s.shelf.len();
        let rows = n.div_ceil(cols);
        let content = rows as f32 * tile_h;
        self.shelf_max = (content - view.h).max(0.0);
        self.shelf_scroll = self.shelf_scroll.clamp(0.0, self.shelf_max);
        self.g.clip(view);
        for i in 0..n {
            let path = self.s.shelf[i].clone();
            let r = R::new(view.x + (i % cols) as f32 * tile_w, view.y + (i / cols) as f32 * tile_h - self.shelf_scroll, tile_w - 2.0, tile_h - 2.0);
            if r.b() < view.y || r.y > view.b() {
                continue;
            }
            let hovered = matches!(self.hover, Hit::ShelfTile(j) | Hit::ShelfDel(j) if j == i);
            if hovered {
                self.g.fill(r, 8.0, C(1.0, 1.0, 1.0, 0.1));
            }
            let icon_r = R::new(r.cx() - 17.0, r.y + 6.0, 34.0, 34.0);
            if self.icon_for(&path) {
                if let Some(Some(img)) = self.icons.get_mut(&path) {
                    self.g.image(img, icon_r, 0.0, 1.0);
                }
            } else {
                self.g.glyph(0xE8A5, icon_r, 26.0, SECONDARY);
            }
            self.g.text(&file_name(&path), R::new(r.x + 4.0, r.y + 44.0, r.w - 8.0, 30.0), T::ui(11.0, WHITE).center().wrap());
            let vis = R::new(r.x, r.y.max(view.y), r.w, (r.b().min(view.b()) - r.y.max(view.y)).max(0.0));
            self.hits.push((vis, Hit::ShelfTile(i)));
            if hovered {
                self.btn(R::new(r.r() - 20.0, r.y + 2.0, 18.0, 18.0), Hit::ShelfDel(i), 0xE711, 8.0, WHITE, true);
            }
        }
        self.g.unclip();
        self.scrollbar(view, self.shelf_scroll, content);
    }

    fn draw_stats(&mut self, b: R) {
        let c = b.inset(12.0, 0.0, 12.0, 12.0);
        let cw = c.w / 3.0;
        let cards: [(&str, String, Option<String>, C, Vec<f64>, f64); 3] = [
            ("İşlemci", format!("{:.0}%", self.stats.cpu * 100.0), None, GREEN, self.stats.cpu_hist.iter().copied().collect(), 1.0),
            ("Bellek", format!("{:.0}%", self.stats.mem * 100.0), None, BLUE, self.stats.mem_hist.iter().copied().collect(), 1.0),
            (
                "Ağ",
                format!("↓ {}", stats::rate(self.stats.down)),
                Some(format!("↑ {}", stats::rate(self.stats.up))),
                PURPLE,
                self.stats.net_hist.iter().copied().collect(),
                self.stats.net_hist.iter().copied().fold(50.0 * 1024.0, f64::max),
            ),
        ];
        for (i, (label, value, sub, color, data, max)) in cards.into_iter().enumerate() {
            let r = R::new(c.x + i as f32 * cw, c.y, cw, c.h).inset(4.0, 0.0, 4.0, 0.0);
            self.g.fill(r, 12.0, CARD);
            self.g.stroke(r.inset(0.5, 0.5, 0.5, 0.5), 12.0, CARD_LINE, 1.0, false);
            let inner = r.inset(12.0, 10.0, 12.0, 8.0);
            self.g.text(label, R::new(inner.x, inner.y, inner.w, 16.0), T::ui(12.0, SECONDARY));
            let gh = if sub.is_some() {
                self.g.text(&value, R::new(inner.x, inner.y + 20.0, inner.w, 18.0), T::ui(13.0, WHITE).bold());
                self.g.text(sub.as_deref().unwrap_or(""), R::new(inner.x, inner.y + 38.0, inner.w, 16.0), T::ui(12.0, SECONDARY));
                34.0
            } else {
                self.g.text(&value, R::new(inner.x, inner.y + 16.0, inner.w, 30.0), T::ui(22.0, WHITE).bold());
                44.0
            };
            let gr = R::new(inner.x, inner.b() - gh, inner.w, gh);
            if data.len() >= 2 && max > 0.0 {
                let step = gr.w / (stats::HISTORY as f32 - 1.0);
                let x0 = gr.r() - step * (data.len() as f32 - 1.0);
                let pts: Vec<(f32, f32)> =
                    data.iter().enumerate().map(|(j, v)| (x0 + j as f32 * step, gr.b() - 2.0 - (gr.h - 4.0) * (v / max).clamp(0.0, 1.0) as f32)).collect();
                self.g.clip(gr);
                self.g.polyline(&pts, color, 1.6);
                self.g.unclip();
            }
        }
    }

    fn toggle_switch(&mut self, r: R, on: bool) {
        let track = R::new(r.r() - 32.0, r.cy() - 9.5, 32.0, 19.0);
        self.g.fill(track, 9.5, if on { GREEN } else { TRACK });
        let kx = if on { track.r() - 2.0 - 7.5 } else { track.x + 2.0 + 7.5 };
        self.g.circle(kx, track.cy(), 7.5, WHITE);
    }

    fn draw_settings(&mut self, b: R) {
        let c = b.inset(20.0, 0.0, 20.0, 12.0);
        let mut y = c.y;
        // gorunum
        self.g.text("Görünüm", R::new(c.x, y, 200.0, 26.0), T::ui(12.5, C::hexa(0xFFFFFF, 0.9)));
        let seg_w = [self.g.measure("Hap", T::ui(12.0, WHITE)) + 24.0, self.g.measure("Çentik", T::ui(12.0, WHITE)) + 24.0];
        let seg = R::new(c.r() - seg_w[0] - seg_w[1] - 4.0, y + 1.0, seg_w[0] + seg_w[1] + 4.0, 24.0);
        self.g.fill(seg, 8.0, C::hex(0x2C2C2E));
        let notch = self.s.is_notch();
        let a = R::new(seg.x + 2.0, seg.y + 2.0, seg_w[0], 20.0);
        let bb = R::new(a.r(), seg.y + 2.0, seg_w[1], 20.0);
        if !notch {
            self.g.fill(a, 6.0, C::hex(0x48484A));
        }
        if notch {
            self.g.fill(bb, 6.0, C::hex(0x48484A));
        }
        self.g.text("Hap", a, T::ui(12.0, if notch { C::hexa(0xFFFFFF, 0.7) } else { WHITE }).center());
        self.g.text("Çentik", bb, T::ui(12.0, if notch { WHITE } else { C::hexa(0xFFFFFF, 0.7) }).center());
        self.hits.push((a, Hit::Style(false)));
        self.hits.push((bb, Hit::Style(true)));
        y += 26.0 + 8.0;
        // anahtarlar: 2 sutun
        let colw = (c.w - 14.0) / 2.0;
        for o in 0..9 {
            let (label, on) = self.option(o);
            let r = R::new(c.x + (o % 2) as f32 * (colw + 14.0), y + (o / 2) as f32 * 26.0, colw, 26.0);
            let hovered = self.hover == Hit::Opt(o);
            self.g.text(label, r.inset(0.0, 0.0, 40.0, 0.0), T::ui(12.5, if hovered { WHITE } else { C::hexa(0xFFFFFF, 0.9) }));
            self.toggle_switch(r, on);
            self.hits.push((r, Hit::Opt(o)));
        }
        y += 5.0 * 26.0 + 12.0;
        // sekmeler
        self.g.text("Sekmeler", R::new(c.x, y, 120.0, 20.0), T::ui(12.5, C::hexa(0xFFFFFF, 0.9)));
        self.g.text("simge: göster/gizle · oklar: sıra", R::new(c.x, y, c.w, 20.0), T::ui(11.0, SECONDARY).right());
        y += 26.0;
        let n = self.s.tab_order.len();
        let cell = c.w / n as f32;
        for i in 0..n {
            let id = self.s.tab_order[i].clone();
            let t = Tab::from_id(&id);
            let hidden = self.s.hidden_tabs.contains(&id);
            let r = R::new(c.x + i as f32 * cell + 2.0, y, cell - 4.0, 44.0);
            self.g.fill(r, 9.0, CARD);
            let l = R::new(r.x + 1.0, r.y + 4.0, 16.0, 36.0);
            let rr = R::new(r.r() - 17.0, r.y + 4.0, 16.0, 36.0);
            self.btn(l, Hit::TabLeft(i), 0xE76B, 8.0, WHITE, i > 0);
            self.btn(rr, Hit::TabRight(i), 0xE76C, 8.0, WHITE, i + 1 < n);
            let mid = R::new(l.r(), r.y + 2.0, rr.x - l.r(), 40.0);
            let bgc = self.bg(Hit::TabToggle(i));
            self.g.fill(mid, 8.0, bgc);
            let op = if hidden { 0.35 } else { 1.0 };
            self.g.glyph(t.glyph(), R::new(mid.x, mid.y + 3.0, mid.w, 20.0), 14.0, WHITE.a(op));
            self.g.text(t.short(), R::new(mid.x, mid.y + 21.0, mid.w, 16.0), T::ui(10.0, WHITE.a(op)).center().strike(hidden));
            self.hits.push((mid, Hit::TabToggle(i)));
        }
        y += 44.0 + 12.0;
        let ver = format!("Dinamik Ada {}", env!("CARGO_PKG_VERSION"));
        self.g.text(&ver, R::new(c.x, y, 200.0, 24.0), T::ui(11.0, SECONDARY));
        if self.s.movable {
            self.g.text("boş yerden sürükle: taşı · çift tık: yerine dön", R::new(c.x + 110.0, y, c.w - 110.0 - 60.0, 24.0), T::ui(10.0, SECONDARY).center());
        }
        let qw = self.g.measure("Çık", T::ui(12.0, WHITE)) + 22.0;
        self.small_btn(R::new(c.r() - qw, y, qw, 24.0), Hit::Quit, "Çık");
    }
}

fn fmt_secs(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Dosyanin kabuk simgesi (48 piksel).
fn shell_icon(g: &Gfx, path: &str) -> Option<Img> {
    unsafe {
        let w = wide(path);
        let mut info = SHFILEINFOW::default();
        let r = SHGetFileInfoW(PCWSTR(w.as_ptr()), Default::default(), Some(&mut info), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX);
        if r == 0 {
            return None;
        }
        let list: IImageList = SHGetImageList(SHIL_EXTRALARGE as i32).ok()?;
        let icon = list.GetIcon(info.iIcon, 1 /* ILD_TRANSPARENT */).ok()?;
        let img = g.from_hicon(icon);
        let _ = DestroyIcon(icon);
        img
    }
}

/// On plandaki pencere ana ekrani tamamen kapliyor mu (oyun, F11 tarayici, tam ekran video)?
fn is_fullscreen(me: HWND) -> bool {
    unsafe {
        if let Ok(st) = SHQueryUserNotificationState() {
            if st == QUNS_BUSY || st == QUNS_RUNNING_D3D_FULL_SCREEN || st == QUNS_PRESENTATION_MODE {
                return true;
            }
        }
        let fg = GetForegroundWindow();
        if fg.is_invalid() || fg == me || fg == GetShellWindow() {
            return false;
        }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(fg, &mut cls) as usize;
        let c = String::from_utf16_lossy(&cls[..n]);
        if matches!(c.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return false;
        }
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() || mi.dwFlags & MONITORINFOF_PRIMARY == 0 {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() {
            return false;
        }
        let m = mi.rcMonitor;
        if !(r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom) {
            return false;
        }
        // gorev cubugu otomatik gizliyken ekrani kaplayan normal "buyutulmus" pencereler tam ekran sayilmaz
        let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
        if IsZoomed(fg).as_bool() && style & WS_CAPTION.0 == WS_CAPTION.0 {
            return false;
        }
        true
    }
}
