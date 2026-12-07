//! Kurulum: yonetici izni gerektirmez. Program %LOCALAPPDATA%\Programs\DinamikAda klasorune kopyalanir,
//! Baslat menusu kisayolu, "Windows ile baslat" kaydi ve "Uygulamalar" listesindeki kaldirma kaydi olusturulur.

use crate::util::*;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;

pub const APP_NAME: &str = "Dinamik Ada";
pub const EXE_NAME: &str = "DinamikAda.exe";
pub const QUIT_EVENT: PCWSTR = w!("Local\\DinamikAda.Quit");
const UNINSTALL_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\DinamikAda");
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: PCWSTR = w!("DinamikAda");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn install_dir() -> PathBuf {
    local_appdata().join("Programs").join("DinamikAda")
}

pub fn installed_exe() -> PathBuf {
    install_dir().join(EXE_NAME)
}

pub fn is_installed() -> bool {
    installed_exe().exists()
}

pub fn running_from_install_dir() -> bool {
    let me = exe_path();
    let dir = me.parent().map(|p| p.to_string_lossy().trim_end_matches('\\').to_lowercase()).unwrap_or_default();
    dir == install_dir().to_string_lossy().trim_end_matches('\\').to_lowercase()
}

fn start_menu_shortcut() -> PathBuf {
    programs_menu().join(format!("{APP_NAME}.lnk"))
}

fn desktop_shortcut() -> PathBuf {
    desktop().join(format!("{APP_NAME}.lnk"))
}

pub fn has_desktop_shortcut() -> bool {
    desktop_shortcut().exists()
}

// ------------------------------------------------------------ kayit defteri

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn create_key(path: PCWSTR) -> Option<Key> {
    unsafe {
        let mut k = HKEY::default();
        RegCreateKeyExW(HKEY_CURRENT_USER, path, None, None, REG_OPTION_NON_VOLATILE, KEY_ALL_ACCESS, None, &mut k, None)
            .ok()
            .ok()?;
        Some(Key(k))
    }
}

fn set_str(k: &Key, name: &str, value: &str) {
    unsafe {
        let n = HSTRING::from(name);
        let v = wide(value);
        let bytes = std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2);
        let _ = RegSetValueExW(k.0, &n, None, REG_SZ, Some(bytes));
    }
}

fn set_dword(k: &Key, name: &str, value: u32) {
    unsafe {
        let n = HSTRING::from(name);
        let _ = RegSetValueExW(k.0, &n, None, REG_DWORD, Some(&value.to_le_bytes()));
    }
}

pub fn autostart() -> bool {
    unsafe {
        let mut size = 0u32;
        RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, RRF_RT_REG_SZ, None, None, Some(&mut size)).is_ok()
    }
}

pub fn set_autostart(on: bool, exe: &Path) {
    let Some(k) = create_key(RUN_KEY) else { return };
    if on {
        set_str(&k, "DinamikAda", &format!("\"{}\"", exe.display()));
    } else {
        unsafe {
            let _ = RegDeleteValueW(k.0, RUN_VALUE);
        }
    }
}

// ------------------------------------------------------------ calisan kopyalar

/// Calisan adayi once kibarca kapatir (olay sinyali), kapanmazsa sonlandirir.
pub fn stop_running() {
    unsafe {
        if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, QUIT_EVENT) {
            let _ = SetEvent(ev);
            let _ = CloseHandle(ev);
        }
        let me = GetCurrentProcessId();
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ids = vec![];
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                if from_wide(&e.szExeFile).eq_ignore_ascii_case(EXE_NAME) && e.th32ProcessID != me {
                    ids.push(e.th32ProcessID);
                }
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        for id in ids {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, id) {
                if WaitForSingleObject(h, 4000) == WAIT_TIMEOUT {
                    let _ = TerminateProcess(h, 0);
                    WaitForSingleObject(h, 3000);
                }
                let _ = CloseHandle(h);
            }
        }
    }
}

// ------------------------------------------------------------ kurulum / kaldirma

fn create_shortcut(lnk: &Path, target: &Path) -> Result<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(target.as_os_str()))?;
        if let Some(d) = target.parent() {
            link.SetWorkingDirectory(&HSTRING::from(d.as_os_str()))?;
        }
        link.SetIconLocation(&HSTRING::from(target.as_os_str()), 0)?;
        link.SetDescription(&HSTRING::from(APP_NAME))?;
        let pf: IPersistFile = link.cast()?;
        pf.Save(&HSTRING::from(lnk.as_os_str()), true)?;
        Ok(())
    }
}

pub fn install(auto: bool, desktop: bool) -> std::result::Result<(), String> {
    stop_running();
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let src = exe_path();
    let dst = installed_exe();
    let mut last = String::new();
    let mut ok = false;
    for _ in 0..15 {
        match std::fs::copy(&src, &dst) {
            Ok(_) => {
                ok = true;
                break;
            }
            Err(e) => {
                last = e.to_string();
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
        }
    }
    if !ok {
        return Err(last);
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    create_shortcut(&start_menu_shortcut(), &dst).map_err(|e| e.message().to_string())?;
    if desktop {
        let _ = create_shortcut(&desktop_shortcut(), &dst);
    } else {
        let _ = std::fs::remove_file(desktop_shortcut());
    }
    set_autostart(auto, &dst);

    let k = create_key(UNINSTALL_KEY).ok_or("Kayıt defterine yazılamadı")?;
    let exe = dst.display().to_string();
    set_str(&k, "DisplayName", APP_NAME);
    set_str(&k, "DisplayVersion", version());
    set_str(&k, "Publisher", APP_NAME);
    set_str(&k, "DisplayIcon", &format!("{exe},0"));
    set_str(&k, "InstallLocation", &dir.display().to_string());
    set_str(&k, "UninstallString", &format!("\"{exe}\" --uninstall"));
    set_str(&k, "QuietUninstallString", &format!("\"{exe}\" --uninstall --quiet"));
    set_dword(&k, "NoModify", 1);
    set_dword(&k, "NoRepair", 1);
    let size = std::fs::metadata(&dst).map(|m| m.len() / 1024).unwrap_or(0) as u32;
    set_dword(&k, "EstimatedSize", size);
    set_str(&k, "InstallDate", &now_iso()[..10].replace('-', ""));

    // eski .NET surumunun %TEMP% altina actigi dosyalar artik gereksiz
    clean_dotnet_leftovers();
    Ok(())
}

fn clean_dotnet_leftovers() {
    let tmp = std::env::temp_dir().join(".net");
    for name in ["DinamikAda", "DinamikAda-Setup", "DinamikAda-Kaldir"] {
        let _ = std::fs::remove_dir_all(tmp.join(name));
    }
}

/// Kurulu kopya kendini silemeyecegi icin, kaldirmayi %TEMP% altindaki bir kopyaya devreder.
pub fn begin_uninstall_from_installed_copy(quiet: bool) {
    let tmp = std::env::temp_dir().join("DinamikAda-Kaldir.exe");
    if std::fs::copy(exe_path(), &tmp).is_ok() {
        let mut c = std::process::Command::new(&tmp);
        c.arg("--uninstall-now");
        if quiet {
            c.arg("--quiet");
        }
        let _ = c.spawn();
    }
}

pub fn uninstall_now(delete_self_after: bool) {
    stop_running();
    let dir = install_dir();
    for _ in 0..15 {
        if !dir.exists() {
            break;
        }
        if std::fs::remove_dir_all(&dir).is_err() {
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    }
    let _ = std::fs::remove_file(start_menu_shortcut());
    let _ = std::fs::remove_file(desktop_shortcut());
    set_autostart(false, Path::new(""));
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, UNINSTALL_KEY);
    }
    // ayarlar, pano gecmisi
    let _ = std::fs::remove_dir_all(data_dir());
    clean_dotnet_leftovers();
    if delete_self_after {
        let me = exe_path();
        let _ = std::process::Command::new("cmd.exe")
            .args(["/c", &format!("ping 127.0.0.1 -n 3 > nul & del /f /q \"{}\"", me.display())])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}
