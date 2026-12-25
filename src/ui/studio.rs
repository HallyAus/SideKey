use super::*;
use std::{collections::VecDeque, time::Instant};
use windows_sys::Win32::System::{
    ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX, PROCESS_MEMORY_COUNTERS_EX2,
    },
    Threading::{GetCurrentProcess, GetProcessTimes},
};

#[derive(Default)]
pub(super) struct Journal(VecDeque<Box<[u8]>>);
impl Journal {
    pub fn record(&mut self, cfg: &Config) {
        let Ok(raw) = serde_json::to_vec(cfg) else {
            self.clear();
            return;
        };
        const MAX: usize = 512 * 1024;
        if raw.len() > MAX {
            self.clear();
            return;
        }
        while self.0.len() >= 16
            || self.0.iter().map(|item| item.len()).sum::<usize>() + raw.len() > MAX
        {
            self.0.pop_front();
        }
        self.0.push_back(raw.into_boxed_slice());
    }
    fn pop(&mut self) -> Option<Config> {
        serde_json::from_slice(&self.0.pop_back()?).ok()
    }
    pub fn clear(&mut self) {
        self.0.clear()
    }
}

#[derive(Default, Copy, Clone)]
pub(super) struct Stats {
    pub ram: Option<usize>,
    pub private: Option<usize>,
    pub cpu: Option<f64>,
    last: Option<(Instant, u64)>,
}
impl Stats {
    unsafe fn read(self) -> Self {
        let proc = GetCurrentProcess();
        let mut result = Self::default();
        let mut info = PROCESS_MEMORY_COUNTERS_EX2::default();
        let n = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        if K32GetProcessMemoryInfo(proc, (&raw mut info).cast(), n) != 0 {
            result.ram = Some(info.WorkingSetSize);
            result.private =
                (info.PrivateWorkingSetSize != 0).then_some(info.PrivateWorkingSetSize);
        } else {
            let mut fallback = PROCESS_MEMORY_COUNTERS_EX::default();
            if K32GetProcessMemoryInfo(
                proc,
                (&raw mut fallback).cast(),
                size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ) != 0
            {
                result.ram = Some(fallback.WorkingSetSize);
            }
        }
        let mut times = [FILETIME::default(); 4];
        if GetProcessTimes(
            proc,
            &mut times[0],
            &mut times[1],
            &mut times[2],
            &mut times[3],
        ) != 0
        {
            let now = Instant::now();
            let total: u64 = times[2..]
                .iter()
                .map(|f| ((f.dwHighDateTime as u64) << 32) + f.dwLowDateTime as u64)
                .sum();
            if let Some((prev, ticks)) = self.last {
                let dt = now.duration_since(prev).as_secs_f64();
                if dt > 0.1 {
                    result.cpu = Some(total.saturating_sub(ticks) as f64 / (dt * 100_000.0));
                }
            }
            result.last = Some((now, total));
        }
        result
    }
}

pub(super) fn conflict(cfg: &Config) -> Option<String> {
    if let Some(source) = cfg.precision_source() {
        return Some(format!(
            "{source} sends Ctrl + Alt + P. Change this shortcut or disable precision hold."
        ));
    }
    if !cfg.precision && cfg.check() {
        return None;
    }
    for (idx, p) in cfg.profiles.iter().enumerate() {
        let keys = profiles::keys(cfg, idx);
        if let Err(reason) = keyboard::check(&keys) {
            return Some(format!("{} • {reason}", p.name()));
        }
        let mut inputs = Vec::new();
        for i in 0..9 {
            inputs.push((
                format!(
                    "{} {}",
                    DEFAULTS[i % 3],
                    ["press", "double press", "hold"][i / 3]
                ),
                p.press(i),
            ));
        }
        for (i, b) in p.buttons.iter().enumerate().skip(3) {
            inputs.push((DEFAULTS[i].into(), *b));
        }
        for (i, b) in p.effective_gestures(&cfg.gestures).into_iter().enumerate() {
            inputs.push((
                format!("Gesture {}", ["tap", "left", "right", "up", "down"][i]),
                b,
            ));
        }
        inputs.extend(
            special::KEYS
                .iter()
                .zip(cfg.special.keys)
                .map(|(n, b)| (n.to_string(), b)),
        );
        inputs.push(("Thumb button".into(), cfg.special.thumb));
        inputs.push(("Top button".into(), cfg.special.top));
        inputs.extend(
            keyboard::KEYS
                .iter()
                .zip(keys)
                .map(|((n, _), b)| (n.to_string(), b)),
        );
        for (name, b) in inputs {
            if cfg.precision && b.precision_shortcut() {
                return Some(format!("{} • {name} sends Ctrl + Alt + P, reserved for precision hold. Change this shortcut or disable precision hold.",p.name()));
            }
            if let Some(chord) = b.chord() {
                if chord.len() == 1 {
                    if let Some(((key, _), _)) = keyboard::KEYS
                        .iter()
                        .zip(keys)
                        .find(|((_, vk), dest)| *vk == chord[0] && dest.action != 0)
                    {
                        return Some(format!("{} • {name} sends {key}, which is also mapped. Reset {key} or choose a different action for {name}.",p.name()));
                    }
                }
            }
        }
    }
    if !cfg.rings_valid() {
        return Some("An app ring conflicts with a mapped key or contains an invalid action. Check the ring or choose Use global ring.".into());
    }
    if !cfg.check() {
        return Some(
            "Check key assignments, Smart Actions and gestures for conflicts before saving.".into(),
        );
    }
    None
}

impl App {
    pub(super) fn review_draft(&self) {
        self.review.replace(conflict(&self.edit.borrow()));
    }
    pub(super) fn can_undo(&self) -> bool {
        !self.journal.borrow().0.is_empty()
    }
    pub(super) unsafe fn undo(&self) {
        let prev = self.journal.borrow_mut().pop();
        if let Some(prev) = prev {
            let index = self.index.get().min(prev.profiles.len() - 1);
            self.edit.replace(prev);
            self.refresh(index);
            self.status.set("Edit undone");
        }
    }
    pub(super) unsafe fn configure_ring(&self) {
        let i = self.index.get();
        let draft = {
            let cfg = self.edit.borrow();
            cfg.actions.scoped(&cfg.profiles[i])
        };
        let name = self.edit.borrow().profiles[i].name();
        if let Some(next) = actions::configure(self.h, &draft, &name) {
            let mut cfg = self.edit.borrow_mut();
            let Config {
                ref mut actions,
                ref mut profiles,
                ..
            } = *cfg;
            actions.apply_editor(&mut profiles[i], next);
            self.invalidate();
        }
    }
    pub(super) unsafe fn start_stats(&self) {
        self.stats.set(Stats::default().read());
        if !cfg!(test) {
            SetTimer(self.h, SAMPLE, 1600, None);
        }
    }
    pub(super) unsafe fn sample_stats(&self) {
        self.stats.set(self.stats.get().read());
        self.invalidate();
    }
    pub(super) unsafe fn studio_command(&self, id: u32) {
        match id{
            REVIEW_CONFLICT=>{
                let message=self.review.borrow().clone();
                if let Some(message)=message {self.prompt(&message);}
            }
            STUDIO_REFRESH=>{self.sample_stats(); self.read_insights();}
            TRAY_BATTERY=>{let mut cfg=self.edit.borrow_mut();cfg.tray_battery = !cfg.tray_battery;}
            GLOBAL_RING=>self.edit.borrow_mut().profiles[self.index.get()].ring=None,
            GUIDE_PREVIEW=>self.show_guide(null_mut()),
            RESTORE_EDIT=>{
                match crate::model::load(&self.path.with_extension("bak")){
                    Ok((mut previous,Some(_)))=>{
                        if msg(self.h,"Load the previous saved configuration into your draft? Review shortcuts and routines before saving. Your sign in setting will stay the same.",MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2)==IDYES{
                            previous.start=self.saved.borrow().start;
                            self.edit.replace(previous);
                            self.refresh(0);
                            self.status.set("Previous configuration loaded");
                        }
                    }
                    Ok(_)=>self.prompt("There is no previous configuration yet. SideKey keeps the last version when you save."),
                    Err(_)=>self.prompt("The previous settings file could not be validated. Your draft is unchanged."),
                }
            }
            _=>return,
        }
        self.invalidate();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn undo_history_is_bounded_and_reverses_in_order() {
        let mut history = Journal::default();
        for i in 0..24 {
            history.record(&Config {
                start: i % 2 == 0,
                ..Config::default()
            });
        }
        assert_eq!(history.0.len(), 16);
        assert!(!history.pop().unwrap().start);
        assert!(history.pop().unwrap().start);
        history.clear();
        assert!(history.pop().is_none());
    }
    #[test]
    fn conflicts_identify_source_and_target() {
        let mut cfg = Config::default();
        cfg.keyboard[15] = Binding::preset(5);
        cfg.profiles[0].buttons[0] = Binding::preset(33);
        let msg = conflict(&cfg).unwrap();
        assert!(msg.contains("Mute") && msg.contains("Back"));
        cfg.profiles[0].buttons[0] = Binding {
            action: CUSTOM,
            hotkey: 0x600 | VK_P,
        };
        assert!(conflict(&cfg).is_none());
        cfg.precision = true;
        assert!(conflict(&cfg).unwrap().contains("precision"));
    }
    #[test]
    fn counters_are_live() {
        let stats = unsafe { Stats::default().read() };
        assert!(stats.ram.is_some_and(|n| n > 0));
    }
}
