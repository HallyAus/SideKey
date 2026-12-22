use super::*;
use crate::{
    battery_history::Trend,
    traffic::{self, Usage},
};
use std::sync::{Arc, Mutex as Lock};

type History = Option<Result<[Trend; 2], ()>>;

#[derive(Default)]
pub(super) struct Insights {
    pub history: Arc<Lock<History>>,
    pub traffic: Arc<Lock<Option<Usage>>>,
    pub busy: Cell<bool>,
    pub show_battery: Cell<bool>,
    pub pending_dpi: Cell<Option<i32>>,
    pub ending_session: Cell<bool>,
    pub suspending: Cell<bool>,
}

impl App {
    pub(super) unsafe fn read_insights(&self) {
        if cfg!(test) || self.path.as_os_str().is_empty() || self.insights.busy.replace(true) {
            return;
        }
        let hwnd = self.h as usize;
        let data = self.insights.traffic.clone();
        let job = std::thread::Builder::new()
            .name("SideKey data usage".into())
            .spawn(move || {
                let report = std::panic::catch_unwind(traffic::read).unwrap_or_default();
                if let Ok(mut usage) = data.lock() {
                    *usage = Some(report);
                }
                PostMessageW(hwnd as HWND, TRAFFIC_DONE, 0, 0);
            });
        if job.is_err() {
            self.insights.busy.set(false);
            if let Ok(mut usage) = self.insights.traffic.lock() {
                *usage = Some(Usage::Unavailable);
            }
        }
        if self.reading.get() {
            self.queued.set(true)
        } else {
            self.refresh_battery()
        }
        self.invalidate();
    }
    pub(super) unsafe fn insight_setting(&self, id: u32) {
        match id {
            PRECISION => {
                let enable = !self.edit.borrow().precision;
                if enable && msg(self.h,
                    "Reserve Ctrl + Alt + P? Holding all three keys temporarily lowers the mouse DPI for up to 30 seconds. Release to restore. If the mouse disconnects or the app stops unexpectedly, check your DPI in Mouse settings.",
                    MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2)!=IDYES {return}
                self.edit.borrow_mut().precision = enable;
            }
            HISTORY => {
                let mut edit = self.edit.borrow_mut();
                edit.battery_history = !edit.battery_history;
            }
            INDICATORS => {
                let mut edit = self.edit.borrow_mut();
                edit.indicators = !edit.indicators;
            }
            _ => return,
        }
        self.invalidate();
    }
}

pub(super) fn size(value: u64) -> String {
    if value < 1000 {
        return format!("{value} B");
    }
    let mut amount = value as f64 / 1000.;
    for unit in ["KB", "MB", "GB", "TB", "PB", "EB"] {
        if amount < 1000. {
            return format!("{amount:.1} {unit}");
        }
        amount /= 1000.;
    }
    format!("{value} B")
}

pub(super) fn summary(usage: Option<Usage>, busy: bool) -> (String, String) {
    if busy {
        return ("Reading Windows counters…".into(), "".into());
    }
    match usage {
        Some(Usage::Recorded { sent, received }) => (
            format!("{} sent", size(sent)),
            format!("{} received", size(received)),
        ),
        Some(Usage::NoRecord) => (
            "No matching record".into(),
            "Windows reported no entry for SideKey.exe.".into(),
        ),
        Some(Usage::Unavailable) => (
            "Usage unavailable".into(),
            "Windows returned incomplete data.".into(),
        ),
        None => (
            "No reading yet".into(),
            "Select Refresh to check Windows.".into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_traffic_does_not_imply_zero_bytes() {
        for status in [None, Some(Usage::NoRecord), Some(Usage::Unavailable)] {
            assert!(!summary(status, false).0.contains("0 B"));
        }
        let result = summary(
            Some(Usage::Recorded {
                sent: 0,
                received: 1560,
            }),
            false,
        );
        assert_eq!(result, ("0 B sent".into(), "1.6 KB received".into()));
    }
}
