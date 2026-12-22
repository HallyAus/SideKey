//! Local battery observations, ordered mouse then keyboard. Only Unix seconds
//! and percentages enter the history file. Nothing is sampled in this module.
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::windows::fs::OpenOptionsExt,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;
const KEEP: u64 = 60 * DAY;
const LIMIT: usize = 60 * 24 + 1;
const MAX_BYTES: u64 = 128 * 1024;
const FILE: &str = "battery-history.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub at: u64,
    pub level: u8,
}

#[derive(Clone, Debug, Default)]
pub struct Trend {
    pub points: Vec<Point>,
    /// Net percentage-point change across all retained readings.
    pub change: Option<i16>,
    /// Average percentage points lost per day in the recent discharge cycle.
    pub drain_per_day: Option<f64>,
    /// Approximate days remaining at the last observed level.
    pub days_left: Option<f64>,
}

type History = [Vec<Point>; 2];

/// Use a sibling of the local settings file. A missing level contributes no
/// sample. Passing two missing levels loads the retained history read-only.
pub fn record(settings: &Path, levels: [Option<u8>; 2]) -> io::Result<[Trend; 2]> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_secs();
    record_at(settings, levels, now)
}

fn record_at(settings: &Path, levels: [Option<u8>; 2], now: u64) -> io::Result<[Trend; 2]> {
    if !settings
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("settings.json"))
        || levels.iter().flatten().any(|&value| value > 100)
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let path = settings.with_file_name(FILE);
    // Serialize concurrent tray and settings writers. Windows automatically
    // releases this transient lock even if the writer is terminated.
    let _lock = if levels.iter().any(Option::is_some) {
        fs::create_dir_all(settings.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        Some(
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .share_mode(0)
                .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
                .open(path.with_extension("lock"))?,
        )
    } else {
        None
    };
    let mut history = load(&path, now)?;
    let mut changed = false;
    for (points, level) in history.iter_mut().zip(levels) {
        changed |= observe(points, level, now);
    }
    if changed && _lock.is_some() {
        persist(&path, &history)?;
    }
    Ok(history.map(|points| trend(points, now)))
}

fn load(path: &Path, now: u64) -> io::Result<History> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(History::default()),
        Err(e) => return Err(e),
    };
    let mut data = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let history: History =
        serde_json::from_slice(&data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    // Never replace malformed or future-dated history with a fresh file.
    for points in &history {
        if points.len() > LIMIT
            || points.iter().any(|p| p.level > 100 || p.at > now)
            || points.windows(2).any(|w| w[0].at > w[1].at)
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(history)
}

fn persist(path: &Path, history: &History) -> io::Result<()> {
    // A new sibling file and same-volume rename keep the prior snapshot intact
    // on write/flush failures. Never truncate a pre-existing temporary file.
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = File::create_new(&temp)?;
    let result = (|| {
        serde_json::to_writer(&mut file, history)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn observe(points: &mut Vec<Point>, level: Option<u8>, now: u64) -> bool {
    let expired = points.partition_point(|p| p.at < now.saturating_sub(KEEP));
    points.drain(..expired);
    let Some(level) = level else {
        return expired != 0;
    };
    let next = Point { at: now, level };
    if let [.., last] = points.as_slice() {
        if level == last.level && now - last.at < 6 * HOUR {
            return expired != 0;
        }
    }
    // Keep the latest falling reading within an hour. Preserve both sides
    // of every increase so even a brief top-up resets the estimate.
    if let [.., previous, last] = points.as_mut_slice() {
        if previous.level >= last.level && last.level > level && last.at / HOUR == now / HOUR {
            *last = next;
            return true;
        }
    }
    points.push(next);
    if points.len() > LIMIT {
        points.remove(0);
    }
    true
}

fn trend(points: Vec<Point>, now: u64) -> Trend {
    let change = match points.as_slice() {
        [first, .., last] => Some(i16::from(last.level) - i16::from(first.level)),
        _ => None,
    };
    let estimate = estimate(&points, now);
    Trend {
        points,
        change,
        drain_per_day: estimate.map(|(rate, _)| rate),
        days_left: estimate.map(|(_, days)| days),
    }
}

fn estimate(points: &[Point], now: u64) -> Option<(f64, f64)> {
    let last = points.last()?;
    if now - last.at > 36 * HOUR {
        return None;
    }
    // Estimate from at most three recent weeks. Never bridge a rise (possible
    // charging) or a long gap during which charging could have gone unseen.
    let recent = &points[points.partition_point(|p| p.at < last.at.saturating_sub(21 * DAY))..];
    let start = recent
        .windows(2)
        .rposition(|w| w[1].level > w[0].level || w[1].at - w[0].at > 3 * DAY)
        .map_or(0, |i| i + 1);
    let cycle = &recent[start..];
    let first = cycle.first()?;
    let elapsed = last.at - first.at;
    let drop = first.level.checked_sub(last.level)?;
    if cycle.len() < 4 || elapsed < DAY || drop < 3 {
        return None;
    }
    // A single step or a burst of polling around one drop cannot establish
    // a rate, even when a flat period makes the overall span look long.
    let mut falls = cycle
        .windows(2)
        .filter(|w| w[1].level < w[0].level)
        .map(|w| w[1].at);
    let first_fall = falls.next()?;
    if falls.next_back()? - first_fall < 6 * HOUR {
        return None;
    }
    let rate = f64::from(drop) * DAY as f64 / elapsed as f64;
    let days = f64::from(last.level) / rate;
    (days <= 365.0).then_some((rate, days))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(data: &[(u64, u8)]) -> Vec<Point> {
        data.iter()
            .map(|&(hour, level)| Point {
                at: hour * HOUR,
                level,
            })
            .collect()
    }

    #[test]
    fn estimates_use_elapsed_time_and_reset_on_a_top_up() {
        let mut data = points(&[(0, 90), (8, 88), (24, 85), (48, 80)]);
        let t = trend(data.clone(), 48 * HOUR);
        assert_eq!(t.change, Some(-10));
        assert_eq!(t.drain_per_day, Some(5.0));
        assert_eq!(t.days_left, Some(16.0));
        assert_eq!(estimate(&data, 85 * HOUR), None);

        observe(&mut data, Some(95), 48 * HOUR + 10);
        observe(&mut data, Some(93), 48 * HOUR + 20);
        assert_eq!(estimate(&data, 49 * HOUR), None);
        assert_eq!(data.len(), 6);
        assert_eq!(trend(data, 49 * HOUR).change, Some(3));
    }

    #[test]
    fn flat_sparse_discontinuous_and_bursty_data_do_not_predict() {
        for data in [
            points(&[(0, 80), (8, 80), (16, 80), (24, 80)]),
            points(&[(0, 80), (8, 80), (16, 79), (24, 78)]),
            points(&[(0, 80), (12, 75), (24, 70)]),
            points(&[(0, 80), (6, 78), (12, 75), (18, 70)]),
            points(&[(0, 80), (6, 78), (12, 75), (100, 70)]),
            points(&[(0, 80), (8, 80), (16, 80), (24, 70)]),
            points(&[(0, 80), (8, 80), (23, 75), (24, 70)]),
        ] {
            assert_eq!(estimate(&data, data.last().unwrap().at), None);
        }
    }

    #[test]
    fn repeated_reads_and_missing_values_do_not_create_fake_progress() {
        let mut data = vec![];
        assert!(observe(&mut data, Some(50), 0));
        assert!(!observe(&mut data, Some(50), 5 * HOUR));
        assert!(!observe(&mut data, None, 6 * HOUR));
        assert!(observe(&mut data, Some(50), 6 * HOUR));
        assert!(observe(&mut data, Some(49), 7 * HOUR));
        assert!(observe(&mut data, Some(48), 7 * HOUR + 1));
        assert_eq!(data.len(), 3);
        assert_eq!(data.last().unwrap().level, 48);
        assert!(observe(&mut data, None, KEEP + 1));
        assert_eq!(data[0].at, 6 * HOUR);
    }

    #[test]
    fn rapid_changes_cannot_exceed_the_bound() {
        let mut data = vec![];
        for i in 0..LIMIT + 12 {
            observe(&mut data, Some((i % 2) as u8), i as u64);
        }
        assert_eq!(data.len(), LIMIT);
        assert_eq!(data[0].at, 12);
        let sample = Point {
            at: u64::MAX,
            level: 100,
        };
        let worst = [vec![sample; LIMIT], vec![sample; LIMIT]];
        assert!(serde_json::to_vec(&worst).unwrap().len() < MAX_BYTES as usize);
    }

    #[test]
    fn separate_devices_roundtrip_and_failed_reads_preserve_both_files() {
        let root = std::env::temp_dir().join(format!(
            "sidekey-history-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let settings = root.join("settings.json");
        let file = root.join(FILE);
        fs::write(&settings, b"original settings").unwrap();
        let empty = record_at(&settings, [None, None], 100).unwrap();
        assert!(empty.iter().all(|t| t.points.is_empty()));
        assert!(!file.exists());

        record_at(&settings, [Some(88), Some(74)], 100).unwrap();
        record_at(&settings, [None, Some(70)], 200).unwrap();
        let [mouse, keyboard] = record_at(&settings, [None, None], 300).unwrap();
        assert_eq!(mouse.points.len(), 1);
        assert_eq!(mouse.points[0].level, 88);
        assert_eq!(keyboard.change, Some(-4));

        let saved = fs::read(&file).unwrap();
        assert!(record_at(&settings, [Some(101), None], 400).is_err());
        assert!(record_at(&settings, [Some(80), None], 90).is_err());
        assert!(record_at(&file, [Some(55), None], 400).is_err());
        assert_eq!(fs::read(&file).unwrap(), saved);
        for invalid in [
            b"truncated".as_slice(),
            br#"[[{"at":1,"level":101}],[]]"#,
            br#"[[{"at":90,"level":60},{"at":50,"level":50}],[]]"#,
            br#"[[{"at":90,"level":60,"other":"unexpected"}],[]]"#,
        ] {
            fs::write(&file, invalid).unwrap();
            let err = record_at(&settings, [Some(80), None], 400).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
            assert_eq!(fs::read(&file).unwrap(), invalid);
        }
        assert_eq!(fs::read(&settings).unwrap(), b"original settings");
        fs::remove_file(file).unwrap();
        fs::remove_file(settings).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
