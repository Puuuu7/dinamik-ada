//! Pano gecmisi: son 20 kopyalama (metin ve dosya). Diskte DPAPI ile sifreli (pano.dat, C# surumuyle ayni bicim).

use crate::util::*;
use serde::{Deserialize, Serialize};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::{DragQueryFileW, DROPFILES, HDROP};

const MAX_ITEMS: usize = 20;
const MAX_TEXT: usize = 20000;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct ClipItem {
    pub text: Option<String>,
    pub files: Option<Vec<String>>,
    pub time: String,
}

impl ClipItem {
    pub fn is_files(&self) -> bool {
        self.files.as_ref().is_some_and(|f| !f.is_empty())
    }
    fn same(&self, o: &ClipItem) -> bool {
        if self.is_files() != o.is_files() {
            return false;
        }
        if self.is_files() {
            let a = self.files.as_ref().unwrap();
            let b = o.files.as_ref().unwrap();
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.eq_ignore_ascii_case(y))
        } else {
            self.text == o.text
        }
    }
    /// "HH:mm"
    pub fn clock(&self) -> String {
        self.time.get(11..16).unwrap_or("").to_string()
    }
    pub fn label(&self) -> String {
        if let Some(f) = self.files.as_ref().filter(|f| !f.is_empty()) {
            if f.len() == 1 {
                return file_name(&f[0]);
            }
            let names: Vec<String> = f.iter().take(3).map(|p| file_name(p)).collect();
            return format!("{} dosya: {}", f.len(), names.join(", "));
        }
        let t = self.text.clone().unwrap_or_default();
        let one: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
        one.chars().take(200).collect()
    }
}

pub struct Clip {
    pub items: Vec<ClipItem>,
    pub enabled: bool,
    fmt_exclude: u32,
    fmt_history: u32,
}

fn file() -> std::path::PathBuf {
    data_dir().join("pano.dat")
}

struct Opened;
impl Opened {
    fn new(hwnd: HWND) -> Option<Opened> {
        for _ in 0..8 {
            if unsafe { OpenClipboard(Some(hwnd)) }.is_ok() {
                return Some(Opened);
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        None
    }
}
impl Drop for Opened {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

impl Clip {
    pub fn new(enabled: bool) -> Clip {
        unsafe {
            Clip {
                items: vec![],
                enabled,
                fmt_exclude: RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
                fmt_history: RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
            }
        }
    }

    pub fn load(&mut self) {
        let Ok(bytes) = std::fs::read(file()) else { return };
        let Some(plain) = dpapi(&bytes, false) else { return };
        let text = String::from_utf8_lossy(&plain);
        self.items = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    }

    fn save(&self) {
        let _ = std::fs::create_dir_all(data_dir());
        if self.items.is_empty() {
            let _ = std::fs::remove_file(file());
            return;
        }
        if let Ok(json) = serde_json::to_vec(&self.items) {
            if let Some(c) = dpapi(&json, true) {
                let _ = std::fs::write(file(), c);
            }
        }
    }

    /// WM_CLIPBOARDUPDATE geldiginde cagrilir. Yeni bir kayit eklendiyse true.
    pub fn on_update(&mut self, hwnd: HWND) -> bool {
        if !self.enabled {
            return false;
        }
        let Some(_o) = Opened::new(hwnd) else { return false };
        unsafe {
            // Parola yoneticileri gibi uygulamalarin "gecmise alma" isaretlerine uy.
            if IsClipboardFormatAvailable(self.fmt_exclude).is_ok() {
                return false;
            }
            if IsClipboardFormatAvailable(self.fmt_history).is_ok() {
                if let Ok(h) = GetClipboardData(self.fmt_history) {
                    let g = HGLOBAL(h.0);
                    let p = GlobalLock(g) as *const u32;
                    let v = if p.is_null() { 1 } else { *p };
                    let _ = GlobalUnlock(g);
                    if v == 0 {
                        return false;
                    }
                }
            }
            let mut item: Option<ClipItem> = None;
            if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() {
                if let Ok(h) = GetClipboardData(CF_HDROP.0 as u32) {
                    let drop = HDROP(h.0);
                    let n = DragQueryFileW(drop, u32::MAX, None);
                    let mut files = vec![];
                    for i in 0..n {
                        let len = DragQueryFileW(drop, i, None) as usize;
                        let mut buf = vec![0u16; len + 1];
                        DragQueryFileW(drop, i, Some(&mut buf));
                        files.push(from_wide(&buf));
                    }
                    if !files.is_empty() {
                        item = Some(ClipItem { files: Some(files), ..Default::default() });
                    }
                }
            }
            if item.is_none() && IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_ok() {
                if let Ok(h) = GetClipboardData(CF_UNICODETEXT.0 as u32) {
                    let g = HGLOBAL(h.0);
                    let p = GlobalLock(g) as *const u16;
                    if !p.is_null() {
                        let size = GlobalSize(g) / 2;
                        let s = std::slice::from_raw_parts(p, size);
                        let mut text = from_wide(s);
                        let _ = GlobalUnlock(g);
                        if !text.trim().is_empty() {
                            if text.chars().count() > MAX_TEXT {
                                text = text.chars().take(MAX_TEXT).collect();
                            }
                            item = Some(ClipItem { text: Some(text), ..Default::default() });
                        }
                    }
                }
            }
            let Some(mut item) = item else { return false };
            item.time = now_iso();
            self.items.retain(|x| !x.same(&item));
            self.items.insert(0, item);
            self.items.truncate(MAX_ITEMS);
        }
        self.save();
        true
    }

    /// Kaydi yeniden panoya koyar.
    pub fn copy_back(&self, hwnd: HWND, idx: usize) -> bool {
        let Some(item) = self.items.get(idx) else { return false };
        let Some(_o) = Opened::new(hwnd) else { return false };
        unsafe {
            let _ = EmptyClipboard();
            if let Some(files) = item.files.as_ref().filter(|f| !f.is_empty()) {
                let mut list: Vec<u16> = vec![];
                for f in files {
                    list.extend(f.encode_utf16());
                    list.push(0);
                }
                list.push(0);
                let head = std::mem::size_of::<DROPFILES>();
                let total = head + list.len() * 2;
                let Ok(g) = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total) else { return false };
                let p = GlobalLock(g) as *mut u8;
                if p.is_null() {
                    return false;
                }
                let df = p as *mut DROPFILES;
                (*df).pFiles = head as u32;
                (*df).fWide = true.into();
                std::ptr::copy_nonoverlapping(list.as_ptr() as *const u8, p.add(head), list.len() * 2);
                let _ = GlobalUnlock(g);
                SetClipboardData(CF_HDROP.0 as u32, Some(HANDLE(g.0))).is_ok()
            } else {
                let w = wide(item.text.as_deref().unwrap_or(""));
                let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) else { return false };
                let p = GlobalLock(g) as *mut u16;
                if p.is_null() {
                    return false;
                }
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                let _ = GlobalUnlock(g);
                SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(g.0))).is_ok()
            }
        }
    }

    pub fn remove(&mut self, idx: usize) {
        if idx < self.items.len() {
            self.items.remove(idx);
            self.save();
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.save();
    }
}
