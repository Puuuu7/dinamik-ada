//! Ses duzeyi (Core Audio, varsayilan cikis aygiti). Aygit degisirse yeniden baglanir.

use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

pub struct Volume {
    enumr: Option<IMMDeviceEnumerator>,
    ep: Option<IAudioEndpointVolume>,
    id: String,
    pub level: f32,
    pub muted: bool,
    polls: u32,
    known: bool,
}

impl Volume {
    pub fn new() -> Volume {
        let enumr: Option<IMMDeviceEnumerator> = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() };
        let mut v = Volume { enumr, ep: None, id: String::new(), level: 0.0, muted: false, polls: 0, known: false };
        v.connect();
        v
    }

    fn connect(&mut self) {
        let Some(e) = &self.enumr else { return };
        unsafe {
            let Ok(dev) = e.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
                self.ep = None;
                self.id.clear();
                return;
            };
            let id = dev.GetId().ok().map(|p| {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                s
            });
            let id = id.unwrap_or_default();
            if id != self.id || self.ep.is_none() {
                self.ep = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok();
                self.id = id;
                self.known = false; // yeni aygit: degisim sayilmasin
            }
        }
    }

    /// Duzeyi okur. Kullanici disinda bir degisim olduysa true (gosterge icin).
    pub fn poll(&mut self) -> bool {
        self.polls += 1;
        if self.polls % 16 == 0 {
            self.connect();
        }
        let Some(ep) = &self.ep else { return false };
        unsafe {
            let (Ok(l), Ok(m)) = (ep.GetMasterVolumeLevelScalar(), ep.GetMute()) else {
                self.ep = None;
                return false;
            };
            let m = m.as_bool();
            let changed = self.known && ((l - self.level).abs() > 0.001 || m != self.muted);
            self.level = l;
            self.muted = m;
            self.known = true;
            changed
        }
    }

    pub fn set(&mut self, v: f32) {
        if let Some(ep) = &self.ep {
            unsafe {
                let v = v.clamp(0.0, 1.0);
                let _ = ep.SetMasterVolumeLevelScalar(v, std::ptr::null());
                if self.muted && v > 0.0 {
                    let _ = ep.SetMute(false, std::ptr::null());
                }
                self.level = v;
                if v > 0.0 {
                    self.muted = false;
                }
            }
        }
    }

    pub fn step(&mut self, d: f32) {
        let v = (self.level + d).clamp(0.0, 1.0);
        self.set(v);
    }

    pub fn toggle_mute(&mut self) {
        if let Some(ep) = &self.ep {
            unsafe {
                let _ = ep.SetMute(!self.muted, std::ptr::null());
                self.muted = !self.muted;
            }
        }
    }

    pub fn shown(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.level
        }
    }

    pub fn glyph(&self) -> u32 {
        let v = self.shown();
        if self.muted {
            0xE74F
        } else if v < 0.005 {
            0xE992
        } else if v < 0.34 {
            0xE993
        } else if v < 0.67 {
            0xE994
        } else {
            0xE995
        }
    }
}
