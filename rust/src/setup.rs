//! Kurulum penceresi: koyu, yuvarlak koseli, surukelenebilir. Kur / Guncelle / Kaldir / Vazgec.

use crate::gfx::*;
use crate::installer;
use std::cell::RefCell;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const W: f32 = 440.0;
const H: f32 = 330.0;
const WM_DONE: u32 = WM_APP + 30;

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    None,
    Close,
    Auto,
    Desktop,
    Install,
    Uninstall,
    Cancel,
}

struct Setup {
    hwnd: HWND,
    g: Gfx,
    installed: bool,
    auto: bool,
    desktop: bool,
    busy: bool,
    done: bool,
    status: Option<String>,
    hits: Vec<(R, Hit)>,
    hover: Hit,
    down: Hit,
    started: Instant,
}

thread_local! {
    static SETUP: RefCell<Option<Setup>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Setup) -> T) -> Option<T> {
    SETUP.with(|c| match c.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None,
    })
}

pub fn run() {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("DinamikAdaSetup");
        let icon = LoadIconW(Some(inst.into()), PCWSTR(1 as _)).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: inst.into(),
            hIcon: icon,
            hIconSm: icon,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_APPWINDOW,
            class,
            w!("Dinamik Ada Kurulum"),
            WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(inst.into()),
            None,
        ) else {
            return;
        };
        let installed = installer::is_installed();
        let mut g = Gfx::new().expect("Direct2D");
        g.dpi = window_dpi(hwnd);
        let k = g.dpi / 96.0;
        // ekranin ortasina
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let (pw, ph) = ((W * k) as i32, (H * k) as i32);
        let _ = SetWindowPos(hwnd, None, (sw - pw) / 2, (sh - ph) / 2, pw, ph, SWP_NOZORDER);
        let s = Setup {
            hwnd,
            g,
            installed,
            auto: if installed { installer::autostart() } else { true },
            desktop: installed && installer::has_desktop_shortcut(),
            busy: false,
            done: false,
            status: None,
            hits: vec![],
            hover: Hit::None,
            down: Hit::None,
            started: Instant::now(),
        };
        SETUP.with(|c| *c.borrow_mut() = Some(s));
        with(|s| s.render());
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        SetTimer(Some(hwnd), 1, 33, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_DESTROY => {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let h = with(|s| s.press(lp));
            if h == Some(Hit::None) {
                // bos yerden tutup surukle
                let _ = ReleaseCapture();
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let h = with(|s| s.release(lp)).flatten();
            match h {
                Some(Hit::Uninstall) => uninstall(hwnd),
                Some(Hit::Close) | Some(Hit::Cancel) => {
                    let _ = DestroyWindow(hwnd);
                }
                _ => {}
            }
            return LRESULT(0);
        }
        _ => {}
    }
    if let Some(Some(r)) = with(|s| s.handle(msg, wp, lp)) {
        return r;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

fn uninstall(hwnd: HWND) {
    unsafe {
        let r = MessageBoxW(
            Some(hwnd),
            w!("Dinamik Ada bilgisayarınızdan kaldırılsın mı?\nAyarlar ve pano geçmişi de silinir."),
            w!("Dinamik Ada"),
            MB_YESNO | MB_ICONQUESTION,
        );
        if r != IDYES {
            return;
        }
    }
    with(|s| {
        s.busy = true;
        s.render();
    });
    installer::uninstall_now(false);
    unsafe {
        MessageBoxW(Some(hwnd), w!("Dinamik Ada kaldırıldı."), w!("Dinamik Ada"), MB_OK | MB_ICONINFORMATION);
        let _ = DestroyWindow(hwnd);
    }
}

impl Setup {
    fn k(&self) -> f32 {
        self.g.dpi / 96.0
    }

    fn pos(&self, lp: LPARAM) -> (f32, f32) {
        let x = (lp.0 & 0xFFFF) as u16 as i16 as f32;
        let y = ((lp.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
        (x / self.k(), y / self.k())
    }

    fn hit_at(&self, x: f32, y: f32) -> Hit {
        self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, h)| *h).unwrap_or(Hit::None)
    }

    fn press(&mut self, lp: LPARAM) -> Hit {
        let (x, y) = self.pos(lp);
        let h = if self.busy || self.done { Hit::None } else { self.hit_at(x, y) };
        self.down = h;
        if h != Hit::None {
            unsafe {
                SetCapture(self.hwnd);
            }
        }
        self.render();
        h
    }

    fn release(&mut self, lp: LPARAM) -> Option<Hit> {
        unsafe {
            let _ = ReleaseCapture();
        }
        let (x, y) = self.pos(lp);
        let h = self.hit_at(x, y);
        let d = self.down;
        self.down = Hit::None;
        if h != d || h == Hit::None {
            self.render();
            return None;
        }
        match h {
            Hit::Auto => self.auto = !self.auto,
            Hit::Desktop => self.desktop = !self.desktop,
            Hit::Install => self.start_install(),
            _ => {}
        }
        self.render();
        Some(h)
    }

    fn start_install(&mut self) {
        self.busy = true;
        self.status = None;
        let (auto, desktop) = (self.auto, self.desktop);
        let h = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let r = installer::install(auto, desktop);
            let ok = r.is_ok();
            if let Err(e) = r {
                *ERR.lock().unwrap() = e;
            }
            unsafe {
                let _ = PostMessageW(Some(HWND(h as _)), WM_DONE, WPARAM(ok as usize), LPARAM(0));
            }
        });
    }

    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_TIMER => {
                self.render();
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                let (x, y) = self.pos(lp);
                let h = self.hit_at(x, y);
                if h != self.hover {
                    self.hover = h;
                    self.render();
                }
                unsafe {
                    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut tme);
                }
                Some(LRESULT(0))
            }
            0x02A3 => {
                self.hover = Hit::None;
                self.render();
                Some(LRESULT(0))
            }
            WM_SETCURSOR => {
                let hand = !matches!(self.hover, Hit::None) && !self.busy;
                unsafe {
                    SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).ok());
                }
                Some(LRESULT(1))
            }
            WM_KEYDOWN => {
                if wp.0 as u16 == VK_ESCAPE.0 && !self.busy {
                    unsafe {
                        let _ = DestroyWindow(self.hwnd);
                    }
                } else if wp.0 as u16 == VK_RETURN.0 && !self.busy && !self.done {
                    self.start_install();
                    self.render();
                }
                Some(LRESULT(0))
            }
            WM_DONE => {
                self.busy = false;
                if wp.0 != 0 {
                    self.done = true;
                    self.installed = true;
                    let exe = installer::installed_exe();
                    let _ = std::process::Command::new(exe).spawn();
                    let h = self.hwnd.0 as isize;
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(900));
                        unsafe {
                            let _ = PostMessageW(Some(HWND(h as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                    });
                } else {
                    self.status = Some(format!("Kurulum tamamlanamadı: {}", ERR.lock().unwrap()));
                }
                self.render();
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                self.g.dpi = (wp.0 & 0xFFFF) as f32;
                let r = unsafe { &*(lp.0 as *const RECT) };
                unsafe {
                    let _ = SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                self.render();
                Some(LRESULT(0))
            }
            _ => None,
        }
    }

    fn render(&mut self) {
        let k = self.k();
        let (pw, ph) = ((W * k).ceil() as i32, (H * k).ceil() as i32);
        let mut wr = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut wr);
        }
        if self.g.begin(pw, ph).is_err() {
            return;
        }
        self.hits.clear();
        let all = R::new(0.0, 0.0, W, H);
        self.g.fill(all, 14.0, C::hex(0x141416));
        self.g.stroke(all.inset(0.5, 0.5, 0.5, 0.5), 14.0, CARD_LINE, 1.0, false);

        // kapat
        let close = R::new(W - 40.0, 10.0, 30.0, 26.0);
        let cbg = if self.hover == Hit::Close { C(1.0, 1.0, 1.0, 0.12) } else { C(0.0, 0.0, 0.0, 0.0) };
        self.g.fill(close, 7.0, cbg);
        self.g.glyph(0xE711, close, 11.0, SECONDARY);
        self.hits.push((close, Hit::Close));

        // gosteri: hap acilip kapanir
        let t = self.started.elapsed().as_secs_f32() % 4.2;
        let pill_w = demo_width(t);
        let pill = R::new(W / 2.0 - pill_w / 2.0, 30.0, pill_w, 34.0);
        self.g.fill(pill, 17.0, BLACK);
        self.g.stroke(pill.inset(0.5, 0.5, 0.5, 0.5), 17.0, C::hex(0x2C2C2E), 1.0, false);
        let art = R::new(pill.x + 7.0, pill.cy() - 11.0, 22.0, 22.0);
        self.g.fill(art, 6.0, C::hex(0xFF375F));
        self.g.glyph(0xE8D6, art, 11.0, WHITE);
        let tt = self.started.elapsed().as_secs_f32();
        for i in 0..4 {
            let s = 0.3 + 0.7 * (0.5 + 0.5 * (tt * (7.0 + i as f32 * 1.3) + i as f32 * 1.6).sin());
            let bh = 14.0 * s;
            let x = pill.r() - 14.0 - (4 - i) as f32 * 4.5;
            self.g.fill(R::new(x, pill.cy() - bh / 2.0, 2.6, bh), 1.3, C::hex(0xFF375F));
        }
        if pill_w > 200.0 {
            let a = ((pill_w - 200.0) / 50.0).clamp(0.0, 1.0);
            self.g.text("Şarkı adı", R::new(pill.x + 38.0, pill.y, pill.w - 80.0, pill.h), T::ui(12.0, WHITE.a(a)).bold());
        }

        // baslik ve aciklama
        self.g.text("Dinamik Ada", R::new(28.0, 84.0, 300.0, 30.0), T::ui(21.0, WHITE).bold());
        let ver = format!("Sürüm {}", installer::version());
        self.g.text(&ver, R::new(W - 128.0, 88.0, 100.0, 24.0), T::ui(11.5, SECONDARY).right());
        self.g.text(
            "Ekranın üst ortasında duran küçük ada: müzik, ses, zamanlayıcı, pano geçmişi, raf ve sistem bilgisi.",
            R::new(28.0, 116.0, W - 56.0, 40.0),
            T::ui(12.5, C::hexa(0xFFFFFF, 0.75)).wrap(),
        );
        let loc = format!("Kurulum yeri: {}", installer::install_dir().display());
        self.g.text(&loc, R::new(28.0, 158.0, W - 56.0, 18.0), T::ui(11.0, SECONDARY));

        // secenekler
        let opts = [(Hit::Auto, "Windows açılırken başlat", self.auto), (Hit::Desktop, "Masaüstüne kısayol koy", self.desktop)];
        for (i, (hit, label, on)) in opts.into_iter().enumerate() {
            let r = R::new(28.0, 188.0 + i as f32 * 32.0, W - 56.0, 28.0);
            let bg = if self.hover == hit && !self.busy { C(1.0, 1.0, 1.0, 0.05) } else { CARD };
            self.g.fill(r, 8.0, bg);
            self.g.text(label, r.inset(12.0, 0.0, 50.0, 0.0), T::ui(12.5, WHITE));
            let track = R::new(r.r() - 44.0, r.cy() - 9.5, 32.0, 19.0);
            self.g.fill(track, 9.5, if on { GREEN } else { TRACK });
            let kx = if on { track.r() - 9.5 } else { track.x + 9.5 };
            self.g.circle(kx, track.cy(), 7.5, WHITE);
            self.hits.push((r, hit));
        }

        // durum
        if let Some(st) = &self.status {
            let st = st.clone();
            self.g.text(&st, R::new(28.0, 254.0, W - 56.0, 20.0), T::ui(11.5, C::hex(0xFF453A)));
        }

        // dugmeler
        let by = H - 52.0;
        let main_label = if self.done {
            "Kuruldu ✓"
        } else if self.busy {
            "Kuruluyor…"
        } else if self.installed {
            "Güncelle"
        } else {
            "Kur"
        };
        let mw = self.g.measure(main_label, T::ui(13.0, WHITE).bold()) + 44.0;
        let main = R::new(W - 28.0 - mw, by, mw, 34.0);
        let mbg = if self.busy || self.done {
            C::hexa(0x0A84FF, 0.6)
        } else if self.down == Hit::Install && self.hover == Hit::Install {
            C::hex(0x0066CC)
        } else if self.hover == Hit::Install {
            C::hex(0x3399FF)
        } else {
            BLUE
        };
        self.g.fill(main, 9.0, mbg);
        self.g.text(main_label, main, T::ui(13.0, WHITE).bold().center());
        if !self.busy && !self.done {
            self.hits.push((main, Hit::Install));
        }
        let cw = self.g.measure("Vazgeç", T::ui(13.0, WHITE)) + 36.0;
        let cancel = R::new(main.x - 10.0 - cw, by, cw, 34.0);
        let cbg = if self.hover == Hit::Cancel { C::hex(0x2C2C2E) } else { CARD };
        self.g.fill(cancel, 9.0, cbg);
        self.g.text("Vazgeç", cancel, T::ui(13.0, WHITE).center());
        if !self.busy {
            self.hits.push((cancel, Hit::Cancel));
        }
        if self.installed && !self.done {
            let uw = self.g.measure("Kaldır", T::ui(13.0, WHITE)) + 30.0;
            let un = R::new(28.0, by, uw, 34.0);
            let ubg = if self.hover == Hit::Uninstall { C::hexa(0xFF453A, 0.18) } else { C(0.0, 0.0, 0.0, 0.0) };
            self.g.fill(un, 9.0, ubg);
            self.g.text("Kaldır", un, T::ui(13.0, C::hex(0xFF453A)).center());
            if !self.busy {
                self.hits.push((un, Hit::Uninstall));
            }
        }
        self.g.present(self.hwnd, wr.left, wr.top, pw, ph);
    }
}

static ERR: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Gosteri haptaki genislik: 1.6 sn kucuk, 0.5 sn'de buyur, 1.7 sn bekler, 0.4 sn'de kuculur.
fn demo_width(t: f32) -> f32 {
    let (small, big) = (130.0, 250.0);
    let back = |u: f32| {
        let a = 0.35f32;
        let v = 1.0 - u;
        1.0 - (v * v * v - v * a * (std::f32::consts::PI * v).sin())
    };
    let cubic = |u: f32| 1.0 - (1.0 - u).powi(3);
    if t < 1.6 {
        small
    } else if t < 2.1 {
        small + (big - small) * back((t - 1.6) / 0.5)
    } else if t < 3.8 {
        big
    } else {
        big + (small - big) * cubic(((t - 3.8) / 0.4).min(1.0))
    }
}
