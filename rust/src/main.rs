//! Dinamik Ada: Windows icin ekranin ust ortasinda duran kucuk ada.
//! Ayni exe iki is gorur:
//!  - kurulum klasoru disindan acilirsa (DinamikAda-Setup.exe) kurulum penceresini gosterir,
//!  - kurulum klasorunden (ya da --run ile) acilirsa adayi calistirir.

#![windows_subsystem = "windows"]

mod anim;
mod clip;
mod gfx;
mod installer;
mod island;
mod media;
mod ole;
mod settings;
mod setup;
mod stats;
mod util;
mod volume;

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn main() {
    std::panic::set_hook(Box::new(|info| {
        util::log(&format!("Beklenmeyen hata: {info}"));
    }));
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
    }
    let args: Vec<String> = std::env::args().skip(1).map(|a| a.to_lowercase()).collect();
    let has = |s: &str| args.iter().any(|a| a == s);
    let quiet = has("--quiet");

    if has("--uninstall-now") {
        installer::uninstall_now(true);
        if !quiet {
            unsafe {
                MessageBoxW(None, w!("Dinamik Ada bilgisayarınızdan kaldırıldı."), w!("Dinamik Ada"), MB_OK | MB_ICONINFORMATION);
            }
        }
        return;
    }

    if has("--uninstall") {
        let yes = quiet
            || unsafe { MessageBoxW(None, w!("Dinamik Ada bilgisayarınızdan kaldırılsın mı?"), w!("Dinamik Ada"), MB_YESNO | MB_ICONQUESTION) } == IDYES;
        if yes {
            if installer::running_from_install_dir() {
                installer::begin_uninstall_from_installed_copy(quiet);
            } else {
                installer::uninstall_now(false);
            }
        }
        return;
    }

    if has("--run") || installer::running_from_install_dir() {
        // tek kopya
        let _mutex = unsafe { CreateMutexW(None, true, w!("Local\\DinamikAda.Island")) };
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            return;
        }
        island::run();
        return;
    }

    setup::run();
}

/// Kurulum/guncelleme "kapan" dediginde duzgunce cik.
pub fn start_quit_listener(hwnd: HWND) {
    let h = hwnd.0 as isize;
    std::thread::spawn(move || unsafe {
        let Ok(ev) = CreateEventW(None, false, false, installer::QUIT_EVENT) else { return };
        WaitForSingleObject(ev, INFINITE);
        let _ = PostMessageW(Some(HWND(h as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
    });
}
