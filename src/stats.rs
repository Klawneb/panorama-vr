//! Frame timing. All times are QPC in 100 ns units, the same clock Windows stamps captured frames with.
use std::collections::VecDeque;
use std::fmt;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

pub fn now() -> i64 {
    let (mut t, mut f) = (0i64, 0i64);
    unsafe {
        let _ = QueryPerformanceCounter(&mut t);
        let _ = QueryPerformanceFrequency(&mut f);
    }
    (t as i128 * 10_000_000 / f as i128) as i64
}

const WINDOW: i64 = 5 * 10_000_000;

#[derive(Default)]
pub struct Stats {
    /// The `id` of the screen being timed, when there are several.
    pub source: usize,
    /// (when the frame is due on the monitor, when we'd handed it over)
    frames: VecDeque<(i64, i64)>,
}

pub struct Summary {
    pub fps: f64,
    pub median_ms: f64,
    pub p99_ms: f64,
    pub worst_ms: f64,
    /// When we handed frames over, relative to when the monitor shows them. Negative is early.
    pub delay_ms: f64,
    pub delay_p99_ms: f64,
}

impl Stats {
    pub fn add(&mut self, composed: i64, submitted: i64) {
        self.frames.push_back((composed, submitted));
        while self.frames.front().is_some_and(|f| submitted - f.1 > WINDOW) {
            self.frames.pop_front();
        }
    }

    pub fn summary(&self, now: i64) -> Option<Summary> {
        let frames: Vec<_> = self.frames.iter().filter(|f| now - f.1 <= WINDOW).collect();
        if frames.len() < 3 {
            return None;
        }
        let ms = |t: i64| t as f64 / 10_000.0;
        let mut gaps: Vec<f64> = frames.windows(2).map(|w| ms(w[1].1 - w[0].1)).collect();
        let mut delays: Vec<f64> = frames.iter().map(|f| ms(f.1 - f.0)).collect();
        gaps.sort_by(f64::total_cmp);
        delays.sort_by(f64::total_cmp);
        let at = |v: &[f64], q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
        let span = ms(frames[frames.len() - 1].1 - frames[0].1) / 1000.0;
        Some(Summary {
            fps: gaps.len() as f64 / span,
            median_ms: at(&gaps, 0.5),
            p99_ms: at(&gaps, 0.99),
            worst_ms: at(&gaps, 1.0),
            delay_ms: at(&delays, 0.5),
            delay_p99_ms: at(&delays, 0.99),
        })
    }
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "{:.1} fps | gap {:.1} ms, p99 {:.1}, worst {:.1} | vs monitor {:+.1} ms, p99 {:+.1}",
            self.fps, self.median_ms, self.p99_ms, self.worst_ms, self.delay_ms, self.delay_p99_ms
        )
    }
}
