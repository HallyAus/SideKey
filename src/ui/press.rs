//! Ordinary mouse buttons and vertical scrolling share the selected app profile.
use super::*;

const SPEED: u32 = PRESSES + 1;
const REVERSE: u32 = SPEED + SCROLL_SPEEDS.len() as u32;

impl App {
    pub(in crate::ui) unsafe fn assign_press(&self, slot: usize, binding: Binding) {
        let changed = self.edit.borrow_mut().profiles[self.index.get()].set_press(slot, binding);
        if !changed {
            self.prompt("Choose a valid action for this press.");
            return;
        }
        self.status.set("");
        self.drawer(None);
    }

    pub(in crate::ui) unsafe fn press_command(&self, id: u32) {
        let index = self.index.get();
        {
            let mut cfg = self.edit.borrow_mut();
            let p = &mut cfg.profiles[index];
            match id {
                RESET => {
                    p.buttons[..3].fill(Binding::default());
                    p.double = Default::default();
                    p.hold = Default::default();
                    p.scroll = Scroll::default();
                }
                REVERSE => p.scroll.reverse = !p.scroll.reverse,
                _ if (SPEED..REVERSE).contains(&id) => {
                    p.scroll.speed = SCROLL_SPEEDS[(id - SPEED) as usize]
                }
                _ => return,
            }
        }
        if id == RESET {
            self.refresh(index);
        } else {
            self.status.set("");
            self.invalidate();
        }
    }
}

impl Canvas<'_> {
    pub(super) unsafe fn presses(&self) {
        let app = self.app;
        let open = app.slot.get().is_some();
        let (x, width, legend) = if open {
            (20, 635, 109)
        } else {
            (242, 746, 134)
        };
        let r = |l, y, w, h| self.rect(x + l, y, w, h);
        let cell = (width - legend) / 3;
        self.text("Button presses", 5, WHITE, r(0, 73, 205, 32), DT_LEFT);
        self.text(
            "Double within 300 ms    ·    Hold for 0.5 seconds",
            0,
            FAINT,
            r(207, 73, width - 207, 32),
            DT_RIGHT,
        );
        self.fill(r(0, 114, width, 1), PANEL);

        let (scroll, middle_extra) = {
            let cfg = app.edit.borrow();
            let p = &cfg.profiles[app.index.get()];
            (p.scroll, p.double[2].action != 0 || p.hold[2].action != 0)
        };
        self.text("BUTTON", 4, FAINT, r(0, 120, legend, 33), DT_LEFT);
        for (i, name) in DEFAULTS[..3].iter().enumerate() {
            let y = 156 + i as i32 * 55;
            self.text(name, 2, WHITE, r(0, y, legend - 4, 46), DT_LEFT);
        }
        for (mode, heading) in ["SINGLE", "DOUBLE", "HOLD"].into_iter().enumerate() {
            let left = legend + mode as i32 * cell + 4;
            self.text(heading, 4, FAINT, r(left, 120, cell - 8, 33), DT_CENTER);
            for row in 0..3 {
                let slot = mode * 3 + row;
                let y = 156 + row as i32 * 55;
                let id = ROW + slot as u32;
                let selected = app.slot.get() == Some(slot);
                let over = app.hover.get() == id;
                let b = app.binding(slot);
                let label = if b.action == 0 {
                    if mode == 0 {
                        "System default".into()
                    } else {
                        "Off".into()
                    }
                } else {
                    app.label(b)
                };
                let ink = if selected {
                    BLACK
                } else if over {
                    MINT
                } else if b.action == 0 {
                    FAINT
                } else {
                    WHITE
                };
                let bounds = r(left, y, cell - 8, 46);
                self.tile(id, bounds, 8, selected);
                self.text(
                    &label,
                    if b.action == 0 || open { 0 } else { 2 },
                    ink,
                    r(left + 6, y, cell - 40, 46),
                    DT_CENTER,
                );
                let arrow = x + left + cell - 28;
                self.stroke(
                    &[(arrow, y + 20), (arrow + 4, y + 24), (arrow + 8, y + 20)],
                    if selected { BLACK } else { FAINT },
                    1,
                );
            }
        }
        let middle_warning = middle_extra || matches!(app.slot.get(), Some(5 | 8));
        let hint = match app.slot.get() {
            _ if middle_warning => "Assigning Double or Hold to Middle click disables dragging with the middle button.",
            Some(3..=5) => "A single press waits 300 ms only when you assign a double press.",
            Some(6..=8) => "Choose Shortcut guide to see your shortcuts until you release the button.",
            _ => "Choose Shortcut guide under Hold to see the active app’s shortcuts while you hold the button.",
        };
        self.text(
            hint,
            0,
            if middle_warning { AMBER } else { FAINT },
            r(0, 318, width, 30),
            DT_LEFT,
        );

        self.surface(r(0, 360, width, 121), 12, ROW_BG, PANEL);
        self.text("Vertical scroll", 5, WHITE, r(18, 371, 205, 31), DT_LEFT);
        self.text(
            "Reverse direction",
            0,
            FAINT,
            r(width - 254, 371, 140, 31),
            DT_RIGHT,
        );
        self.btn(
            REVERSE,
            if scroll.reverse { "ON" } else { "OFF" },
            r(width - 105, 371, 85, 31),
            0,
        );
        self.text("Speed", 2, WHITE, r(18, 418, 72, 41), DT_LEFT);
        let stride = (width - 111) / SCROLL_SPEEDS.len() as i32;
        for (i, speed) in SCROLL_SPEEDS.iter().enumerate() {
            let rect = r(93 + i as i32 * stride, 418, stride - 6, 41);
            let selected = scroll.speed == *speed;
            self.tile(SPEED + i as u32, rect, 7, selected);
            self.text(
                &format!("{speed}%"),
                2,
                if selected { BLACK } else { WHITE },
                rect,
                DT_CENTER,
            );
        }
        if !open {
            self.footer();
        }
    }
}
