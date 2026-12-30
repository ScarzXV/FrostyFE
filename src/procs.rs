//! What's running and how hard the PC is working, asked of Windows directly.
use std::collections::HashMap;
use std::time::Instant;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;

pub struct Proc {
    pub pid: u32,
    pub name: String,
    pub exe: String,
    /// Share of one processor core, 0 to 100 for each core it keeps busy.
    pub cpu: f32,
    pub mem: u64,
}
struct Seen {
    exe: String,
    time: u64,
    at: Instant,
}
#[derive(Default)]
pub struct Watch {
    procs: HashMap<u32, Seen>,
    cpu: Option<(u64, u64)>,
    net: Option<(u64, u64)>,
}
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
fn n(f: &FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}
/// Every process, as (number, program name).
pub fn all() -> Vec<(u32, String)> {
    snapshot().into_iter().map(|(pid, _, name)| (pid, name)).collect()
}
/// Every process, with the one that started it.
pub fn tree() -> HashMap<u32, (u32, String)> {
    snapshot().into_iter().map(|(pid, by, name)| (pid, (by, name))).collect()
}
fn snapshot() -> Vec<(u32, u32, String)> {
    let mut out = vec![];
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let s = Handle(s);
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(s.0, &mut e).is_ok();
        while ok {
            let end = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            out.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..end])));
            ok = Process32NextW(s.0, &mut e).is_ok();
        }
    }
    out
}
pub fn cores() -> f32 {
    std::thread::available_parallelism().map(|n| n.get() as f32).unwrap_or(1.0)
}
pub fn end(pid: u32) {
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(Handle(h).0, 1);
        }
    }
}
/// (used, total) in bytes.
pub fn memory() -> (u64, u64) {
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    match unsafe { GlobalMemoryStatusEx(&mut m) } {
        Ok(()) => (m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys),
        Err(_) => (0, 0),
    }
}
/// How busy, from two looks at the clock: `idle` is part of `kernel`.
fn busy(was: (u64, u64), now: (u64, u64)) -> u32 {
    let (idle, all) = (now.0.saturating_sub(was.0), now.1.saturating_sub(was.1));
    if all == 0 { 0 } else { (100.0 - idle as f64 * 100.0 / all as f64).round().clamp(0.0, 100.0) as u32 }
}
impl Watch {
    /// Percent since the last call.
    pub fn cpu(&mut self) -> u32 {
        let (mut idle, mut kernel, mut user) = Default::default();
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_err() {
            return 0;
        }
        let now = (n(&idle), n(&kernel) + n(&user));
        self.cpu.replace(now).map(|was| busy(was, now)).unwrap_or(0)
    }
    /// Bytes (down, up) since the last call. Virtual adapters repeat the same traffic, so it's
    /// the busiest one that counts.
    pub fn net(&mut self) -> (u64, u64) {
        let mut top = (0, 0);
        unsafe {
            let mut t = std::ptr::null_mut();
            if GetIfTable2(&mut t).is_err() || t.is_null() {
                return (0, 0);
            }
            for r in std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize).iter().filter(|r| r.OperStatus == IfOperStatusUp && r.Type != IF_TYPE_SOFTWARE_LOOPBACK) {
                top = (r.InOctets.max(top.0), r.OutOctets.max(top.1));
            }
            FreeMibTable(t as *const _);
        }
        self.net.replace(top).map(|was| (top.0.saturating_sub(was.0), top.1.saturating_sub(was.1))).unwrap_or_default()
    }
    pub fn processes(&mut self) -> Vec<Proc> {
        let list = all();
        let live: std::collections::HashSet<u32> = list.iter().map(|p| p.0).collect();
        self.procs.retain(|p, _| live.contains(p));
        list.into_iter()
            .map(|(pid, name)| {
                let mut p = Proc { pid, name, exe: String::new(), cpu: 0.0, mem: 0 };
                let Ok(h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }).map(Handle) else { return p };
                let (mut born, mut gone, mut kernel, mut user) = Default::default();
                let mut m = PROCESS_MEMORY_COUNTERS::default();
                unsafe {
                    if GetProcessMemoryInfo(h.0, &mut m, std::mem::size_of_val(&m) as u32).is_ok() {
                        p.mem = m.WorkingSetSize as u64;
                    }
                    let _ = GetProcessTimes(h.0, &mut born, &mut gone, &mut kernel, &mut user);
                }
                let (time, at) = (n(&kernel) + n(&user), Instant::now());
                let was = self.procs.get(&pid);
                // Numbers get used again: less time than before means it's another program now.
                let same = was.filter(|w| time >= w.time);
                if let Some(w) = same {
                    let wall = at.duration_since(w.at).as_nanos() as f64 / 100.0;
                    p.cpu = if wall > 0.0 { ((time - w.time) as f64 * 100.0 / wall) as f32 } else { 0.0 };
                }
                p.exe = same.map(|w| w.exe.clone()).unwrap_or_else(|| crate::apps::exe_path(pid).unwrap_or_default());
                self.procs.insert(pid, Seen { exe: p.exe.clone(), time, at });
                p
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn share_of_time() {
        assert_eq!(busy((0, 0), (75, 100)), 25);
        assert_eq!(busy((10, 10), (10, 10)), 0);
    }
    #[test]
    fn sees_itself() {
        let mut w = Watch::default();
        w.cpu();
        w.processes();
        let t = Instant::now();
        while t.elapsed().as_millis() < 200 {}
        let me = w.processes().into_iter().find(|p| p.pid == std::process::id()).unwrap();
        assert!(!me.exe.is_empty() && me.mem > 0 && me.cpu > 10.0, "{} {} {}", me.exe, me.mem, me.cpu);
        assert!(w.cpu() <= 100 && memory().1 > 0);
        w.net();
    }
}
