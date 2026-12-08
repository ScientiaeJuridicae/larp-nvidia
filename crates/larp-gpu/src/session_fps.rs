//! Custom R2: non-blocking per-title-frame recording, independent of F9.
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::{OnceLock, atomic::{AtomicU64, Ordering::Relaxed}, mpsc::{self, SyncSender, RecvTimeoutError}};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy)]
struct Sample {
    seq: u64,
    elapsed_us: u64,
    multiplier: u32,
    presents: u64,
}
struct Recorder {
    start: Instant,
    seq: AtomicU64,
    tx: SyncSender<Sample>,
}
static RECORDER: OnceLock<Option<Recorder>> = OnceLock::new();

fn open() -> Option<Recorder> {
    if std::env::var("LARP_CUSTOM_RECORD_FPS").is_ok_and(|s| s == "0") {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let root = exe.parent()?.parent()?;
    let epoch = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_millis();
    let path = root.join("logs").join(format!("fps-session-{epoch}-{}.csv", std::process::id()));
    let (tx, rx) = mpsc::sync_channel(4096);
    let start = Instant::now();
    match std::thread::Builder::new().name("larp-fps-recorder".into()).spawn(move || {
        if let Err(e) = write_session(path, rx) {
            tracing::warn!(error = %e, "custom R2 FPS recorder stopped");
        }
    }) {
        Ok(_) => Some(Recorder { start, seq: AtomicU64::new(0), tx }),
        Err(e) => {
            tracing::warn!(error = %e, "custom R2 FPS recorder could not start");
            None
        }
    }
}

/// Called once at the existing title-frame meter, not for generated frames.
pub(crate) fn frame() {
    let Some(r) = RECORDER.get_or_init(open) else { return };
    let (multiplier, presents) = crate::overlay::perf::recording_state();
    let sample = Sample {
        seq: r.seq.fetch_add(1, Relaxed) + 1,
        elapsed_us: r.start.elapsed().as_micros().min(u128::from(u64::MAX)) as u64,
        multiplier,
        presents,
    };
    // Never wait for the disk. The sequence makes a full-channel gap visible.
    let _ = r.tx.try_send(sample);
}

fn interval(previous: Option<Sample>, now: Sample) -> (Option<u64>, u64) {
    let Some(prev) = previous else { return (None, now.seq.saturating_sub(1)) };
    let gap = now.seq.saturating_sub(prev.seq).saturating_sub(1);
    if gap != 0 || now.seq <= prev.seq {
        (None, gap)
    } else {
        (now.elapsed_us.checked_sub(prev.elapsed_us).filter(|n| *n != 0), 0)
    }
}

fn write_session(path: PathBuf, rx: mpsc::Receiver<Sample>) -> std::io::Result<()> {
    if let Some(parent) = path.parent() { std::fs::create_dir_all(parent)?; }
    let mut out = BufWriter::with_capacity(64 * 1024, std::fs::OpenOptions::new().create_new(true).write(true).open(&path)?);
    writeln!(out, "frame_index,elapsed_us,frame_us,base_fps,fg_multiplier,swapchain_present_calls_total,lost_samples_before")?;
    out.flush()?;
    tracing::info!(path = %path.display(), "custom R2 FPS recorder active");
    let mut previous = None;
    let mut flushed = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(s) => {
                let (us, gap) = interval(previous, s);
                write!(out, "{},{},", s.seq, s.elapsed_us)?;
                if let Some(us) = us {
                    write!(out, "{},{:.4}", us, 1_000_000.0 / us as f64)?;
                } else {
                    write!(out, ",")?;
                }
                writeln!(out, ",{},{},{}", s.multiplier, s.presents, gap)?;
                previous = Some(s);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return out.flush(),
        }
        if flushed.elapsed() >= Duration::from_secs(1) {
            out.flush()?;
            flushed = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(seq: u64, elapsed_us: u64) -> Sample {
        Sample { seq, elapsed_us, multiplier: 0, presents: 0 }
    }
    #[test]
    fn intervals_do_not_invent_frames_over_a_gap() {
        assert_eq!(interval(None, sample(1, 0)), (None, 0));
        assert_eq!(interval(Some(sample(1, 0)), sample(2, 25000)), (Some(25000), 0));
        assert_eq!(interval(Some(sample(2, 25000)), sample(5, 100000)), (None, 2));
        assert_eq!(interval(Some(sample(5, 100000)), sample(6, 100000)), (None, 0));
    }
}
