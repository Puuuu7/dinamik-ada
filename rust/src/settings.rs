//! Ayarlar: %APPDATA%\DinamikAda\ayarlar.json (eski C# surumuyle ayni bicim).
//! Kayit once gecici dosyaya yazilir, sonra yerine konur; bir onceki kayit .bak olarak tutulur.

use crate::util::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use windows::core::HSTRING;
use windows::Win32::Storage::FileSystem::*;

pub const ALL_TABS: [&str; 5] = ["home", "timer", "clip", "shelf", "stats"];

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "PascalCase", default)]
pub struct Settings {
    /// "pill" (hap) ya da "notch" (centik)
    pub style: String,
    pub expand_on_hover: bool,
    pub volume_hud: bool,
    pub media_activity: bool,
    pub hide_in_fullscreen: bool,
    pub clipboard_history: bool,
    pub auto_hide: bool,
    pub minimal_hover: bool,
    pub shelf: Vec<String>,
    pub tab_order: Vec<String>,
    pub hidden_tabs: Vec<String>,
    /// Tasinmis adanin ust-orta noktasi (ekranin sol ustune gore, DIP). Yoksa ekranin ust ortasinda durur.
    pub pos: Option<[f32; 2]>,
    /// Ada surukleyerek tasinabilsin mi (kapaliyken her zaman ekranin ust ortasinda)
    pub movable: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            style: "pill".into(),
            expand_on_hover: true,
            volume_hud: true,
            media_activity: true,
            hide_in_fullscreen: true,
            clipboard_history: true,
            auto_hide: false,
            minimal_hover: false,
            shelf: vec![],
            tab_order: ALL_TABS.iter().map(|s| s.to_string()).collect(),
            hidden_tabs: vec![],
            pos: None,
            movable: false,
        }
    }
}

fn path() -> PathBuf {
    data_dir().join("ayarlar.json")
}

fn read(p: &PathBuf) -> Option<Settings> {
    let bytes = std::fs::read(p).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return None;
    }
    serde_json::from_str(text).ok()
}

impl Settings {
    pub fn is_notch(&self) -> bool {
        self.style == "notch"
    }

    /// Eksik sekmeleri tamamlar, bilinmeyenleri atar.
    pub fn normalize(&mut self) {
        let mut order: Vec<String> = vec![];
        for t in &self.tab_order {
            if ALL_TABS.contains(&t.as_str()) && !order.contains(t) {
                order.push(t.clone());
            }
        }
        for t in ALL_TABS {
            if !order.iter().any(|x| x == t) {
                order.push(t.to_string());
            }
        }
        self.tab_order = order;
        self.hidden_tabs.retain(|t| ALL_TABS.contains(&t.as_str()));
        self.hidden_tabs.dedup();
        if self.style != "notch" {
            self.style = "pill".into();
        }
        if self.pos.is_some_and(|p| !p[0].is_finite() || !p[1].is_finite()) {
            self.pos = None;
        }
    }

    pub fn load() -> Settings {
        let p = path();
        let bak = p.with_extension("json.bak");
        let mut s = match read(&p).or_else(|| read(&bak)) {
            Some(s) => s,
            None => {
                if p.exists() {
                    // bozuk dosyayi ezmeden once sakla
                    let _ = std::fs::copy(&p, p.with_extension(format!("json.bozuk-{}", now_iso().replace(':', ""))));
                }
                Settings::default()
            }
        };
        s.normalize();
        s
    }

    pub fn save(&self) {
        let p = path();
        let _ = std::fs::create_dir_all(data_dir());
        let Ok(json) = serde_json::to_string_pretty(self) else { return };
        let tmp = p.with_extension("json.tmp");
        if let Err(e) = std::fs::write(&tmp, json) {
            log(&format!("Ayar kaydi: {e}"));
            return;
        }
        unsafe {
            let target = HSTRING::from(p.as_os_str());
            let src = HSTRING::from(tmp.as_os_str());
            let bak = HSTRING::from(p.with_extension("json.bak").as_os_str());
            let ok = if p.exists() {
                ReplaceFileW(&target, &src, &bak, REPLACE_FILE_FLAGS(0), None, None).is_ok()
            } else {
                MoveFileExW(&src, &target, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH).is_ok()
            };
            if !ok {
                // son care: dogrudan yaz
                let _ = std::fs::copy(&tmp, &p);
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }
}
