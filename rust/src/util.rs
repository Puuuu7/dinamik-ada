//! Kucuk yardimcilar: yollar, gunluk, zaman, Windows dizeleri, DPAPI.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::UI::Shell::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(w: &[u16]) -> String {
    let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..n])
}

fn known_folder(id: &GUID) -> PathBuf {
    unsafe {
        match SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None) {
            Ok(p) => {
                let s = p.to_string().unwrap_or_default();
                windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
                PathBuf::from(s)
            }
            Err(_) => PathBuf::new(),
        }
    }
}

pub fn appdata() -> PathBuf {
    known_folder(&FOLDERID_RoamingAppData)
}
pub fn local_appdata() -> PathBuf {
    known_folder(&FOLDERID_LocalAppData)
}
pub fn programs_menu() -> PathBuf {
    known_folder(&FOLDERID_Programs)
}
pub fn desktop() -> PathBuf {
    known_folder(&FOLDERID_Desktop)
}

/// %APPDATA%\DinamikAda: ayarlar, pano gecmisi, hata gunlugu.
pub fn data_dir() -> PathBuf {
    appdata().join("DinamikAda")
}

pub fn log(text: &str) {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let line = format!("[{}] {}\r\n\r\n", now_iso().replace('T', " "), text);
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("hata.log")) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Yerel saat, "2026-12-08T01:02:03" bicimi.
pub fn now_iso() -> String {
    unsafe {
        let t = GetLocalTime();
        format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
    }
}

/// 1601'den bu yana 100 ns (WinRT DateTime ile ayni olcek).
pub fn now_filetime() -> i64 {
    unsafe {
        let ft = GetSystemTimeAsFileTime();
        ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64
    }
}

pub fn exe_path() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}

pub fn file_name(p: &str) -> String {
    let t = p.trim_end_matches('\\');
    Path::new(t).file_name().map(|s| s.to_string_lossy().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| p.to_string())
}

pub fn exists(p: &str) -> bool {
    Path::new(p).exists()
}

/// Windows DPAPI: yalnizca bu Windows kullanicisinin cozebilecegi sifreleme.
pub fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        let ok = if protect {
            CryptProtectData(&input, w!("DinamikAda"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok.is_err() || out.pbData.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        Some(v)
    }
}

/// Basit zaman olcer: "su andan itibaren n ms sonra" gibi sorular icin.
#[derive(Clone, Copy)]
pub struct Deadline(pub Option<Instant>);

impl Deadline {
    pub const NONE: Deadline = Deadline(None);
    pub fn after(ms: u64) -> Deadline {
        Deadline(Some(Instant::now() + Duration::from_millis(ms)))
    }
    pub fn active(&self) -> bool {
        matches!(self.0, Some(t) if Instant::now() < t)
    }
}

pub fn shell_open(target: &str) {
    unsafe {
        let t = HSTRING::from(target);
        ShellExecuteW(None, w!("open"), &t, None, None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
    }
}
