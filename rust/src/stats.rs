//! Islemci, bellek ve ag olcumu (saniyede bir).

use std::collections::VecDeque;
use std::time::Instant;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::GetSystemTimes;

pub const HISTORY: usize = 40;

pub struct Stats {
    pub cpu: f64,
    pub mem: f64,
    pub down: f64,
    pub up: f64,
    pub cpu_hist: VecDeque<f64>,
    pub mem_hist: VecDeque<f64>,
    pub net_hist: VecDeque<f64>,
    last_idle: u64,
    last_total: u64,
    last_in: u64,
    last_out: u64,
    last_at: Option<Instant>,
}

fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

fn push(q: &mut VecDeque<f64>, v: f64) {
    q.push_back(v);
    while q.len() > HISTORY {
        q.pop_front();
    }
}

fn net_bytes() -> (u64, u64) {
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return (0, 0);
        }
        let t = &*table;
        let rows = std::slice::from_raw_parts(t.Table.as_ptr(), t.NumEntries as usize);
        let (mut i, mut o) = (0u64, 0u64);
        for r in rows {
            // yalnizca gercek donanim arayuzleri (filtre katmanlari ayni trafigi tekrar sayar)
            let flags = r.InterfaceAndOperStatusFlags._bitfield;
            let hardware = flags & 1 != 0;
            let filter = flags & 2 != 0;
            if !hardware || filter || r.OperStatus != windows::Win32::NetworkManagement::Ndis::IfOperStatusUp {
                continue;
            }
            i += r.InOctets;
            o += r.OutOctets;
        }
        FreeMibTable(table as _);
        (i, o)
    }
}

impl Stats {
    pub fn new() -> Stats {
        let mut s = Stats {
            cpu: 0.0,
            mem: 0.0,
            down: 0.0,
            up: 0.0,
            cpu_hist: VecDeque::new(),
            mem_hist: VecDeque::new(),
            net_hist: VecDeque::new(),
            last_idle: 0,
            last_total: 0,
            last_in: 0,
            last_out: 0,
            last_at: None,
        };
        s.sample();
        s
    }

    pub fn sample(&mut self) {
        unsafe {
            let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
            if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
                let i = ft(idle);
                let total = ft(kernel) + ft(user);
                if self.last_total > 0 && total > self.last_total {
                    let dt = (total - self.last_total) as f64;
                    let di = i.saturating_sub(self.last_idle) as f64;
                    self.cpu = (1.0 - di / dt).clamp(0.0, 1.0);
                    push(&mut self.cpu_hist, self.cpu);
                }
                self.last_idle = i;
                self.last_total = total;
            }
            let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            if GlobalMemoryStatusEx(&mut m).is_ok() && m.ullTotalPhys > 0 {
                self.mem = 1.0 - m.ullAvailPhys as f64 / m.ullTotalPhys as f64;
                push(&mut self.mem_hist, self.mem);
            }
        }
        let (i, o) = net_bytes();
        let now = Instant::now();
        if let Some(at) = self.last_at {
            let secs = now.duration_since(at).as_secs_f64().max(0.2);
            self.down = i.saturating_sub(self.last_in) as f64 / secs;
            self.up = o.saturating_sub(self.last_out) as f64 / secs;
            push(&mut self.net_hist, self.down + self.up);
        }
        self.last_in = i;
        self.last_out = o;
        self.last_at = Some(now);
    }
}

pub fn rate(bps: f64) -> String {
    if bps >= 1024.0 * 1024.0 {
        format!("{:.1} MB/s", bps / (1024.0 * 1024.0)).replace('.', ",")
    } else {
        format!("{:.0} KB/s", bps / 1024.0)
    }
}
