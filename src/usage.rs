//! How busy the whole computer is, from the same places Task Manager looks.
use crate::settings::Gauge;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::{Interface, Result};
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::{FILETIME, LUID};
use windows::Win32::Graphics::Direct3D11::ID3D11Device;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

/// Shown for anything that isn't known.
const UNKNOWN: &str = "–";

/// What to show for each of `Gauge::ALL`.
pub type Texts = [String; Gauge::ALL.len()];

/// Keeps readings up to date until it's dropped. On its own thread, because graphics drivers usually take a couple of
/// milliseconds to answer, and now and then more than a whole headset frame.
pub struct Watch {
    texts: Arc<Mutex<Texts>>,
    /// Dropping it ends the thread.
    _stop: Sender<()>,
}

impl Watch {
    pub fn new(mut meter: Meter) -> std::io::Result<Watch> {
        let texts = Arc::new(Mutex::new(Gauge::ALL.map(|_| UNKNOWN.into())));
        let (_stop, stopped) = channel();
        let shared = texts.clone();
        std::thread::Builder::new().name("usage".into()).spawn(move || {
            // The first has nothing to compare with, so another follows soon after.
            let mut wait = Duration::from_millis(250);
            loop {
                let new = meter.read();
                *shared.lock().unwrap() = new;
                if stopped.recv_timeout(wait) != Err(RecvTimeoutError::Timeout) {
                    return;
                }
                wait = Duration::from_secs(1);
            }
        })?;
        Ok(Watch { texts, _stop })
    }

    pub fn texts(&self) -> Texts {
        self.texts.lock().unwrap().clone()
    }
}

/// Totals since the computer started, which only mean something next to earlier ones.
struct Counts {
    /// In 100 ns units, like the rest.
    at: i64,
    /// Processor time that was idle, and all of it.
    cpu: Option<(u64, u64)>,
    /// How long each part of the graphics card has been running.
    engines: Vec<i64>,
}

/// Watches the processor, the memory and one graphics card.
pub struct Meter {
    card: LUID,
    /// Bytes of its own memory.
    vram: u64,
    before: Option<Counts>,
}

impl Meter {
    /// For the graphics card that `device` is on, which should be the one the game's on.
    pub fn new(device: &ID3D11Device) -> Result<Meter> {
        let about = unsafe { device.cast::<IDXGIDevice>()?.GetAdapter()?.GetDesc()? };
        Ok(Meter { card: about.AdapterLuid, vram: about.DedicatedVideoMemory as u64, before: None })
    }

    /// CPU and GPU are averages since the last call, so the first has neither.
    fn read(&mut self) -> Texts {
        let (engines, used) = self.card().unwrap_or_default();
        let now = Counts { at: crate::stats::now(), cpu: processor(), engines };
        let before = self.before.as_ref();
        let cpu = before.and_then(|b| b.cpu).zip(now.cpu);
        let cpu = cpu.and_then(|(a, b)| {
            let (idle, all) = (b.0.saturating_sub(a.0) as f64, b.1.saturating_sub(a.1) as f64);
            share(all - idle, all)
        });
        // Its parts work at the same time, so like Task Manager, it's as busy as the busiest.
        let gpu = before.and_then(|b| {
            let ran = b.engines.iter().zip(&now.engines).map(|(a, b)| b - a).max()?;
            share(ran as f64, (now.at - b.at) as f64)
        });
        self.before = Some(now);
        let vram = used.filter(|_| self.vram > 0).map(|u| (u, self.vram));
        Gauge::ALL.map(|g| match g {
            Gauge::Cpu => percent(cpu),
            Gauge::Gpu => percent(gpu),
            Gauge::Ram => amount(memory()),
            Gauge::Vram => amount(vram),
        })
    }

    /// How long each of the card's parts has run, and how many bytes of its own memory are in use.
    fn card(&self) -> Option<(Vec<i64>, Option<u64>)> {
        // Each kind of answer is in the part of the union that goes with the question.
        unsafe {
            let all = self.ask(D3DKMT_QUERYSTATISTICS_ADAPTER, 0)?.AdapterInformation;
            let engines = (0..all.NodeCount).map(|i| Some(self.ask(D3DKMT_QUERYSTATISTICS_NODE, i)?.NodeInformation.GlobalInformation.RunningTime));
            let segments = (0..all.NbSegments).map(|i| Some(self.ask(D3DKMT_QUERYSTATISTICS_SEGMENT, i)?.SegmentInformation));
            // An aperture is the computer's memory, lent to the card.
            let used = segments.map(|s| s.map(|s| if s.Aperture == 0 { s.BytesResident } else { 0 })).sum();
            Some((engines.collect::<Option<_>>().unwrap_or_default(), used))
        }
    }

    fn ask(&self, what: D3DKMT_QUERYSTATISTICS_TYPE, number: u32) -> Option<D3DKMT_QUERYSTATISTICS_RESULT> {
        let mut q = D3DKMT_QUERYSTATISTICS { Type: what, AdapterLuid: self.card, ..Default::default() };
        // Nodes and segments are both numbered in the same place.
        q.Anonymous.QueryNode = D3DKMT_QUERYSTATISTICS_QUERY_NODE { NodeId: number };
        // It answers in what it was asked with, though it's declared as if it only reads it.
        unsafe { D3DKMTQueryStatistics(&raw mut q) }.is_ok().then_some(q.QueryResult)
    }
}

/// Time all cores together have been idle, and all their time.
fn processor() -> Option<(u64, u64)> {
    let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
    let units = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    // Kernel time includes the idle time.
    Some((units(idle), units(kernel) + units(user)))
}

/// Bytes in use, and all there are.
fn memory() -> Option<(u64, u64)> {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m).ok()? };
    Some((m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys))
}

fn share(part: f64, whole: f64) -> Option<f64> {
    (whole > 0.0).then(|| (part / whole).clamp(0.0, 1.0))
}

fn percent(v: Option<f64>) -> String {
    v.map_or(UNKNOWN.into(), |v| format!("{:.0}%", v * 100.0))
}

fn amount(v: Option<(u64, u64)>) -> String {
    let gb = |bytes: u64| bytes as f64 / (1u64 << 30) as f64;
    v.map_or(UNKNOWN.into(), |(used, all)| format!("{:.1} / {:.0} GB", gb(used), gb(all)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readings_are_written_simply() {
        assert_eq!([share(1.0, 8.0), share(9.0, 8.0), share(1.0, 0.0)].map(percent), ["12%", "100%", UNKNOWN]);
        assert_eq!(amount(Some((10_898_000_000, 17_094_934_528))), "10.1 / 16 GB");
        assert_eq!(amount(None), UNKNOWN);
    }

    #[test]
    fn this_computer_can_be_read() {
        let mut m = Meter::new(&crate::capture::create_device(None).unwrap()).unwrap();
        let [cpu, gpu, ram, _] = m.read();
        assert!(cpu == UNKNOWN && gpu == UNKNOWN && ram.ends_with("GB"), "nothing to compare with yet");
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(m.read()[0].ends_with('%'));
    }

    #[test]
    fn watching_stops_when_nobody_is_looking() {
        let w = Watch::new(Meter::new(&crate::capture::create_device(None).unwrap()).unwrap()).unwrap();
        let texts = w.texts.clone();
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while !w.texts()[0].ends_with('%') {
            assert!(std::time::Instant::now() < end, "never read");
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(w);
        while Arc::strong_count(&texts) > 1 {
            assert!(std::time::Instant::now() < end, "never stopped");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
