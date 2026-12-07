//! Zaman tabanli basit animasyon degeri.

use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub enum Ease {
    /// biraz tasip geri gelir (buyurken)
    Back,
    /// yavaslayarak durur (kuculurken)
    Cubic,
    Linear,
}

#[derive(Clone, Copy)]
pub struct Anim {
    from: f32,
    to: f32,
    start: Instant,
    dur: Duration,
    ease: Ease,
}

fn ease(e: Ease, t: f32) -> f32 {
    match e {
        Ease::Linear => t,
        Ease::Cubic => 1.0 - (1.0 - t).powi(3),
        Ease::Back => {
            // WPF BackEase (Amplitude 0.3), EaseOut
            let a = 0.3f32;
            let u = 1.0 - t;
            1.0 - (u * u * u - u * a * (std::f32::consts::PI * u).sin())
        }
    }
}

impl Anim {
    pub fn new(v: f32) -> Anim {
        Anim { from: v, to: v, start: Instant::now(), dur: Duration::ZERO, ease: Ease::Linear }
    }

    pub fn value(&self) -> f32 {
        self.at(Instant::now())
    }

    pub fn at(&self, now: Instant) -> f32 {
        if self.dur.is_zero() {
            return self.to;
        }
        let e = now.saturating_duration_since(self.start);
        if e >= self.dur {
            return self.to;
        }
        let t = e.as_secs_f32() / self.dur.as_secs_f32();
        self.from + (self.to - self.from) * ease(self.ease, t)
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    pub fn done(&self) -> bool {
        Instant::now() >= self.start + self.dur
    }

    /// Su anki degerden `to` degerine `ms` milisaniyede gider (istege bagli gecikmeyle).
    pub fn go(&mut self, to: f32, ms: u64, ease: Ease) {
        self.go_delayed(to, ms, 0, ease);
    }

    pub fn go_delayed(&mut self, to: f32, ms: u64, delay: u64, e: Ease) {
        let now = Instant::now();
        let cur = self.at(now);
        if (cur - to).abs() < 0.001 && (self.to - to).abs() < 0.001 {
            return;
        }
        if delay > 0 {
            // gecikme: once baslangic degerinde bekle
            self.from = cur;
            self.to = to;
            self.ease = e;
            self.start = now + Duration::from_millis(delay);
            self.dur = Duration::from_millis(ms);
            return;
        }
        self.from = cur;
        self.to = to;
        self.start = now;
        self.dur = Duration::from_millis(ms);
        self.ease = e;
    }

    pub fn set(&mut self, v: f32) {
        *self = Anim::new(v);
    }
}

impl Anim {
    /// Gecikmeli animasyonlarda baslangic oncesi `from` degeri doner.
    pub fn value_delayed(&self) -> f32 {
        let now = Instant::now();
        if now < self.start {
            return self.from;
        }
        self.at(now)
    }
}
