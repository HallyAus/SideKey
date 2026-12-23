//! Schedule work on the existing hook thread, never inside the mouse callback.
use super::*;

impl Runtime {
    pub(super) unsafe fn queue(&mut self, decision: Decision, target: usize) -> bool {
        if self.pending.len() >= 64 || PostThreadMessageW(GetCurrentThreadId(), DISPATCH, 0, 0) == 0
        {
            return false;
        }
        self.pending.push_back((decision, target, GetTickCount()));
        self.native |= matches!(decision, Decision::Click(..));
        true
    }

    pub(super) fn sync_timer(&mut self) {
        self.pending_changed();
        unsafe {
            // No timer or polling for the default map or between presses.
            match (self.router.timed(), self.timer) {
                (true, 0) => {
                    self.timer = SetTimer(null_mut(), 0, 25, None);
                    if self.timer == 0 {
                        self.router.cancel();
                        PostMessageW(self.window as HWND, FAILED, 0, 0);
                    }
                }
                (false, id) if id != 0 => {
                    KillTimer(null_mut(), id);
                    self.timer = 0;
                }
                _ => {}
            }
            let visible = self.router.guide_visible();
            if visible != self.guide {
                self.guide = visible;
                PostMessageW(
                    self.window as HWND,
                    GUIDE_VISIBILITY,
                    visible as usize,
                    self.target as isize,
                );
            }
        }
    }
}

pub(super) unsafe fn tick(id: usize) {
    let now = GetTickCount();
    let focus = GetForegroundWindow() as usize;
    let mut pos = POINT::default();
    let ready = GetCursorPos(&mut pos) != 0 && !modifier_down();
    let over = GetAncestor(WindowFromPoint(pos), GA_ROOT) as usize;
    ACTIVE.with(|s| {
        let mut state = s.borrow_mut();
        let Some(rt) = state.as_mut() else { return };
        if id == 0
            || id != rt.timer
            || rt.stopped.load(Ordering::Acquire)
            || rt.suspended.load(Ordering::Acquire)
        {
            return;
        }
        let target = if ready && over != rt.window && focus == rt.target {
            focus
        } else {
            0
        };
        for (i, vk) in [VK_XBUTTON1, VK_XBUTTON2, VK_MBUTTON]
            .into_iter()
            .enumerate()
        {
            let down = GetAsyncKeyState(vk as i32) < 0;
            let action = rt.router.tick(i, now, (pos.x, pos.y), target, down);
            if action != Decision::Consume && !rt.queue(action, target) {
                PostMessageW(rt.window as HWND, FAILED, 0, 0);
            }
        }
        rt.sync_timer();
    });
}

fn mouse_frame(flags: u32, data: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                mouseData: data,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

fn click(i: usize) -> [INPUT; 2] {
    if i == 2 {
        [MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP].map(|flag| mouse_frame(flag, 0))
    } else {
        let button = if i == 0 { XBUTTON1 } else { XBUTTON2 };
        [MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP].map(|flag| mouse_frame(flag, u32::from(button)))
    }
}

// Windows reports wheel data in signed 16 bit packets. Split extreme deltas
// so a large positive delta can never wrap into the opposite direction.
fn wheel(mut delta: i32) -> impl Iterator<Item = INPUT> {
    std::iter::from_fn(move || {
        if delta == 0 {
            return None;
        }
        let packet = delta.clamp(i32::from(i16::MIN), i32::from(i16::MAX));
        delta -= packet;
        Some(mouse_frame(MOUSEEVENTF_WHEEL, packet as u32))
    })
}

pub(super) unsafe fn deliver(
    window: HWND,
    decision: Decision,
    target: usize,
    quit: &AtomicBool,
    sleeping: &AtomicBool,
) -> bool {
    let current = || {
        target != 0
            && !quit.load(Ordering::Acquire)
            && !sleeping.load(Ordering::Acquire)
            && GetForegroundWindow() as usize == target
            && !modifier_down()
    };
    if !current() {
        return true;
    }
    if let Decision::Send(binding, count) = decision {
        if binding.ui_action() {
            return PostMessageW(window, UI_ACTION, binding.action as usize, target as isize) != 0;
        }
        for _ in 0..count {
            if !current() {
                break;
            }
            if !emit(binding, target) {
                return false;
            }
        }
        return true;
    }
    // Native click fallback and vertical scrolling require the original app
    // to be both active and under the pointer, including after any tap delay.
    let mut pos = POINT::default();
    if GetCursorPos(&mut pos) == 0 || GetAncestor(WindowFromPoint(pos), GA_ROOT) as usize != target
    {
        return true;
    }
    let size = size_of::<INPUT>() as i32;
    match decision {
        Decision::Click(i, origin) if near_click(origin, (pos.x, pos.y)) => {
            let frames = click(i);
            let sent = SendInput(2, frames.as_ptr(), size);
            if sent == 1 {
                SendInput(1, &frames[1], size);
            }
            sent == 2
        }
        Decision::Scroll(delta) => {
            for packet in wheel(delta) {
                if !current() {
                    break;
                }
                if SendInput(1, &packet, size) != 1 {
                    return false;
                }
            }
            true
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_clicks_are_balanced_and_wheel_frames_preserve_large_signed_deltas() {
        for i in 0..3 {
            let [down, up] = click(i).map(|v| unsafe { v.Anonymous.mi });
            assert_eq!(down.mouseData, [1, 2, 0][i]);
            assert_eq!(up.mouseData, down.mouseData);
            assert_eq!(
                down.dwFlags,
                if i == 2 {
                    MOUSEEVENTF_MIDDLEDOWN
                } else {
                    MOUSEEVENTF_XDOWN
                }
            );
            assert_eq!(
                up.dwFlags,
                if i == 2 {
                    MOUSEEVENTF_MIDDLEUP
                } else {
                    MOUSEEVENTF_XUP
                }
            );
        }
        for delta in [1, 120, -120, 98_304, -98_304] {
            let sum = wheel(delta)
                .map(|packet| {
                    let data = unsafe { packet.Anonymous.mi };
                    assert_eq!(data.dwFlags, MOUSEEVENTF_WHEEL);
                    i32::from(data.mouseData as i16)
                })
                .sum::<i32>();
            assert_eq!(sum, delta);
        }
    }
}
