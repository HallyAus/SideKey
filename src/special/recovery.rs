//! One notification reader owns both devices. Device checks can spend seconds
//! waiting for a sleeping peer, so only a short-lived, joinable task does
//! discovery and revalidation while the reader keeps handling the other slot.
use super::*;

const MISSING: &str = "Wake the device and check its Bolt connection.";
const BUSY: &str = "The receiver is busy. Try again.";
const CANCELLED: &str = "Startup cancelled.";
const POLL: Duration = Duration::from_millis(200);
const HEALTH: Duration = Duration::from_secs(90);
const MIN_DELAY: Duration = Duration::from_secs(2);
const MAX_DELAY: Duration = Duration::from_secs(60);

struct Retry {
    due: Instant,
    delay: Duration,
    next_hint: Instant,
}
impl Retry {
    fn now(now: Instant) -> Self {
        Self {
            due: now,
            delay: MIN_DELAY,
            next_hint: now,
        }
    }
    // Positive evidence that a device woke can shorten an idle backoff.
    // A stream of repeated presses must not spin up repeated checks.
    fn expedite(&mut self, now: Instant) {
        let due = now.max(self.next_hint);
        if due < self.due {
            self.due = due;
            self.delay = MIN_DELAY;
            self.next_hint = due + MIN_DELAY;
        }
    }
    fn defer(&mut self, now: Instant) {
        self.due = now + self.delay;
        self.delay = (self.delay * 2).min(MAX_DELAY);
    }
    fn healthy(&mut self, now: Instant) {
        self.due = now + HEALTH;
        self.delay = MIN_DELAY;
    }
}

struct Device {
    selection: Assignments,
    lease: Option<Arc<Lease>>,
    buttons: events::Buttons,
    retry: Retry,
    verify_only: bool,
}
impl Device {
    fn new(selection: Assignments) -> Self {
        Self {
            selection,
            lease: None,
            buttons: events::Buttons::default(),
            retry: Retry::now(Instant::now()),
            verify_only: false,
        }
    }
    fn slot(&self) -> Option<u8> {
        self.lease.as_ref().map(|p| p.address().slot)
    }
    fn suspend(&mut self, notify: &Delivery) {
        self.buttons = events::Buttons::default();
        self.verify_only = false;
        notify.status(self.selection.device, false);
    }
    fn accepts(&self, signals: &Signals, frame: &[u8; 20]) -> bool {
        let Some(lease) = self.lease.as_ref() else {
            return false;
        };
        if lease.device() != self.selection.device
            || !lease.address().matches(frame)
            || !matches!(frame[3], 0 | 0x10)
        {
            return false;
        }
        if signals.online(self.selection.device) {
            return true;
        }
        // Only a single known, mapped button can hint at a wake. Discard
        // the entire event, including its target, even if recovery succeeds.
        if frame[3] == 0
            && frame[6..12] == [0; 6]
            && lease
                .binding(u16::from_be_bytes([frame[4], frame[5]]))
                .is_some()
        {
            signals.mark_seen(self.selection.device);
        }
        false
    }
    fn update(
        &mut self,
        notify: &Delivery,
        result: Result<bool, String>,
        now: Instant,
    ) -> Result<(), String> {
        match result {
            Ok(true) => {
                if self.lease.as_ref().map(|lease| lease.device()) != Some(self.selection.device) {
                    self.suspend(notify);
                    return Err("The active device has no matching button assignment.".into());
                }
                self.retry.healthy(now);
                self.verify_only = false;
                notify.status(self.selection.device, true);
            }
            Ok(false) => {
                // A health check found the exact idle report. Suppress input
                // until a separate, fully checked recovery has completed.
                self.suspend(notify);
                self.retry = Retry::now(now);
            }
            Err(e) if e == BUSY || e == MISSING => {
                if e == MISSING {
                    let was_online = notify.signals.online(self.selection.device);
                    self.suspend(notify);
                    // Invalidate held and queued input immediately. After the
                    // first missed health probe, repeat the read-only check
                    // before considering any change to reporting.
                    if was_online {
                        self.verify_only = true;
                        self.retry.delay = MIN_DELAY;
                    }
                }
                self.retry.defer(now);
            }
            Err(e) => return Err(e),
        }
        Ok(())
    }
}

type CheckResult = (Option<Arc<Lease>>, Result<bool, String>);

// A borrowed report needs a lease for input even when no write was necessary.
// After a failure keep only leases that may have changed device state.
fn activated(lease: Arc<Lease>, result: Result<(), String>) -> CheckResult {
    match result {
        Ok(()) => (Some(lease), Ok(true)),
        Err(e) if lease.needs_restore() => (
            Some(lease),
            Err(format!("Could not enable device controls. {e}")),
        ),
        Err(e) => (None, Err(e)),
    }
}

// Always hand back the lease, including when a write was not acknowledged.
// The owner must join us before it can restore any temporary settings.
fn check(
    selection: Assignments,
    prior: Option<Arc<Lease>>,
    verify_only: bool,
    reserved: Option<u8>,
    signals: &Signals,
) -> CheckResult {
    if signals.interrupted() {
        return (prior, Err(CANCELLED.into()));
    }
    if let Some(lease) = prior {
        let result = lease.recheck(!verify_only, signals);
        return (Some(lease), result);
    }
    let new = match Lease::prepare(selection) {
        Ok(lease) if Some(lease.address().slot) == reserved => {
            return (
                None,
                Err("Two devices resolved to the same Bolt slot.".into()),
            );
        }
        Ok(lease) => Arc::new(lease),
        Err(e) => return (None, Err(e)),
    };
    let result = new.enable(signals);
    activated(new, result)
}

struct Pending {
    index: usize,
    worker: JoinHandle<CheckResult>,
}

struct Listener<'a> {
    devices: Vec<Device>,
    notify: &'a Delivery,
    pending: Option<Pending>,
    stream: Option<battery::Notifications>,
    receiver: Retry,
}

impl Listener<'_> {
    fn open(&mut self) -> Result<(), String> {
        check_owner()?;
        match battery::open_notifications() {
            Ok(stream) => self.stream = Some(stream),
            Err(e) if e == MISSING => self.receiver.defer(Instant::now()),
            Err(e) => return Err(e),
        }
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        self.open()?;
        if self.stream.is_none() {
            return Ok(());
        }
        // Complete all available read-only capability checks first. A
        // sleeping peripheral must not disable the other device.
        let mut reserved = None;
        for d in &mut self.devices {
            if self.notify.signals.stop.load(Ordering::Acquire) {
                return Err(CANCELLED.into());
            }
            match Lease::prepare(d.selection.clone()) {
                Ok(lease) => {
                    if Some(lease.address().slot) == reserved {
                        return Err("Two devices resolved to the same Bolt slot.".into());
                    }
                    reserved = Some(lease.address().slot);
                    d.lease = Some(Arc::new(lease));
                }
                Err(e) => d.update(self.notify, Err(e), Instant::now())?,
            }
        }
        for d in &mut self.devices {
            if let Some(lease) = d.lease.take() {
                let enabled = lease.enable(&self.notify.signals);
                let (lease, result) = activated(lease, enabled);
                d.lease = lease;
                d.update(self.notify, result, Instant::now())?;
            }
        }
        check_owner()
    }

    fn finish_check(&mut self, interrupt: bool) -> Result<(), String> {
        let Some(task) = self.pending.take() else {
            return Ok(());
        };
        if interrupt {
            self.notify
                .signals
                .cancel_check
                .store(true, Ordering::Release);
        }
        let (lease, result) = task
            .worker
            .join()
            .map_err(|_| "The Bolt device check ended unexpectedly.".to_string())?;
        let device = &mut self.devices[task.index];
        device.lease = lease;
        if self.notify.signals.interrupted() {
            self.notify
                .signals
                .cancel_check
                .store(false, Ordering::Release);
            // Ignore only a cancelled discovery or transient read. A conflict
            // or an uncertain write still stops the listener and requires review.
            return match result {
                Ok(_) => Ok(()),
                Err(e) if e == MISSING || e == BUSY || e == CANCELLED => Ok(()),
                Err(e) => Err(e),
            };
        }
        check_owner()?;
        device.update(self.notify, result, Instant::now())
    }

    fn apply_seen(&mut self, now: Instant) {
        let signals = &self.notify.signals;
        if signals.seen.load(Ordering::Acquire) == 0 {
            return;
        }
        let seen = signals.seen.swap(0, Ordering::AcqRel);
        for device in &mut self.devices {
            let id = device.selection.device;
            if seen & (1 << id) != 0 && !signals.online(id) {
                device.retry.expedite(now);
                if self.stream.is_none() {
                    self.receiver.expedite(now);
                }
            }
        }
    }

    fn maintenance(&mut self) -> Result<(), String> {
        if let Some(task) = &self.pending {
            if !task.worker.is_finished() {
                return Ok(());
            }
            self.finish_check(false)?;
        }
        let now = Instant::now();
        self.apply_seen(now);
        let Some((index, device)) = self
            .devices
            .iter()
            .enumerate()
            .filter(|(_, d)| d.retry.due <= now)
            .min_by_key(|(_, d)| d.retry.due)
        else {
            return Ok(());
        };
        check_owner()?;
        let selection = device.selection.clone();
        let verify_only = device.verify_only || self.notify.signals.online(selection.device);
        let prior = device.lease.clone();
        let reserved = self
            .devices
            .iter()
            .enumerate()
            .find(|(i, _)| *i != index)
            .and_then(|(_, other)| other.slot());
        let signals = self.notify.signals.clone();
        let worker = thread::Builder::new()
            .name("SideKey reconnect".into())
            .spawn(move || check(selection, prior, verify_only, reserved, &signals))
            .map_err(|e| e.to_string())?;
        self.pending = Some(Pending { index, worker });
        Ok(())
    }

    fn suspend(&mut self, wake: bool) -> Result<(), String> {
        self.stream = None;
        self.notify.signals.seen.store(0, Ordering::Release);
        for device in &mut self.devices {
            device.suspend(self.notify);
            device.retry = Retry::now(Instant::now());
        }
        // Keep the original leases across a lost handle. Never issue a blind
        // restore to a missing receiver, nor treat a failed restore as success.
        self.finish_check(true)?;
        if wake {
            self.receiver = Retry::now(Instant::now());
        } else {
            self.receiver.defer(Instant::now());
        }
        Ok(())
    }

    fn listen(&mut self, gestures: Buttons) -> Result<(), String> {
        let notify = self.notify;
        let mut checked = Instant::now();
        let mut early_timeouts = 0;
        while !notify.signals.stop.load(Ordering::Acquire) {
            if notify.signals.wake.load(Ordering::Acquire) {
                self.suspend(true)?;
                notify.signals.wake.store(false, Ordering::Release);
                continue;
            }
            if checked.elapsed() >= Duration::from_secs(2) {
                check_owner()?;
                checked = Instant::now();
            }
            if self.stream.is_none() {
                self.apply_seen(Instant::now());
                let remaining = self.receiver.due.saturating_duration_since(Instant::now());
                if !remaining.is_zero() {
                    thread::park_timeout(remaining.min(POLL));
                } else {
                    self.open()?;
                }
                continue;
            }
            self.maintenance()?;
            let before = Instant::now();
            let frame = self.stream.as_mut().unwrap().read(POLL);
            match frame {
                Ok(None) if before.elapsed() < Duration::from_millis(5) => {
                    early_timeouts += 1;
                    if early_timeouts >= 3 {
                        self.suspend(false)?;
                        early_timeouts = 0;
                    } else {
                        thread::park_timeout(Duration::from_millis(40));
                    }
                    continue;
                }
                Err(_) => {
                    self.suspend(false)?;
                    early_timeouts = 0;
                    continue;
                }
                _ => {
                    early_timeouts = 0;
                    self.receiver.delay = MIN_DELAY;
                }
            }
            let Ok(Some(frame)) = frame else { continue };
            let Some(device) = self
                .devices
                .iter_mut()
                .find(|d| d.accepts(&notify.signals, &frame))
            else {
                continue;
            };
            let lease = device.lease.as_ref().unwrap();
            if let Some(action) = device.buttons.process_with_direction(
                lease,
                frame,
                gestures,
                target(),
                Instant::now(),
            ) {
                check_owner()?;
                checked = Instant::now();
                if notify.signals.stop.load(Ordering::Acquire)
                    || notify.signals.wake.load(Ordering::Acquire)
                    || target() != action.1
                {
                    continue;
                }
                // SAFETY: only the listener ID is sent. No pointers cross threads.
                if !notify.queue(lease.device(), action)
                    || unsafe { PostMessageW(notify.window as HWND, EVENT, notify.id, 0) } == 0
                {
                    return Err("SideKey could not deliver the device action.".into());
                }
            }
        }
        Ok(())
    }

    fn shutdown(&mut self) -> Result<(), String> {
        self.stream = None;
        for d in &mut self.devices {
            d.suspend(self.notify);
        }
        let result = self.finish_check(true);
        let mut restored = true;
        for lease in self.devices.iter().rev().filter_map(|d| d.lease.as_ref()) {
            if lease.restore().is_err() {
                restored = false;
            }
        }
        if !restored {
            return Err("SideKey couldn’t verify button recovery. Power-cycle any affected device if its normal actions haven’t returned.".into());
        }
        result
    }
}

pub(super) fn run(
    cfg: Special,
    gestures: Buttons,
    notify: &Delivery,
    started: &mut Option<mpsc::Sender<Result<(), String>>>,
) -> Result<(), String> {
    let mut listener = Listener {
        devices: Assignments::requested(&cfg).map(Device::new).collect(),
        notify,
        pending: None,
        stream: None,
        receiver: Retry::now(Instant::now()),
    };
    let result = (|| {
        listener.start()?;
        started
            .take()
            .unwrap()
            .send(Ok(()))
            .map_err(|_| CANCELLED.to_string())?;
        listener.listen(gestures)
    })();
    listener.shutdown().and(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_reconnect_cannot_begin_discovery_or_arm_buttons() {
        let signals = Signals::default();
        let cfg = Special {
            thumb: Binding::preset(3),
            ..Default::default()
        };
        for flag in [&signals.stop, &signals.wake, &signals.cancel_check] {
            flag.store(true, Ordering::Release);
            let assignment = Assignments::requested(&cfg).next().unwrap();
            let (lease, result) = check(assignment, None, false, None, &signals);
            assert!(lease.is_none());
            assert_eq!(result, Err(CANCELLED.into()));
            flag.store(false, Ordering::Release);
        }
    }

    #[test]
    fn reconnect_backoff_is_bounded_and_resets_after_success() {
        let mut now = Instant::now();
        let mut retry = Retry::now(now);
        for gap in [2, 4, 8, 16, 32, 60, 60] {
            retry.defer(now);
            assert_eq!(retry.due.duration_since(now), Duration::from_secs(gap));
            now = retry.due;
        }
        retry.healthy(now);
        assert_eq!(retry.due.duration_since(now), HEALTH);
        retry.defer(now);
        assert_eq!(retry.due.duration_since(now), MIN_DELAY);
    }

    #[test]
    fn no_write_activation_keeps_routing_but_never_fakes_readiness() {
        let (_, notify) = Inbox::pair(1);
        let mut cfg = Special {
            thumb: Binding::preset(3),
            ..Default::default()
        };
        cfg.keys[4] = Binding::preset(4);
        let mut mouse = Device::new(Assignments::requested(&cfg).next().unwrap());
        let now = Instant::now();
        assert!(mouse.update(&notify, Ok(true), now).is_err());
        assert!(!notify.signals.online(0));
        mouse.lease = Some(Arc::new(Lease::fixture(&cfg, 1)));
        assert!(mouse.update(&notify, Ok(true), now).is_err());
        assert!(!notify.signals.online(0));
        let lease = Arc::new(Lease::fixture(&cfg, 0));
        assert!(!lease.needs_restore());
        let (active, result) = activated(lease.clone(), Ok(()));
        mouse.lease = active;
        mouse.update(&notify, result, now).unwrap();
        assert_eq!(mouse.slot(), Some(1));
        assert!(notify.signals.online(0));
        assert!(!notify.signals.online(1));
        let (failed, result) = activated(lease, Err(MISSING.into()));
        assert!(failed.is_none());
        assert_eq!(result, Err(MISSING.into()));
    }

    #[test]
    fn one_sleeping_device_or_a_busy_receiver_preserves_healthy_input() {
        let (_, notify) = Inbox::pair(1);
        let mut cfg = Special {
            thumb: Binding::preset(3),
            ..Default::default()
        };
        cfg.keys[4] = Binding::preset(4);
        let mut slots = Assignments::requested(&cfg).map(Device::new);
        let mut mouse = slots.next().unwrap();
        let mut keyboard = slots.next().unwrap();
        mouse.lease = Some(Arc::new(Lease::fixture(&cfg, 0)));
        keyboard.lease = Some(Arc::new(Lease::fixture(&cfg, 1)));
        let now = Instant::now();
        mouse.update(&notify, Ok(true), now).unwrap();
        keyboard.update(&notify, Err(MISSING.into()), now).unwrap();
        assert!(notify.signals.online(0));
        assert!(!notify.signals.online(1));
        keyboard.update(&notify, Ok(true), now).unwrap();
        mouse.update(&notify, Err(BUSY.into()), now).unwrap();
        assert!(notify.signals.online(0));
        assert!(notify.signals.online(1));
        mouse.update(&notify, Err(MISSING.into()), now).unwrap();
        assert!(!notify.signals.online(0));
        assert!(notify.signals.online(1));
        assert!(mouse.verify_only);
        assert_eq!(mouse.retry.due, now + MIN_DELAY);
        mouse.update(&notify, Ok(true), now).unwrap();
        assert!(!mouse.verify_only);
        keyboard.update(&notify, Ok(false), now).unwrap();
        assert!(notify.signals.online(0));
        assert!(!notify.signals.online(1));
        assert_eq!(keyboard.retry.due, now);
    }

    #[test]
    fn uncertain_reads_invalidate_input_and_only_retry_read_only_once() {
        let (inbox, notify) = Inbox::pair(1);
        let cfg = Special {
            thumb: Binding::preset(3),
            ..Default::default()
        };
        let now = Instant::now();
        let mut mouse = Device::new(Assignments::requested(&cfg).next().unwrap());
        mouse.lease = Some(Arc::new(Lease::fixture(&cfg, 0)));
        mouse.update(&notify, Ok(true), now).unwrap();
        assert!(notify.queue(0, (Binding::preset(3), 42, None)));
        mouse.update(&notify, Err(MISSING.into()), now).unwrap();
        assert_eq!(inbox.next(notify.id), None);
        assert!(mouse.verify_only);
        assert_eq!(mouse.retry.due, now + MIN_DELAY);
        mouse
            .update(&notify, Err(BUSY.into()), now + MIN_DELAY)
            .unwrap();
        assert!(mouse.verify_only);
        let next = mouse.retry.due;
        mouse.update(&notify, Err(MISSING.into()), next).unwrap();
        assert!(!mouse.verify_only);
        assert!(!notify.signals.online(0));
        assert!(mouse.retry.due > next + MIN_DELAY);
    }

    #[test]
    fn only_a_known_offline_press_can_expedite_and_it_never_dispatches() {
        let (inbox, notify) = Inbox::pair(1);
        let cfg = Special {
            thumb: Binding::preset(3),
            ..Default::default()
        };
        let mut mouse = Device::new(Assignments::requested(&cfg).next().unwrap());
        let mut frame = [0u8; 20];
        frame[..6].copy_from_slice(&[0x11, 1, 9, 0, 0, 0xc3]);
        assert!(!mouse.accepts(&notify.signals, &frame));
        mouse.lease = Some(Arc::new(Lease::fixture(&cfg, 0)));
        for (index, value) in [
            (0, 0x10),
            (1, 2),
            (2, 10),
            (3, 1),
            (3, 0x10),
            (5, 0),
            (5, 0xc4),
            (7, 1),
        ] {
            let mut other = frame;
            other[index] = value;
            assert!(!mouse.accepts(&notify.signals, &other));
        }
        assert_eq!(notify.signals.seen.load(Ordering::Acquire), 0);
        assert!(!mouse.accepts(&notify.signals, &frame));
        assert_eq!(notify.signals.seen.swap(0, Ordering::AcqRel), 1);
        assert!(!notify.signals.online(0));
        mouse.update(&notify, Ok(true), Instant::now()).unwrap();
        assert!(mouse.accepts(&notify.signals, &frame));
        assert_eq!(notify.signals.seen.load(Ordering::Acquire), 0);
        assert_eq!(inbox.next(notify.id), None);
    }

    #[test]
    fn battery_hints_advance_only_offline_slots_and_obey_rate_limits() {
        let (inbox, notify) = Inbox::pair(1);
        let service = Service {
            owner: std::ptr::null_mut(),
            inbox,
            thread: None,
        };
        let mut cfg = Special {
            thumb: Binding::preset(3),
            ..Default::default()
        };
        cfg.keys[4] = Binding::preset(4);
        let devices = Assignments::requested(&cfg).map(Device::new).collect();
        // Sample the clock after constructing both device retry gates.
        let now = Instant::now();
        let mut listener = Listener {
            devices,
            notify: &notify,
            pending: None,
            stream: None,
            receiver: Retry::now(now),
        };
        listener.receiver.due = now + MAX_DELAY;
        listener.devices[0].retry.due = now + MAX_DELAY;
        listener.devices[1].retry.due = now + MAX_DELAY;
        service.seen_devices([false, false]);
        listener.apply_seen(now);
        assert_eq!(listener.receiver.due, now + MAX_DELAY);
        service.seen_devices([true, false]);
        listener.apply_seen(now);
        assert_eq!(listener.receiver.due, now);
        assert_eq!(listener.devices[0].retry.due, now);
        assert_eq!(listener.devices[1].retry.due, now + MAX_DELAY);
        assert!(!notify.signals.online(0));
        listener.devices[0].retry.due = now + MAX_DELAY;
        let keyboard = &mut listener.devices[1];
        keyboard.lease = Some(Arc::new(Lease::fixture(&cfg, 1)));
        keyboard.update(&notify, Ok(true), now).unwrap();
        for ms in [1, 20, 120, 900] {
            service.seen_devices([true, true]);
            listener.apply_seen(now + Duration::from_millis(ms));
            assert_eq!(listener.devices[0].retry.due, now + MIN_DELAY);
            assert_eq!(listener.devices[1].retry.due, now + HEALTH);
            assert!(notify.signals.online(1));
        }
        service.wake();
        service.seen_devices([true, true]);
        assert_eq!(notify.signals.seen.load(Ordering::Acquire), 0);
    }

    #[test]
    fn only_known_transport_errors_allow_retry() {
        let (_, notify) = Inbox::pair(1);
        let mut cfg = Special::default();
        cfg.keys[4] = Binding::preset(4);
        let mut keyboard = Device::new(Assignments::requested(&cfg).next().unwrap());
        let now = Instant::now();
        for error in [
            "The assignment now belongs to another application.",
            "The device did not confirm this change.",
            "Could not restore device controls. Wake the device and check its Bolt connection.",
            CANCELLED,
        ] {
            assert!(keyboard.update(&notify, Err(error.into()), now).is_err());
            assert!(!notify.signals.online(1));
        }
    }
}
