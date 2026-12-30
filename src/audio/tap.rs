//! One app's sound, taken before it reaches the speakers, put through its EQ and played by
//! Frosty instead. Windows has offered this since version 2004 (May 2020). Nothing is put into
//! the app and no driver is needed: the app's own volume is turned right down while its EQ is
//! on, and put back afterwards.
use super::dsp::{Eq, Filter, Limiter, Ring, MOST};
use super::{owed, owe};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering::*};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{implement, w, Interface, IUnknown, Ref, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VT_BLOB;

/// An app's own volume while Frosty plays its sound: too quiet to hear, but still there for
/// PCs where Windows only hands over what's left after the volume.
pub const HUSH: f32 = 0.001;
pub const NEAR: f32 = HUSH * 2.0;
pub const SCOPE: usize = 2048;

/// Does Windows take an app's sound before or after the app's volume? It's the same for every
/// app on a PC but not on every PC, so it's found out the first time and remembered.
/// 0 not known yet, 1 before, 2 after.
pub static ORDER: AtomicU8 = AtomicU8::new(0);

#[derive(Clone)]
pub struct Knob(pub ISimpleAudioVolume);
// The audio service's objects may be used from any thread that has joined COM's free one, and
// every thread here has.
unsafe impl Send for Knob {}
unsafe impl Sync for Knob {}
impl Knob {
    pub fn get(&self) -> Option<f32> {
        unsafe { self.0.GetMasterVolume().ok() }
    }
    pub fn set(&self, v: f32) -> bool {
        unsafe { self.0.SetMasterVolume(v.clamp(0.0, 1.0), std::ptr::null()).is_ok() }
    }
}

/// What the mixer and the sound thread share about one app.
pub struct Live {
    pub key: String,
    pub name: String,
    pub pid: u32,
    pub device: String,
    pub stop: AtomicBool,
    pub vol: AtomicU32,
    pub muted: AtomicBool,
    pub peak: AtomicU32,
    /// 0 waiting for sound, 1 working, 2 over.
    pub stage: AtomicU8,
    pub why: Mutex<String>,
    pub knobs: Mutex<Vec<Knob>>,
    /// How loud Windows says the app is, by the mixer's last look.
    pub meter: AtomicU32,
    pub eq: Mutex<Option<Eq>>,
    pub looked: AtomicBool,
    pub scope: Mutex<(Vec<f32>, usize, f64)>,
    pub delay: AtomicU32,
}
pub fn put(a: &AtomicU32, v: f32) {
    a.store(v.to_bits(), Relaxed)
}
pub fn see(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Relaxed))
}
impl Live {
    pub fn new(key: &str, name: &str, pid: u32, device: &str, eq: &Eq, knobs: Vec<Knob>) -> Arc<Live> {
        let vol = knobs.iter().filter_map(|k| k.get()).filter(|v| *v > NEAR).fold(0f32, f32::max);
        let vol = if vol > NEAR { vol } else { owed(key).unwrap_or(1.0) };
        Arc::new(Live {
            key: key.into(), name: name.into(), pid, device: device.into(), stop: false.into(), vol: vol.to_bits().into(), muted: false.into(), peak: 0.into(), stage: 0.into(), why: Mutex::default(),
            knobs: Mutex::new(knobs), meter: 0.into(), eq: Mutex::new(Some(eq.clone())), looked: false.into(), scope: Mutex::new((vec![0.0; SCOPE], 0, 48000.0)), delay: 0.into(),
        })
    }
    /// Turns the app itself right down, remembering first how loud it was.
    pub fn hush(&self) {
        let now: Vec<f32> = self.knobs.lock().unwrap().iter().filter_map(|k| k.get()).collect();
        if !now.is_empty() && now.iter().all(|v| *v > NEAR) {
            put(&self.vol, now.iter().copied().fold(0.0, f32::max)); // as loud as it is right now
        }
        owe(&self.key, see(&self.vol));
        for k in self.knobs.lock().unwrap().iter() {
            if k.get().is_some_and(|v| (v - HUSH).abs() > HUSH * 0.1) {
                k.set(HUSH);
            }
        }
    }
    pub fn give_back(&self) {
        let v = see(&self.vol);
        for k in self.knobs.lock().unwrap().iter() {
            if k.get().is_none_or(|now| now <= NEAR) {
                k.set(v);
            }
        }
    }
}

// ---------- opening ----------

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(mpsc::Sender<()>);
impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}
const FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
fn format(rate: u32, ch: u16, mask: u32) -> WAVEFORMATEXTENSIBLE {
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX { wFormatTag: 0xFFFE, nChannels: ch, nSamplesPerSec: rate, nAvgBytesPerSec: rate * ch as u32 * 4, nBlockAlign: ch * 4, wBitsPerSample: 32, cbSize: 22 },
        Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: 32 },
        dwChannelMask: mask,
        SubFormat: FLOAT,
    }
}
struct Event(HANDLE);
impl Event {
    fn new() -> windows::core::Result<Event> {
        unsafe { CreateEventW(None, false, false, PCWSTR::null()).map(Event) }
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
struct Ear {
    client: IAudioClient,
    get: IAudioCaptureClient,
    ev: Event,
}
/// For the live test: hears the microphone in place of an app.
#[cfg(test)]
fn listen_mic(f: &WAVEFORMATEXTENSIBLE) -> windows::core::Result<Ear> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let client: IAudioClient = all.GetDefaultAudioEndpoint(eCapture, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, 200_000, 0, &f.Format, None)?;
        let ev = Event::new()?;
        client.SetEventHandle(ev.0)?;
        let get = client.GetService()?;
        client.Start()?;
        Ok(Ear { client, get, ev })
    }
}
/// Everything one program and the ones it started are playing.
fn listen(pid: u32, f: &WAVEFORMATEXTENSIBLE) -> windows::core::Result<Ear> {
    #[cfg(test)]
    if pid == 0 {
        return listen_mic(f);
    }
    unsafe {
        let mut p = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 { ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: pid, ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE } },
        };
        // Only points at `p`, so it must not be cleaned up as if it owned it.
        let mut v = std::mem::ManuallyDrop::new(PROPVARIANT::default());
        let inner = &mut v.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob = BLOB { cbSize: std::mem::size_of_val(&p) as u32, pBlobData: &mut p as *mut _ as *mut u8 };
        let (tx, rx) = mpsc::channel();
        let done: IActivateAudioInterfaceCompletionHandler = Done(tx).into();
        let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*v), &done)?;
        rx.recv_timeout(Duration::from_secs(4)).map_err(|_| windows::core::Error::from(E_FAIL))?;
        let (mut hr, mut got): (HRESULT, Option<IUnknown>) = (E_FAIL, None);
        op.GetActivateResult(&mut hr, &mut got)?;
        hr.ok()?;
        let client: IAudioClient = got.ok_or(E_FAIL)?.cast()?;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK, 200_000, 0, &f.Format, None)?;
        let ev = Event::new()?;
        client.SetEventHandle(ev.0)?;
        let get = client.GetService()?;
        client.Start()?;
        Ok(Ear { client, get, ev })
    }
}
struct Mouth {
    client: IAudioClient,
    put: IAudioRenderClient,
    ev: Event,
    size: u32,
}
fn speak(d: &IMMDevice, f: &WAVEFORMATEXTENSIBLE, hns: i64, name: &str) -> windows::core::Result<Mouth> {
    unsafe {
        let client: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | AUDCLNT_STREAMFLAGS_NOPERSIST;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, hns, 0, &f.Format, None)?;
        let ev = Event::new()?;
        client.SetEventHandle(ev.0)?;
        if let Ok(c) = client.GetService::<IAudioSessionControl>() {
            let _ = c.SetDisplayName(&HSTRING::from(name), std::ptr::null());
        }
        let m = Mouth { put: client.GetService()?, size: client.GetBufferSize()?, client, ev };
        // Starts with silence already in place.
        m.put.GetBuffer(m.size)?;
        m.put.ReleaseBuffer(m.size, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
        m.client.Start()?;
        Ok(m)
    }
}

// ---------- running ----------

/// Works out how to play what was heard. No Windows in here, so every awkward case is tested.
pub struct Judge {
    step: Step,
    rate: f64,
    /// Frames since the app was turned down.
    since: f64,
    loud: f32,
    heard: f32,
    pub fails: u32,
}
#[derive(Debug, PartialEq, Clone, Copy)]
enum Step {
    /// The app plays as usual while Frosty makes sure it can hear it.
    Listen,
    /// Turned down for the first time ever: did that change what's heard?
    Compare,
    Play,
}
#[derive(Debug, PartialEq)]
pub enum Do {
    Nothing,
    /// Turn the app down; from now on this is where its sound comes from.
    Hush,
    /// Put the app's volume back and start over.
    Undo,
    /// It's loud although it should be turned down: someone changed its volume, or it was
    /// taken before the volume after all.
    Check,
}
const SURE: f32 = 0.012;
impl Judge {
    pub fn new(rate: f64) -> Self {
        Judge { step: Step::Listen, rate, since: 0.0, loud: 0.0, heard: 0.0, fails: 0 }
    }
    pub fn playing(&self) -> bool {
        self.step != Step::Listen
    }
    pub fn again(&mut self) {
        (self.since, self.heard) = (0.0, 0.0);
    }
    /// `peak` of the newest block, `frames` long. Changes `order` when it's found out.
    pub fn block(&mut self, peak: f32, frames: f64, order: &mut u8) -> Do {
        self.since += frames / self.rate;
        match self.step {
            Step::Listen => {
                self.loud = peak.max(self.loud * 0.9);
                // Knowing the order already, any sound at all will do.
                if peak > if *order == 0 { SURE } else { 1e-5 } {
                    self.step = if *order == 0 { Step::Compare } else { Step::Play };
                    self.again();
                    return Do::Hush;
                }
            }
            Step::Compare => {
                // The change takes a moment to come through.
                if self.since > 0.12 {
                    self.heard = self.heard.max(peak);
                }
                if self.since > 0.32 && self.heard > 0.0 {
                    *order = if self.heard < self.loud * 0.03 { 2 } else { 1 };
                    self.step = Step::Play;
                    self.since = 0.12; // no need to wait again
                } else if self.since > 1.2 {
                    // Went quiet just then. Try again when it's back.
                    self.fails += 1;
                    (self.step, self.loud) = (Step::Listen, 0.0);
                    return Do::Undo;
                }
            }
            Step::Play => {
                if *order == 2 && peak > HUSH * 3.0 && self.since > 0.15 {
                    return Do::Check;
                }
            }
        }
        Do::Nothing
    }
    /// How much louder to play it so it's as it was.
    pub fn gain(&self, peak: f32, order: u8) -> f64 {
        match (self.step, order) {
            (Step::Play, _) if self.since < 0.05 => 0.0, // what's coming in is still from before
            (Step::Play, 2) if peak > HUSH * 3.0 => 0.0,
            (Step::Play, 2) => 1.0 / HUSH as f64,
            (Step::Play, _) => 1.0,
            _ => 0.0,
        }
    }
}

pub fn start(l: Arc<Live>, delay: &str) {
    let hns = match delay {
        "quick" => 0,
        "safe" => 600_000,
        _ => 300_000,
    };
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&l, hns)));
        l.give_back();
        put(&l.peak, 0.0);
        let why = match r {
            Ok(Ok(())) => String::new(),
            Ok(Err(e)) => e,
            Err(_) => "It stopped unexpectedly.".into(),
        };
        crate::log!("eq", "{} finished{}{}", l.name, if why.is_empty() { "" } else { ": " }, why);
        *l.why.lock().unwrap() = why;
        l.stage.store(2, Release);
        unsafe { CoUninitialize() };
    });
}
fn run(l: &Live, hns: i64) -> Result<(), String> {
    let bad = |what: &'static str| move |e: windows::core::Error| format!("{what} ({:#010x})", e.code().0);
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(bad("Windows' sound service didn't answer"))?;
        let dev = all.GetDevice(&HSTRING::from(&l.device)).map_err(bad("Its output is gone"))?;
        let probe: IAudioClient = dev.Activate(CLSCTX_ALL, None).map_err(bad("Its output is gone"))?;
        let mix = probe.GetMixFormat().map_err(bad("Its output is gone"))?;
        let m = std::ptr::read_unaligned(mix);
        let (rate, mut ch) = (m.nSamplesPerSec, m.nChannels.clamp(1, MOST as u16));
        let mut mask = if m.wFormatTag == 0xFFFE { std::ptr::read_unaligned(mix as *const WAVEFORMATEXTENSIBLE).dwChannelMask } else { 0 };
        CoTaskMemFree(Some(mix as *const _));
        if mask == 0 || mask.count_ones() != ch as u32 {
            (ch, mask) = (2, 3);
        }
        let mut f = format(rate, ch, mask);
        let ear = listen(l.pid, &f).or_else(|_| {
            f = format(rate, 2, 3);
            listen(l.pid, &f)
        });
        let ear = ear.map_err(|e| {
            crate::log!("eq", "Windows wouldn't share {}'s sound: {e:?}", l.name);
            "Windows wouldn't share its sound".to_string()
        })?;
        let mouth = speak(&dev, &f, hns, &format!("{} (EQ)", l.name)).map_err(bad("Its output can't be used"))?;
        let ch = f.Format.nChannels as usize;
        let rate = rate as f64;
        let period = rate * 0.01;
        let e = l.eq.lock().unwrap().take().unwrap_or_default();
        let (mut filter, mut limit) = (Filter::new(&e, rate), Limiter::new(rate, ch));
        let mut ring = Ring::new(ch, period * if hns == 0 { 1.6 } else if hns > 400_000 { 3.5 } else { 2.2 });
        (ring.grow, ring.most) = (period, period * 7.0);
        let late = |ring: &Ring| ((ring.target + mouth.size as f64) / rate * 1000.0 + 12.0) as u32;
        let mut judge = Judge::new(rate);
        let mut task = 0;
        let _ = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task);
        l.delay.store(late(&ring), Relaxed);
        l.scope.lock().unwrap().2 = rate;
        crate::log!("eq", "{} (pid {}): {} Hz, {ch} channels, playing back {} frames at a time, order {}", l.name, l.pid, rate, mouth.size, ORDER.load(Relaxed));

        let (mut fade, mut unheard, mut frame) = (0f64, Instant::now(), [0f64; MOST]);
        let mut volume = see(&l.vol) as f64;
        let (mut gone, mut starved, mut played) = (false, 0u32, 0u64);
        loop {
            if l.stop.load(Relaxed) {
                // Fade out before handing back, so there's no click.
                gone = true;
            }
            if let Some(e) = l.eq.lock().unwrap().take() {
                filter.set(&e);
            }
            let got = WaitForMultipleObjects(&[ear.ev.0, mouth.ev.0], false, 200);
            // ---- in ----
            while ear.get.GetNextPacketSize().map_err(bad("Its sound stopped coming"))? > 0 {
                let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
                ear.get.GetBuffer(&mut p, &mut n, &mut flags, None, None).map_err(bad("Its sound stopped coming"))?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null();
                let x: &[f32] = if silent { &[] } else { std::slice::from_raw_parts(p as *const f32, n as usize * ch) };
                let peak = x.iter().fold(0f32, |m, v| if v.is_finite() { m.max(v.abs()) } else { m });
                if peak > 0.0 {
                    unheard = Instant::now();
                }
                let mut order = ORDER.load(Relaxed);
                let was = order;
                let what = judge.block(peak, n as f64, &mut order);
                if order != was {
                    super::learned(order);
                }
                match what {
                    Do::Hush => {
                        l.hush();
                        l.stage.store(1, Relaxed);
                    }
                    Do::Undo => {
                        l.give_back();
                        l.stage.store(0, Relaxed);
                    }
                    Do::Check => {
                        let now = l.knobs.lock().unwrap().iter().filter_map(|k| k.get()).fold(0f32, f32::max);
                        if now > NEAR {
                            put(&l.vol, now); // someone moved it in Windows' own mixer
                            l.hush();
                        } else {
                            crate::log!("eq", "{} is loud while turned down, so it's taken before the volume", l.name);
                            super::learned(1);
                        }
                        judge.again();
                    }
                    Do::Nothing => {}
                }
                if judge.playing() {
                    let g = judge.gain(peak, ORDER.load(Relaxed)) as f32;
                    if silent || g == 0.0 {
                        ring.push(std::iter::repeat_n(0f32, n as usize * ch));
                    } else {
                        ring.push(x.iter().map(|v| if v.is_finite() { v * g } else { 0.0 }));
                    }
                }
                ear.get.ReleaseBuffer(n).map_err(bad("Its sound stopped coming"))?;
            }
            // Windows says it's playing, but nothing arrives: some setups just don't share it.
            if see(&l.meter) < 0.01 {
                unheard = Instant::now().max(unheard);
            }
            if !judge.playing() && unheard.elapsed() > Duration::from_millis(3500) || judge.fails > 2 {
                return Err("Its sound couldn't be reached".into());
            }
            // ---- out ----
            let room = mouth.size.saturating_sub(mouth.client.GetCurrentPadding().map_err(bad("Its output is gone"))?);
            if got.0 == WAIT_OBJECT_0.0 && room < mouth.size / 3 {
                continue;
            }
            // Nothing left to play means this thread was woken too late.
            if room == mouth.size && played > 48000 {
                starved += 1;
            }
            played += room as u64;
            if room > 0 {
                let p = mouth.put.GetBuffer(room).map_err(bad("Its output is gone"))? as *mut f32;
                let out = std::slice::from_raw_parts_mut(p, room as usize * ch);
                ring.steer(room as f64);
                let want = if l.muted.load(Relaxed) { 0.0 } else { see(&l.vol) as f64 };
                let mut peak = 0f64;
                let mut sc = l.looked.load(Relaxed).then(|| l.scope.lock().unwrap());
                for o in out.chunks_exact_mut(ch) {
                    let x = &mut frame[..ch];
                    let on = judge.playing() && ring.pull(x);
                    if !on {
                        x.fill(0.0);
                    }
                    fade = if on && !gone { (fade + 1.0 / 480.0).min(1.0) } else if on { (fade - 1.0 / 240.0).max(0.0) } else { 0.0 };
                    volume += (want - volume) * 0.004;
                    if (want - volume).abs() < 1e-5 {
                        volume = want;
                    }
                    filter.run(x);
                    if let Some(s) = &mut sc {
                        let i = s.1;
                        s.0[i] = (x.iter().sum::<f64>() / ch as f64) as f32;
                        s.1 = (i + 1) % SCOPE;
                    }
                    x.iter_mut().for_each(|v| *v *= volume * fade);
                    limit.run(x);
                    for (o, v) in o.iter_mut().zip(x.iter()) {
                        *o = *v as f32;
                        peak = peak.max(v.abs());
                    }
                }
                drop(sc);
                l.delay.store(late(&ring), Relaxed);
                mouth.put.ReleaseBuffer(room, 0).map_err(bad("Its output is gone"))?;
                put(&l.peak, (peak as f32).max(see(&l.peak) * 0.86));
            }
            if gone && (fade == 0.0 || !judge.playing()) {
                break;
            }
        }
        if ring.dry + starved > 0 {
            crate::log!("eq", "{} ran out of sound {} times and was late {starved} times, keeping {:.0} ms ready", l.name, ring.dry, ring.target / rate * 1000.0);
        }
        #[cfg(test)]
        println!("LIVE dry {} starved {starved} target {}", ring.dry, ring.target);
        let _ = mouth.client.Stop();
        let _ = ear.client.Stop();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Plays an app through the judge. `after`: Windows takes the sound after the volume.
    struct Pc {
        after: bool,
        vol: f32,
        order: u8,
        j: Judge,
        out: Vec<f64>,
        /// Volume changes reach the sound a little later.
        late: std::collections::VecDeque<f32>,
        checks: u32,
    }
    impl Pc {
        fn new(after: bool, order: u8) -> Pc {
            Pc { after, vol: 1.0, order, j: Judge::new(48000.0), out: vec![], late: vec![1.0; 3].into(), checks: 0 }
        }
        fn play(&mut self, x: f32) {
            self.late.push_back(self.vol);
            let v = self.late.pop_front().unwrap();
            let raw = if self.after { x * v } else { x };
            match self.j.block(raw, 480.0, &mut self.order) {
                Do::Hush => self.vol = HUSH,
                Do::Undo => self.vol = 1.0,
                Do::Check => {
                    self.checks += 1;
                    if self.vol > NEAR { self.vol = HUSH } else { self.order = 1 }
                    self.j.again();
                }
                Do::Nothing => {}
            }
            // What you hear: the app itself, plus Frosty.
            let ours = if self.j.playing() { raw as f64 * self.j.gain(raw, self.order) } else { 0.0 };
            self.out.push((x * v) as f64 + ours);
        }
        fn end(&self) -> f64 {
            *self.out.last().unwrap()
        }
    }
    #[test]
    fn finds_out_the_order_either_way() {
        for after in [true, false] {
            let mut p = Pc::new(after, 0);
            (0..100).for_each(|i| p.play(0.3 + (i % 5) as f32 * 0.02));
            assert_eq!(p.order, if after { 2 } else { 1 });
            assert!((p.end() - 0.38).abs() < 0.01, "{after}: {}", p.end());
            assert!(p.out.iter().all(|v| *v < 0.4), "never louder than the app");
        }
    }
    #[test]
    fn remembers_the_order() {
        for (after, order) in [(true, 2), (false, 1)] {
            let mut p = Pc::new(after, order);
            (0..30).for_each(|_| p.play(0.5));
            assert!((p.end() - 0.5).abs() < 0.01);
            // Back within a tenth of a second.
            assert!(p.out[12..].iter().all(|v| (*v - 0.5).abs() < 0.02), "{:?}", &p.out[..16]);
            assert!(p.out.iter().all(|v| *v < 0.52));
        }
    }
    #[test]
    fn a_wrong_memory_is_never_loud() {
        // Remembered as "after", but this PC has changed.
        let mut p = Pc::new(false, 2);
        (0..100).for_each(|_| p.play(0.5));
        assert!(p.out.iter().all(|v| *v <= 0.51), "{:?}", p.out.iter().cloned().fold(0.0, f64::max));
        assert!((p.end() - 0.5).abs() < 0.01 && p.order == 1);
    }
    #[test]
    fn quiet_and_silent_starts_wait() {
        let mut p = Pc::new(true, 0);
        (0..200).for_each(|_| p.play(0.004)); // too quiet to be sure
        assert!(p.vol == 1.0 && p.order == 0 && (p.end() - 0.004).abs() < 1e-6);
        (0..3).for_each(|_| p.play(0.4));
        (0..400).for_each(|_| p.play(0.0)); // stops just as it's being compared
        assert!(p.vol == 1.0 && p.order == 0 && p.j.fails == 1);
        (0..100).for_each(|_| p.play(0.4));
        assert!(p.order == 2 && (p.end() - 0.4).abs() < 0.01);
    }
    #[test]
    fn moved_in_windows_own_mixer() {
        let mut p = Pc::new(true, 2);
        (0..40).for_each(|_| p.play(0.5));
        p.vol = 0.6;
        (0..60).for_each(|_| p.play(0.5));
        assert!(p.checks >= 1 && p.order == 2 && p.vol == HUSH && (p.end() - 0.5).abs() < 0.01, "{} {}", p.checks, p.end());
        assert!(p.out.iter().all(|v| *v < 0.62));
    }
    /// The whole path with a real sound system: hears a tone, plays it with its EQ, turns the
    /// app down and gives it back. Runs only when asked, as it needs one set up for it.
    #[test]
    fn live() {
        if std::env::var("FROSTY_SOUND").is_err() {
            return;
        }
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let dev = all.GetDefaultAudioEndpoint(eRender, eMultimedia).unwrap();
            let id = { let p = dev.GetId().unwrap(); p.to_string().unwrap() };
            // Stands in for the app's own volume.
            let c: IAudioClient = dev.Activate(CLSCTX_ALL, None).unwrap();
            let f = format(48000, 2, 3);
            let own = GUID::from_u128(0x1234);
            c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, 500_000, 0, &f.Format, Some(&own)).unwrap();
            let knob = Knob(c.GetService().unwrap());
            assert!(knob.set(0.5));
            ORDER.store(1, Relaxed);
            let mut e = Eq { on: true, ..Eq::default() };
            let l = Live::new("app:test", "Test", 0, &id, &e, vec![knob.clone()]);
            assert_eq!(see(&l.vol), 0.5);
            put(&l.meter, 0.5);
            start(l.clone(), "normal");
            let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
            wait(2500);
            println!("LIVE flat: stage {} peak {:.3} app {:?} delay {}", l.stage.load(Relaxed), see(&l.peak), knob.get(), l.delay.load(Relaxed));
            assert!(l.stage.load(Relaxed) == 1 && (knob.get().unwrap() - HUSH).abs() < 1e-4);
            assert_eq!(owed("app:test"), Some(0.5));
            e.bands[2] = super::super::dsp::Band { kind: "bell".into(), f: 1000.0, g: 9.5, q: 1.0 };
            *l.eq.lock().unwrap() = Some(e.clone());
            wait(2500);
            let up = see(&l.peak);
            println!("LIVE +9.5 dB: peak {up:.3}");
            put(&l.vol, 0.1);
            wait(2500);
            println!("LIVE quieter: peak {:.3}", see(&l.peak));
            put(&l.vol, 0.5);
            l.stop.store(true, Relaxed);
            wait(900);
            println!("LIVE over: stage {} app {:?} why {:?}", l.stage.load(Relaxed), knob.get(), l.why.lock().unwrap());
            assert!(l.stage.load(Relaxed) == 2 && (knob.get().unwrap() - 0.5).abs() < 1e-3);
            // An app Windows won't share stays exactly as it was.
            let l = Live::new("app:other", "Other", std::process::id(), &id, &e, vec![knob.clone()]);
            put(&l.meter, 0.5);
            start(l.clone(), "quick");
            wait(5500);
            println!("LIVE refused: stage {} app {:?} why {:?}", l.stage.load(Relaxed), knob.get(), l.why.lock().unwrap());
            assert!(l.stage.load(Relaxed) == 2 && (knob.get().unwrap() - 0.5).abs() < 1e-3 && !l.why.lock().unwrap().is_empty());
            super::super::notes(|n| n.owed.clear());
        }
    }
}
