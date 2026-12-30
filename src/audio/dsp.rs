//! The EQ itself: filters, a peak limiter that never clips, and a gentle resampler that keeps
//! two sound clocks in step. All plain math, so it can be tested without any sound card.
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::f64::consts::PI;

/// One point on the curve.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Band {
    /// "low" and "high" lift or drop everything below or above; "bell" works around its middle.
    pub kind: String,
    pub f: f64,
    /// In decibels.
    pub g: f64,
    pub q: f64,
}
impl Default for Band {
    fn default() -> Self {
        Band { kind: "bell".into(), f: 1000.0, g: 0.0, q: 1.0 }
    }
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Eq {
    pub on: bool,
    pub bands: Vec<Band>,
    /// Louder or quieter overall, in decibels.
    pub level: f64,
    /// The preset it came from, until it's changed.
    pub preset: String,
}
impl Default for Eq {
    fn default() -> Self {
        let b = |kind: &str, f, q| Band { kind: kind.into(), f, g: 0.0, q };
        Eq { on: false, level: 0.0, preset: "Flat".into(), bands: vec![b("low", 80.0, 0.7), b("bell", 200.0, 1.0), b("bell", 500.0, 1.0), b("bell", 1500.0, 1.0), b("bell", 4500.0, 1.0), b("high", 10000.0, 0.7)] }
    }
}
impl Eq {
    /// Keeps everything within what the filters can do well.
    pub fn sane(mut self) -> Eq {
        let within = |v: f64, lo: f64, hi: f64, d: f64| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.bands.truncate(10);
        for b in &mut self.bands {
            if !["low", "bell", "high"].contains(&b.kind.as_str()) {
                b.kind = "bell".into();
            }
            b.f = within(b.f, 20.0, 20000.0, 1000.0);
            b.g = within(b.g, -18.0, 18.0, 0.0);
            b.q = within(b.q, 0.3, 8.0, 1.0);
        }
        self.level = within(self.level, -18.0, 18.0, 0.0);
        self.preset = self.preset.chars().filter(|c| !c.is_control()).take(40).collect();
        if self.bands.is_empty() {
            self.bands = Eq::default().bands;
        }
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coef {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}
impl Coef {
    pub fn new(b: &Band, rate: f64) -> Coef {
        let w = 2.0 * PI * b.f.min(rate * 0.47) / rate;
        let a = 10f64.powf(b.g / 40.0);
        match b.kind.as_str() {
            "low" | "high" => shelf(b.kind == "high", w, a, b.q),
            _ => bell(w, a, b.q),
        }
    }
    /// How much it changes a tone, as a plain ratio.
    #[cfg(test)]
    pub fn at(&self, f: f64, rate: f64) -> f64 {
        let w = 2.0 * PI * f / rate;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let top = (self.b0 + self.b1 * c1 + self.b2 * c2).hypot(self.b1 * s1 + self.b2 * s2);
        top / (1.0 + self.a1 * c1 + self.a2 * c2).hypot(self.a1 * s1 + self.a2 * s2)
    }
}
/// A bell whose shape stays true all the way up. The usual recipe squashes high bells, which is
/// what makes many digital EQs sound harsh up there. (M. Vicanek, "Matched Second Order Digital Filters")
fn bell(w: f64, a: f64, q: f64) -> Coef {
    let gain = a * a;
    let d = 1.0 / (2.0 * a * q);
    let e = (-d * w).exp();
    let a1 = if d <= 1.0 { -2.0 * e * ((1.0 - d * d).sqrt() * w).cos() } else { -2.0 * e * ((d * d - 1.0).sqrt() * w).cosh() };
    let a2 = e * e;
    let (p1, s) = ((w / 2.0).sin().powi(2), 1.0 - (w / 2.0).sin().powi(2));
    let (p0, p2) = (s, 4.0 * s * p1);
    let (n0, n1, n2) = ((1.0 + a1 + a2).powi(2), (1.0 - a1 + a2).powi(2), -4.0 * a2);
    let r1 = (n0 * p0 + n1 * p1 + n2 * p2) * gain * gain;
    let r2 = (-n0 + n1 + 4.0 * (p0 - p1) * n2) * gain * gain;
    let m0 = n0;
    let m2 = (r1 - r2 * p1 - m0) / (4.0 * p1 * p1);
    let m1 = r2 + m0 + 4.0 * (p1 - p0) * m2;
    let (k0, k1) = (m0.max(0.0).sqrt(), m1.max(0.0).sqrt());
    let u = 0.5 * (k0 + k1);
    let b0 = 0.5 * (u + (u * u + m2).max(0.0).sqrt());
    Coef { b0, b1: 0.5 * (k0 - k1), b2: -m2 / (4.0 * b0), a1, a2 }
}
/// The usual shelves (R. Bristow-Johnson's audio EQ cookbook).
fn shelf(high: bool, w: f64, a: f64, q: f64) -> Coef {
    let (c, k) = (w.cos() * if high { -1.0 } else { 1.0 }, 2.0 * a.sqrt() * w.sin() / (2.0 * q));
    let s = if high { -1.0 } else { 1.0 };
    let a0 = (a + 1.0) + (a - 1.0) * c + k;
    Coef {
        b0: a * ((a + 1.0) - (a - 1.0) * c + k) / a0,
        b1: s * 2.0 * a * ((a - 1.0) - (a + 1.0) * c) / a0,
        b2: a * ((a + 1.0) - (a - 1.0) * c - k) / a0,
        a1: s * -2.0 * ((a - 1.0) + (a + 1.0) * c) / a0,
        a2: ((a + 1.0) + (a - 1.0) * c - k) / a0,
    }
}

pub const MOST: usize = 8; // channels
#[derive(Clone)]
struct Chain {
    /// Bands that do nothing are left out, so a flat EQ passes sound through untouched.
    c: Vec<Option<Coef>>,
    z: Vec<[[f64; 2]; MOST]>,
    gain: f64,
}
impl Chain {
    fn new(e: &Eq, rate: f64) -> Chain {
        let c: Vec<_> = e.bands.iter().map(|b| (b.g.abs() > 0.01).then(|| Coef::new(b, rate))).collect();
        Chain { z: vec![[[0.0; 2]; MOST]; c.len()], c, gain: 10f64.powf(e.level / 20.0) }
    }
    #[inline]
    fn run(&mut self, ch: usize, x: f64) -> f64 {
        let mut x = x;
        for (c, z) in self.c.iter().zip(&mut self.z) {
            if let Some(c) = c {
                let z = &mut z[ch];
                let y = c.b0 * x + z[0];
                z[0] = c.b1 * x - c.a1 * y + z[1];
                z[1] = c.b2 * x - c.a2 * y;
                x = y;
            }
        }
        x * self.gain
    }
}
/// Filters that can be changed while sound is going through, without a click: old and new both
/// run for a moment while one fades into the other.
pub struct Filter {
    rate: f64,
    now: Chain,
    next: Option<(Chain, u32)>,
    queued: Option<Eq>,
}
const FADE: u32 = 480;
impl Filter {
    pub fn new(e: &Eq, rate: f64) -> Self {
        Filter { rate, now: Chain::new(e, rate), next: None, queued: None }
    }
    pub fn set(&mut self, e: &Eq) {
        if self.next.is_some() {
            self.queued = Some(e.clone());
            return;
        }
        let mut c = Chain::new(e, self.rate);
        if c.z.len() == self.now.z.len() {
            c.z.clone_from(&self.now.z);
        }
        self.next = Some((c, 0));
    }
    /// `frame` holds one sample for each channel.
    #[inline]
    pub fn run(&mut self, frame: &mut [f64]) {
        let Some((n, at)) = &mut self.next else {
            for (ch, x) in frame.iter_mut().enumerate() {
                *x = self.now.run(ch, *x);
            }
            return;
        };
        let k = *at as f64 / FADE as f64;
        for (ch, x) in frame.iter_mut().enumerate() {
            let (a, b) = (self.now.run(ch, *x), n.run(ch, *x));
            *x = a + (b - a) * k;
        }
        *at += 1;
        if *at >= FADE {
            self.now = self.next.take().unwrap().0;
            if let Some(e) = self.queued.take() {
                self.set(&e);
            }
        }
    }
}

/// Looks two milliseconds ahead and turns down just before a peak would clip. Below that it
/// does nothing at all.
pub struct Limiter {
    n: usize,
    ch: usize,
    wait: VecDeque<f64>,
    least: VecDeque<(u64, f64)>,
    last: VecDeque<f64>,
    sum: f64,
    now: f64,
    t: u64,
    back: f64,
}
const CEIL: f64 = 0.985;
impl Limiter {
    pub fn new(rate: f64, ch: usize) -> Self {
        let n = (rate * 0.002) as usize;
        Limiter { n, ch, wait: VecDeque::from(vec![0.0; (n - 1) * ch]), least: VecDeque::new(), last: VecDeque::from(vec![1.0; n]), sum: n as f64, now: 1.0, t: 0, back: 1.0 - (-1.0 / (rate * 0.09)).exp() }
    }
    #[inline]
    pub fn run(&mut self, frame: &mut [f64]) {
        let peak = frame.iter().fold(0f64, |m, x| m.max(x.abs()));
        let want = if peak > CEIL { CEIL / peak } else { 1.0 };
        while self.least.back().is_some_and(|b| b.1 >= want) {
            self.least.pop_back();
        }
        self.least.push_back((self.t, want));
        if self.least.front().is_some_and(|f| f.0 + self.n as u64 <= self.t) {
            self.least.pop_front();
        }
        self.t += 1;
        let hold = self.least.front().map(|f| f.1).unwrap_or(1.0);
        self.now = if hold < self.now { hold } else { self.now + (hold - self.now) * self.back };
        if self.now > 0.99999 {
            self.now = 1.0;
        }
        self.sum += self.now - self.last.pop_front().unwrap();
        self.last.push_back(self.now);
        if self.now == 1.0 && self.last.front() == Some(&1.0) && (self.sum - self.n as f64).abs() < 1e-6 {
            self.sum = self.n as f64; // no leftovers from rounding
        }
        let g = self.sum / self.n as f64;
        self.wait.extend(frame.iter());
        for x in frame.iter_mut().take(self.ch) {
            *x = self.wait.pop_front().unwrap() * g;
        }
    }
}

const TAPS: usize = 32;
const PHASES: usize = 256;
/// Sound waiting to be played. What comes in and what goes out run on different clocks that
/// drift apart by a few samples a second, so it's read a hair faster or slower when needed.
/// While they agree, samples come out exactly as they went in.
pub struct Ring {
    ch: usize,
    buf: Vec<f32>,
    cap: usize,
    /// Frames written and read since the start.
    w: u64,
    r: f64,
    pub target: f64,
    level: f64,
    ratio: f64,
    fixing: bool,
    pub filling: bool,
    table: Vec<[f32; TAPS]>,
    pub dry: u32,
    /// Frames missed since it ran out.
    missed: u64,
    /// How much more to keep waiting after a hiccup, and the most it may become.
    pub grow: f64,
    pub most: f64,
}
impl Ring {
    pub fn new(ch: usize, target: f64) -> Self {
        let cap = 1 << 15;
        let i0 = |x: f64| (1..25).fold((1.0, 1.0), |(s, t), k| { let t = t * (x / 2.0 / k as f64).powi(2); (s + t, t) }).0;
        let table = (0..=PHASES)
            .map(|p| {
                let mut row = [0f32; TAPS];
                for (i, v) in row.iter_mut().enumerate() {
                    let x = i as f64 - (TAPS as f64 / 2.0 - 1.0) - p as f64 / PHASES as f64;
                    let s = if x.abs() < 1e-9 { 1.0 } else { (PI * x).sin() / (PI * x) };
                    let k = (x / (TAPS as f64 / 2.0)).abs().min(1.0);
                    *v = (s * i0(9.0 * (1.0 - k * k).sqrt()) / i0(9.0)) as f32;
                }
                if p == 0 || p == PHASES {
                    row.iter_mut().for_each(|v| *v = v.round()); // a whole step: just the sample itself
                }
                row
            })
            .collect();
        Ring { ch, buf: vec![0.0; cap * ch], cap, w: TAPS as u64, r: TAPS as f64, target, level: target, ratio: 1.0, fixing: false, filling: true, table, dry: 0, missed: 0, grow: 0.0, most: target }
    }
    pub fn len(&self) -> f64 {
        self.w as f64 - self.r
    }
    pub fn push(&mut self, frames: impl Iterator<Item = f32>) {
        let mut at = (self.w as usize % self.cap) * self.ch;
        let mut n = 0;
        for x in frames {
            self.buf[at] = x;
            at += 1;
            n += 1;
            if at == self.buf.len() {
                at = 0;
            }
        }
        self.w += (n / self.ch) as u64;
        // A long hiccup left too much waiting: skip ahead rather than stay late for good.
        if self.len() > self.target + 6000.0 {
            self.r = (self.w as f64 - self.target).floor();
        }
    }
    /// Once for every block played, with its length in frames.
    pub fn steer(&mut self, frames: f64) {
        self.level += (self.len() - self.level) * (frames / 40000.0).min(0.5);
        let off = (self.level - self.target) / self.target;
        self.fixing = if self.fixing { off.abs() > 0.08 } else { off.abs() > 0.4 };
        self.ratio = if self.fixing { 1.0 + (off * 0.004).clamp(-0.003, 0.003) } else { 1.0 };
        if !self.fixing && self.r.fract() != 0.0 {
            // Glide onto a whole sample, then stay on it.
            let left = 1.0 - self.r.fract();
            self.ratio = 1.0 + (left / frames).min(0.001);
        }
    }
    /// One frame, or false when there's nothing to play yet.
    #[inline]
    pub fn pull(&mut self, out: &mut [f64]) -> bool {
        let half = (TAPS / 2) as f64;
        if self.filling {
            self.missed += 1;
            // Back so soon? Then the app didn't stop: too little was waiting. Wait for more.
            if self.dry > 0 && self.missed < 4800 && self.len() >= self.target && self.target < self.most {
                self.target = (self.target + self.grow).min(self.most);
                self.missed = 4800;
            }
            if self.len() < self.target {
                return false;
            }
            self.filling = false;
            self.r = (self.w as f64 - self.target).floor();
            self.level = self.target;
        }
        if self.len() < half + 1.0 {
            self.filling = true;
            self.missed = 0;
            self.dry += 1;
            return false;
        }
        let at = self.r.floor();
        let mut part = self.r - at;
        if part < 1e-7 || part > 1.0 - 1e-7 {
            part = part.round();
        }
        let at = at as u64;
        if part == 0.0 {
            let i = (at as usize % self.cap) * self.ch;
            for (ch, o) in out.iter_mut().enumerate() {
                *o = self.buf[i + ch] as f64;
            }
        } else {
            let p = part * PHASES as f64;
            let (i, k) = (p as usize, p.fract() as f32);
            let (a, b) = (&self.table[i.min(PHASES)], &self.table[(i + 1).min(PHASES)]);
            out.iter_mut().for_each(|o| *o = 0.0);
            for t in 0..TAPS {
                let c = (a[t] + (b[t] - a[t]) * k) as f64;
                let j = ((at + 1 + t as u64 - half as u64) as usize % self.cap) * self.ch;
                for (ch, o) in out.iter_mut().enumerate() {
                    *o += self.buf[j + ch] as f64 * c;
                }
            }
        }
        self.r += self.ratio;
        if (self.r - self.r.round()).abs() < 1e-6 {
            self.r = self.r.round();
        }
        true
    }
}

/// Loudness from low to high, for drawing: 0 to 1 for each step.
pub fn spectrum(x: &[f32], rate: f64, steps: usize) -> Vec<f32> {
    let n = x.len().next_power_of_two() >> usize::from(!x.len().is_power_of_two());
    if n < 64 {
        return vec![0.0; steps];
    }
    let mut re: Vec<f64> = (0..n).map(|i| x[i] as f64 * (0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos())).collect();
    let mut im = vec![0f64; n];
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if j > i {
            re.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let (wr, wi) = ((2.0 * PI / len as f64).cos(), -(2.0 * PI / len as f64).sin());
        for s in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0, 0.0);
            for k in s..s + len / 2 {
                let (br, bi) = (re[k + len / 2] * cr - im[k + len / 2] * ci, re[k + len / 2] * ci + im[k + len / 2] * cr);
                (re[k + len / 2], im[k + len / 2]) = (re[k] - br, im[k] - bi);
                (re[k], im[k]) = (re[k] + br, im[k] + bi);
                (cr, ci) = (cr * wr - ci * wi, cr * wi + ci * wr);
            }
        }
        len *= 2;
    }
    let mag = |b: f64| {
        let (i, k) = (b.floor() as usize, b.fract());
        let m = |i: usize| re[i.min(n / 2)].hypot(im[i.min(n / 2)]) * 4.0 / n as f64;
        m(i) * (1.0 - k) + m(i + 1) * k
    };
    (0..steps)
        .map(|s| {
            let f = |s: f64| 20.0 * 1000f64.powf(s / (steps - 1) as f64);
            let (a, b) = (f(s as f64 - 0.5) * n as f64 / rate, f(s as f64 + 0.5) * n as f64 / rate);
            let mut m = mag((a + b) / 2.0);
            let (mut i, end) = (a.ceil(), b.min(n as f64 / 2.0));
            while i <= end {
                m = m.max(mag(i));
                i += 1.0;
            }
            // Highs carry less energy in nearly all sound, so they get a little lift to be seen.
            let db = 20.0 * (m + 1e-9).log10() + 3.0 * ((a + b) / 2.0 * rate / n as f64 / 1000.0).max(0.02).log2();
            ((db + 72.0) / 72.0).clamp(0.0, 1.0) as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn band(kind: &str, f: f64, g: f64, q: f64) -> Band {
        Band { kind: kind.into(), f, g, q }
    }
    fn db(x: f64) -> f64 {
        20.0 * x.log10()
    }
    /// What a perfect, analog bell does.
    fn ideal(b: &Band, f: f64) -> f64 {
        let (a, x) = (10f64.powf(b.g / 40.0), f / b.f);
        let r = (1.0 - x * x).powi(2);
        ((r + (x * a / b.q).powi(2)) / (r + (x / (a * b.q)).powi(2))).sqrt()
    }
    #[test]
    fn bells_are_true_to_shape() {
        for (f, g, q) in [(60.0, 6.0, 1.0), (1000.0, -9.0, 2.0), (4500.0, 12.0, 0.7), (9000.0, 6.0, 1.0), (14000.0, -6.0, 1.4), (100.0, 18.0, 8.0)] {
            let b = band("bell", f, g, q);
            let c = Coef::new(&b, 48000.0);
            assert!((db(c.at(f, 48000.0)) - g).abs() < 0.15, "{f} {g}: {}", db(c.at(f, 48000.0)));
            for t in [30.0, 100.0, 400.0, 1500.0, 5000.0, 10000.0, 16000.0] {
                let off = db(c.at(t, 48000.0)) - db(ideal(&b, t));
                assert!(off.abs() < 1.1, "bell {f} {g} {q} at {t}: off by {off}");
            }
        }
    }
    #[test]
    fn shelves_reach_their_level() {
        let (l, h) = (Coef::new(&band("low", 100.0, 6.0, 0.7), 48000.0), Coef::new(&band("high", 8000.0, -6.0, 0.7), 48000.0));
        assert!((db(l.at(20.0, 48000.0)) - 6.0).abs() < 0.3 && db(l.at(2000.0, 48000.0)).abs() < 0.1);
        assert!((db(h.at(20000.0, 48000.0)) + 6.0).abs() < 0.3 && db(h.at(500.0, 48000.0)).abs() < 0.1);
    }
    #[test]
    fn flat_changes_nothing_and_odd_values_are_tamed() {
        let mut f = Filter::new(&Eq::default(), 48000.0);
        for i in 0..500 {
            let mut x = [(i as f64 * 0.1).sin(), -0.25];
            let was = x;
            f.run(&mut x);
            assert_eq!(x, was);
        }
        let e = Eq { bands: vec![band("??", f64::NAN, 900.0, 0.0)], level: f64::INFINITY, ..Eq::default() }.sane();
        assert_eq!((e.bands[0].clone(), e.level), (band("bell", 1000.0, 18.0, 0.3), 0.0));
        assert_eq!(Eq { bands: vec![], ..Eq::default() }.sane().bands.len(), 6);
    }
    #[test]
    fn changing_it_never_clicks() {
        let mut e = Eq::default();
        let mut f = Filter::new(&e, 48000.0);
        let (mut last, mut worst) = (0.0f64, 0.0f64);
        for i in 0..48000 {
            if i % 700 == 0 {
                let g = if i % 1400 == 0 { 12.0 } else { -12.0 };
                e.bands.iter_mut().for_each(|b| b.g = g);
                f.set(&e);
            }
            let mut x = [(i as f64 * 2.0 * PI * 200.0 / 48000.0).sin() * 0.1];
            f.run(&mut x);
            if i > 0 {
                worst = worst.max((x[0] - last).abs());
            }
            last = x[0];
        }
        // The steepest this tone gets with every band all the way up, and no more than a bit over.
        assert!(worst < 0.1 * 16.0 * 2.0 * PI * 200.0 / 48000.0 * 1.6, "{worst}");
    }
    #[test]
    fn never_clips_and_leaves_the_rest_alone() {
        let mut l = Limiter::new(48000.0, 2);
        let d = l.n - 1;
        let sig = |i: usize| if i < 5000 || i > 60000 { (i as f64 * 0.05).sin() * 0.5 } else { (i as f64 * 0.05).sin() * if i % 1000 < 40 { 6.0 } else { 0.9 } };
        for i in 0..200_000 {
            let mut x = [sig(i), -sig(i)];
            l.run(&mut x);
            assert!(x[0].abs() <= CEIL + 1e-9, "{i}: {}", x[0]);
            if (d..4900).contains(&i) || i > 150_000 {
                assert_eq!(x[0], sig(i - d), "{i}");
            }
        }
    }
    #[test]
    fn keeps_two_clocks_together() {
        for drift in [0.0, 1.0003, 0.9997] {
            let mut r = Ring::new(1, 960.0);
            let (mut wrote, mut i, mut owed, mut worst, mut last) = (0u64, 0u64, 0.0, 0f64, 0f64);
            let tone = |i: u64| ((i as f64 * 2.0 * PI * 441.0 / 48000.0).sin() * 0.5) as f32;
            for _ in 0..60_000 {
                owed += 480.0 * if drift == 0.0 { 1.0 } else { drift };
                let n = owed as u64;
                owed -= n as f64;
                r.push((wrote..wrote + n).map(tone));
                wrote += n;
                r.steer(480.0);
                for _ in 0..480 {
                    let mut x = [0.0];
                    if r.pull(&mut x) {
                        i += 1;
                        if i > 1 {
                            worst = worst.max((x[0] - last).abs());
                        }
                        last = x[0];
                    }
                }
            }
            assert_eq!(r.dry, 0, "{drift}");
            assert!(r.len() > 300.0 && r.len() < 2400.0, "{drift}: {}", r.len());
            // A smooth tone stays smooth: no jumps anywhere.
            assert!(worst < 0.5 * 2.0 * PI * 441.0 / 48000.0 * 1.05, "{drift}: {worst}");
        }
    }
    #[test]
    fn learns_how_much_to_keep() {
        // Sound that comes in bigger, uneven lumps than expected.
        let mut r = Ring::new(1, 960.0);
        (r.grow, r.most) = (480.0, 2880.0);
        let mut late = 0;
        for b in 0..4000 {
            if b % 4 == 0 {
                r.push(std::iter::repeat_n(0.5, 1920));
            }
            r.steer(480.0);
            for _ in 0..480 {
                let was = r.dry;
                r.pull(&mut [0.0]);
                late += u32::from(r.dry > was && b > 200);
            }
        }
        assert!(late == 0 && r.dry < 6 && r.target > 960.0, "{late} {} {}", r.dry, r.target);
        // Stopping for a while is not a hiccup.
        let t = r.target;
        (0..30_000).for_each(|_| { r.pull(&mut [0.0]); });
        r.push(std::iter::repeat_n(0.5, 4000));
        r.pull(&mut [0.0]);
        assert_eq!(r.target, t);
    }
    #[test]
    fn exact_when_clocks_agree() {
        let mut r = Ring::new(2, 480.0);
        let v = |i: u64, ch: u64| ((i * 7919 + ch * 31) % 1000) as f32 / 1000.0;
        r.push((0..960u64).flat_map(|i| [v(i, 0), v(i, 1)]));
        r.steer(480.0);
        let mut x = [0.0; 2];
        for i in 0..400u64 {
            assert!(r.pull(&mut x));
            assert_eq!((x[0] as f32, x[1] as f32), (v(480 + i, 0), v(480 + i, 1)));
        }
    }
    #[test]
    fn sees_a_tone() {
        let x: Vec<f32> = (0..2048).map(|i| (i as f64 * 2.0 * PI * 1000.0 / 48000.0).sin() as f32).collect();
        let s = spectrum(&x, 48000.0, 64);
        let top = (0..64).max_by(|a, b| s[*a].total_cmp(&s[*b])).unwrap();
        let f = 20.0 * 1000f64.powf(top as f64 / 63.0);
        assert!((800.0..1250.0).contains(&f) && s[top] > 0.9 && s[5] < 0.35, "{f} {s:?}");
        assert!(spectrum(&[0.0; 2048], 48000.0, 64).iter().all(|v| *v == 0.0));
    }
}
