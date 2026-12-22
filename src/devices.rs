//! Read Windows' list of present USB hardware IDs and the saved Options+ desktop
//! profile. A receiver is not proof that either wireless device is awake.
//! No HID handles, device configuration commands or per-application profiles.

use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    mem::size_of,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
        SetupDiGetDeviceRegistryPropertyW, DIGCF_ALLCLASSES, DIGCF_PRESENT, HDEVINFO,
        SPDRP_HARDWAREID, SP_DEVINFO_DATA,
    },
};

#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub device_name: String,
    pub receiver_present: bool,
    pub detail: String,
    /// Saved desktop actions in Back, Forward, Middle, Wheel left, Wheel right order.
    pub mappings: [String; 5],
    pub gesture: String,
    pub keyboard: String,
}

#[derive(Default, Clone, Debug)]
pub struct Preferences {
    pub mouse: Vec<(String, String)>,
    pub keyboard: Vec<(String, String)>,
}

fn saved_profile() -> Profile {
    std::env::var_os("LOCALAPPDATA")
        .and_then(|dir| read_settings(&Path::new(&dir).join(r"LogiOptionsPlus\settings.db")))
        .unwrap_or_default()
}

/// Only values explicitly stored by Options+. Missing settings stay absent.
pub fn preferences() -> Preferences {
    if cfg!(test) && std::env::var_os("SIDEKEY_LIVE_VIEW").is_none() {
        return Preferences::default();
    }
    saved_profile().preferences
}

pub fn detect() -> DeviceInfo {
    if cfg!(test) && std::env::var_os("SIDEKEY_LIVE_VIEW").is_none() {
        return Profile::default().describe(false);
    }
    saved_profile().describe(bolt_present())
}

pub fn desktop_snapshot() -> Option<(DeviceInfo, Preferences)> {
    let dir = std::env::var_os("LOCALAPPDATA")?;
    let profile = read_settings(&Path::new(&dir).join(r"LogiOptionsPlus\settings.db"))?;
    let prefs = profile.preferences.clone();
    Some((profile.describe(bolt_present()), prefs))
}

fn bolt_id(id: &[u16]) -> bool {
    const ID: &[u8] = br"USB\VID_046D&PID_C548";
    id.len() >= ID.len()
        && id
            .iter()
            .zip(ID)
            .all(|(&w, &expected)| u8::try_from(w).is_ok_and(|b| b.eq_ignore_ascii_case(&expected)))
        && (id.len() == ID.len() || id[ID.len()] == b'&' as u16)
}

struct DeviceList(HDEVINFO);
impl Drop for DeviceList {
    fn drop(&mut self) {
        // SAFETY: the valid information set belongs exclusively to this guard.
        unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

fn bolt_present() -> bool {
    // SAFETY: each call uses the owned SetupAPI information set, a correctly
    // sized device record and a stack buffer specified in bytes. We only ask
    // for hardware IDs, never the device instance ID or serial number.
    unsafe {
        let handle = SetupDiGetClassDevsW(
            null(),
            w!("USB"),
            null_mut(),
            DIGCF_ALLCLASSES | DIGCF_PRESENT,
        );
        if handle == -1 {
            return false;
        }
        let list = DeviceList(handle);
        let mut record = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        for index in 0..4096 {
            if SetupDiEnumDeviceInfo(list.0, index, &mut record) == 0 {
                break;
            }
            let mut ids = [0u16; 1024];
            let mut used = 0;
            if SetupDiGetDeviceRegistryPropertyW(
                list.0,
                &record,
                SPDRP_HARDWAREID,
                null_mut(),
                ids.as_mut_ptr().cast(),
                size_of::<[u16; 1024]>() as u32,
                &mut used,
            ) != 0
            {
                let len = (used as usize / 2).min(ids.len());
                if ids[..len].split(|&x| x == 0).any(bolt_id) {
                    return true;
                }
            }
        }
    }
    false
}

// Project only slots from the active desktop profile. Do not copy the JSON
// document out of SQLite, log it, or return custom labels, macros or paths.
const PROFILE_QUERY: &str = r#"
WITH cfg(doc) AS (
  SELECT CAST(file AS TEXT) FROM main.data WHERE length(file) BETWEEN 2 AND 4194304 LIMIT 1
), desktop(assignments) AS (
  SELECT json_extract(doc,'$."' || pk.value || '".assignments')
  FROM cfg, json_each(doc,'$.profile_keys') pk, json_each(doc,'$.applications.applications') app
  WHERE pk.type='text' AND instr(pk.value,'"')=0
    AND json_extract(app.value,'$.name')='APPLICATION_NAME_DESKTOP'
    AND json_extract(doc,'$."' || pk.value || '".applicationId')=json_extract(app.value,'$.applicationId')
    AND json_extract(doc,'$."' || pk.value || '".activeForApplication')=1
  LIMIT 1
)
SELECT substr(json_extract(a.value, '$.slotId'),1,64),
       substr(json_extract(a.value, '$.card.name'),1,64),
       substr(json_extract(a.value, '$.card.selectedNestedCard'),1,40),
       substr(json_extract(a.value, '$.card.mouseThumbWheelSettings.dir'),1,16),
       substr(CASE json_extract(a.value, '$.slotId')
         WHEN 'mx-master-3s-2b034_mouse_settings' THEN json_object(
           'level',json_extract(a.value,'$.card.mouseSettings.pointerSpeed.active.dpiLevel'))
         WHEN 'mx-master-3s-2b034_mouse_scroll_wheel_settings' THEN json_object(
           'direction',json_extract(a.value,'$.card.mouseScrollWheelSettings.dir'),
           'smart',json_type(a.value,'$.card.mouseScrollWheelSettings.smartshift.isEnabled'),
           'mode',json_extract(a.value,'$.card.mouseScrollWheelSettings.smartshift.mode'),
           'sensitivity',json_extract(a.value,'$.card.mouseScrollWheelSettings.smartshift.sensitivity'))
         WHEN 'mx-master-3s-2b034_mouse_thumb_wheel_settings' THEN json_object(
           'smooth',json_type(a.value,'$.card.mouseThumbWheelSettings.isSmooth'))
         WHEN 'mx-master-3s-2b034_c195' THEN json_object(
           'tap',json_extract(a.value,'$.card.nestedCards.virtual_desktops.nestedCards.click.name'))
         WHEN 'mx-keys-s-2b378_backlighting_settings' THEN json_object(
           'enabled',json_type(a.value,'$.card.backlightingSettings.enabled'),
           'powerSave',json_type(a.value,'$.card.backlightingSettings.powerSave'),
           'level',json_extract(a.value,'$.card.backlightingSettings.backlightLevel.currentBlLevel'),
           'maximum',json_extract(a.value,'$.card.backlightingSettings.backlightLevel.numLevels'),
           'mode',json_extract(a.value,'$.card.backlightingSettings.backlightLevel.currentBlMode'),
           'seconds',json_extract(a.value,'$.card.backlightingSettings.backlightDuration.durationData.multiplierForSecondsConversion'),
           'away',json_extract(a.value,'$.card.backlightingSettings.backlightDuration.manualDuration.bldHandsout'),
           'powered',json_extract(a.value,'$.card.backlightingSettings.backlightDuration.manualDuration.bldPowered'))
         WHEN 'mx-keys-s-2b378_keyboard_settings' THEN json_object(
           'system',json_type(a.value,'$.card.keyboardSettings.keepKeyboardInOsLayout'))
       END,1,512)
FROM desktop, json_each(assignments) AS a
WHERE json_extract(a.value, '$.slotId') GLOB 'mx-master-3s-2b034_*'
   OR json_extract(a.value, '$.slotId') GLOB 'mx-keys-s-2b378_*'
ORDER BY CASE
  WHEN json_extract(a.value,'$.slotId') LIKE '%_mouse_settings' THEN 0
  WHEN json_extract(a.value,'$.slotId') LIKE '%_settings' THEN 1
  ELSE 2 END
LIMIT 256
"#;

#[derive(Default)]
struct Profile {
    mouse: bool,
    keys: bool,
    actions: [Option<&'static str>; 3],
    gesture: Option<&'static str>,
    scroll: Option<bool>,
    reversed: Option<bool>,
    preferences: Preferences,
}

fn action(name: &str) -> &'static str {
    match name {
        "ASSIGNMENT_NAME_BACK" => "Back",
        "ASSIGNMENT_NAME_FORWARD" => "Forward",
        "ASSIGNMENT_NAME_MIDDLE_BUTTON" => "Middle click",
        "ASSIGNMENT_NAME_CUT" => "Cut",
        "ASSIGNMENT_NAME_COPY" => "Copy",
        "ASSIGNMENT_NAME_PASTE" => "Paste",
        "ASSIGNMENT_NAME_UNDO" => "Undo",
        "ASSIGNMENT_NAME_REDO" => "Redo",
        "ASSIGNMENT_NAME_TASK_VIEW" => "Task View",
        "ASSIGNMENT_NAME_HIDE_SHOW_DESKTOP" => "Show desktop",
        "ASSIGNMENT_NAME_PLAY_PAUSE" => "Play / pause",
        "ASSIGNMENT_NAME_VOLUME_MUTE" => "Mute",
        "ASSIGNMENT_NAME_GESTURE" => "Gesture",
        "ASSIGNMENT_NAME_MODE_SHIFT" => "Mode shift",
        "ASSIGNMENT_NAME_HORIZONTAL_SCROLL" => "Horizontal scroll",
        "ASSIGNMENT_NAME_CALCULATOR" => "Calculator",
        "ASSIGNMENT_NAME_LOCK" => "Lock computer",
        "ASSIGNMENT_NAME_ENABLE_DICTATION" => "Dictation",
        "ASSIGNMENT_NAME_EMOJIS_MENU" => "Emoji panel",
        "ASSIGNMENT_NAME_TOGGLE_MIC" => "Toggle microphone",
        "ASSIGNMENT_NAME_SCREEN_SNIP" => "Screen snip",
        "ASSIGNMENT_NAME_APP_MENU" => "App menu",
        _ => "Custom action",
    }
}

fn row(rows: &mut Vec<(String, String)>, label: &str, value: impl Into<String>) {
    if rows.len() < 12 && !rows.iter().any(|(name, _)| name == label) {
        rows.push((label.into(), value.into()));
    }
}

fn direction_label(value: &str) -> Option<&'static str> {
    match value {
        "STANDARD" => Some("Standard"),
        "INVERTED" | "REVERSE" | "REVERSED" => Some("Reversed"),
        _ => None,
    }
}

impl Profile {
    // The fifth SQLite column is a short projection, never the full card or
    // its macros. Numeric settings must be in range and strings are mapped
    // to static labels. In particular, DPI level 1 does not mean 1 DPI.
    fn dashboard(&mut self, slot: &str, name: &str, direction: &str, projection: &str) {
        let data: serde_json::Value = if projection.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_str(projection).unwrap_or_default()
        };
        let field = |key: &str| data[key].as_str().unwrap_or("");
        let number = |key: &str, max| data[key].as_u64().filter(|n| *n <= max);
        let switch = |rows: &mut Vec<(String, String)>, label: &str, key: &str| match field(key) {
            "true" => row(rows, label, "On"),
            "false" => row(rows, label, "Off"),
            _ => {}
        };
        let mouse = &mut self.preferences.mouse;
        let keyboard = &mut self.preferences.keyboard;
        match slot {
            "mx-master-3s-2b034_mouse_settings" => {
                if let Some(level) = number("level", 32) {
                    row(mouse, "Pointer speed", format!("DPI level {level}"));
                }
            }
            "mx-master-3s-2b034_mouse_scroll_wheel_settings" => {
                if let Some(label) = direction_label(field("direction")) {
                    row(mouse, "Scroll direction", label);
                }
                match field("mode") {
                    "RATCHET" => row(mouse, "Wheel mode", "Ratchet"),
                    "FREE_SPIN" | "FREESPIN" => row(mouse, "Wheel mode", "Free spin"),
                    _ => {}
                }
                switch(mouse, "SmartShift", "smart");
                if let Some(value) = number("sensitivity", 100) {
                    row(mouse, "SmartShift sensitivity", value.to_string());
                }
            }
            "mx-master-3s-2b034_mouse_thumb_wheel_settings" => {
                if let Some(label) = direction_label(direction) {
                    row(mouse, "Thumb direction", label);
                }
                switch(mouse, "Smooth side scroll", "smooth");
            }
            "mx-master-3s-2b034_thumb_wheel_adapter" => row(mouse, "Thumb wheel", action(name)),
            "mx-master-3s-2b034_c196" => row(mouse, "Top button", action(name)),
            "mx-master-3s-2b034_c195" => {
                if let Some(gesture) = self.gesture {
                    row(mouse, "Thumb button", gesture);
                    if gesture == "Virtual desktops" && !field("tap").is_empty() {
                        row(mouse, "Gesture tap", action(field("tap")));
                    }
                }
            }
            "mx-keys-s-2b378_backlighting_settings" => {
                match (field("enabled"), field("mode")) {
                    ("true", "BLModeAutomatic") => row(keyboard, "Backlighting", "Automatic"),
                    ("true", "BLModeManual") => row(keyboard, "Backlighting", "Manual"),
                    _ => switch(keyboard, "Backlighting", "enabled"),
                }
                if let Some(max) = number("maximum", 100).filter(|n| *n > 0) {
                    if let Some(level) = number("level", max) {
                        row(keyboard, "Brightness", format!("{level} of {max}"));
                    }
                }
                switch(keyboard, "Power saving", "powerSave");
                if let Some(unit) = number("seconds", 60).filter(|n| *n > 0) {
                    for (key, label) in [("away", "Hands away"), ("powered", "On USB power")] {
                        if let Some(n) = number(key, 3600 / unit).filter(|n| *n > 0) {
                            let seconds = n * unit;
                            let duration = if seconds % 60 == 0 {
                                format!("{} min", seconds / 60)
                            } else {
                                format!("{seconds} s")
                            };
                            row(keyboard, label, duration);
                        }
                    }
                }
            }
            "mx-keys-s-2b378_keyboard_settings" => {
                switch(keyboard, "Use system layout", "system");
            }
            "mx-keys-s-2b378_c259" => row(keyboard, "F5", action(name)),
            "mx-keys-s-2b378_c264" => row(keyboard, "F6", action(name)),
            "mx-keys-s-2b378_c284" => row(keyboard, "F7", action(name)),
            "mx-keys-s-2b378_c10" => row(keyboard, "Calculator key", action(name)),
            "mx-keys-s-2b378_c266" => row(keyboard, "Capture key", action(name)),
            "mx-keys-s-2b378_c111" => row(keyboard, "Lock key", action(name)),
            _ => {}
        }
    }

    fn add(&mut self, slot: &str, name: &str, preset: &str, direction: &str) {
        if slot.starts_with("mx-keys-s-2b378_") {
            self.keys = true;
        }
        let Some(control) = slot.strip_prefix("mx-master-3s-2b034_") else {
            return;
        };
        self.mouse = true;
        match control {
            "c83" => self.actions[0] = Some(action(name)),
            "c86" => self.actions[1] = Some(action(name)),
            "c82" => self.actions[2] = Some(action(name)),
            "c195" => {
                self.gesture = Some(if name != "ASSIGNMENT_NAME_GESTURE" {
                    action(name)
                } else {
                    match preset {
                        "virtual_desktops" => "Virtual desktops",
                        "arrange_windows" => "Arrange windows",
                        "window_management" => "Window management",
                        "media_control" => "Media control",
                        "application_navigation" => "App navigation",
                        "pan" => "Pan",
                        "zoom_rotate" => "Zoom and rotate",
                        _ => "Custom gesture",
                    }
                });
            }
            "thumb_wheel_adapter" => {
                self.scroll = Some(name == "ASSIGNMENT_NAME_HORIZONTAL_SCROLL")
            }
            "mouse_thumb_wheel_settings" => {
                self.reversed = match direction {
                    "STANDARD" => Some(false),
                    "INVERTED" | "REVERSE" | "REVERSED" => Some(true),
                    _ => None,
                };
            }
            _ => {}
        }
    }

    fn describe(self, receiver_present: bool) -> DeviceInfo {
        let receiver = if receiver_present {
            "Bolt receiver detected"
        } else {
            "Bolt receiver not detected"
        };
        let summary = if self.mouse {
            "MX Master 3S profile"
        } else {
            "No matching mouse profile"
        };
        let wheel = match (self.scroll, self.reversed) {
            (Some(true), Some(false)) => ["Scroll left", "Scroll right"],
            (Some(true), Some(true)) => ["Scroll right", "Scroll left"],
            (Some(false), _) => ["Custom action"; 2],
            _ => ["Unknown"; 2],
        };
        DeviceInfo {
            device_name: if self.mouse {
                "MX Master 3S"
            } else {
                "Windows mouse"
            }
            .into(),
            receiver_present,
            detail: format!("{receiver} • {summary}"),
            mappings: [
                self.actions[0].unwrap_or("Unknown"),
                self.actions[1].unwrap_or("Unknown"),
                self.actions[2].unwrap_or("Unknown"),
                wheel[0],
                wheel[1],
            ]
            .map(str::to_owned),
            gesture: self.gesture.unwrap_or("Unknown").into(),
            keyboard: if self.keys { "MX Keys S" } else { "Unknown" }.into(),
        }
    }
}

// Windows supplies this SQLite ABI. Opening with READONLY (and without
// CREATE) permits committed WAL pages to be seen, unlike immutable=1.
#[link(name = "winsqlite3")]
unsafe extern "C" {
    fn sqlite3_open_v2(
        path: *const c_char,
        db: *mut *mut c_void,
        flags: c_int,
        vfs: *const c_char,
    ) -> c_int;
    fn sqlite3_close_v2(db: *mut c_void) -> c_int;
    fn sqlite3_db_readonly(db: *mut c_void, schema: *const c_char) -> c_int;
    fn sqlite3_prepare_v2(
        db: *mut c_void,
        sql: *const c_char,
        len: c_int,
        stmt: *mut *mut c_void,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_finalize(stmt: *mut c_void) -> c_int;
    fn sqlite3_step(stmt: *mut c_void) -> c_int;
    fn sqlite3_column_text(stmt: *mut c_void, col: c_int) -> *const c_char;
}

const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;
const SQLITE_OPEN_READONLY: c_int = 1;

struct Db(*mut c_void);
impl Drop for Db {
    fn drop(&mut self) {
        // SAFETY: SQLite allows closing null and failed-open handles.
        unsafe { sqlite3_close_v2(self.0) };
    }
}

struct Statement(*mut c_void);
impl Drop for Statement {
    fn drop(&mut self) {
        // SAFETY: guard owns the prepared statement, including a null statement.
        unsafe { sqlite3_finalize(self.0) };
    }
}

impl Db {
    fn prepare(&self, query: &str) -> Option<Statement> {
        let query = CString::new(query).ok()?;
        let mut stmt = Statement(null_mut());
        // SAFETY: the query is NUL terminated and SQLite copies it during prepare.
        let rc = unsafe { sqlite3_prepare_v2(self.0, query.as_ptr(), -1, &mut stmt.0, null_mut()) };
        (rc == 0 && !stmt.0.is_null()).then_some(stmt)
    }

    fn profile(&self) -> Option<Profile> {
        let stmt = self.prepare(PROFILE_QUERY)?;
        let mut p = Profile::default();
        // SAFETY: all five bounded text columns are read on the current row
        // before stepping, finalization or any conversions on the same column.
        unsafe {
            loop {
                match sqlite3_step(stmt.0) {
                    SQLITE_ROW => {
                        let col = |n| {
                            let s = sqlite3_column_text(stmt.0, n);
                            if s.is_null() {
                                ""
                            } else {
                                CStr::from_ptr(s).to_str().unwrap_or("")
                            }
                        };
                        let (slot, name, preset, direction) = (col(0), col(1), col(2), col(3));
                        p.add(slot, name, preset, direction);
                        p.dashboard(slot, name, direction, col(4));
                    }
                    SQLITE_DONE => return Some(p),
                    _ => return None,
                }
            }
        }
    }
}

fn read_settings(path: &Path) -> Option<Profile> {
    if !path.is_file() || path.symlink_metadata().ok()?.file_type().is_symlink() {
        return None;
    }
    let file = CString::new(path.to_str()?).ok()?;
    let mut db = Db(null_mut());
    // SAFETY: SQLite returns a private handle exclusively owned by the guard.
    // No URI interpretation, no custom VFS, no write access and no retries.
    unsafe {
        if sqlite3_open_v2(file.as_ptr(), &mut db.0, SQLITE_OPEN_READONLY, null()) != 0
            || db.0.is_null()
            || sqlite3_db_readonly(db.0, c"main".as_ptr()) != 1
        {
            return None;
        }
        for sql in [
            "PRAGMA query_only=ON",
            "PRAGMA trusted_schema=OFF",
            "PRAGMA temp_store=MEMORY",
        ] {
            let s = db.prepare(sql)?;
            if sqlite3_step(s.0) != SQLITE_DONE {
                return None;
            }
        }
    }
    db.profile()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receiver_matches_only_the_target_usb_product() {
        for (s, expected) in [
            (r"USB\VID_046D&PID_C548", true),
            (r"usb\vid_046d&pid_c548&rev_0001", true),
            (r"USB\VID_046D&PID_C5480", false),
            (r"USB\VID_046D&PID_0AFE", false),
            (r"HID\VID_046D&PID_C548", false),
            ("", false),
        ] {
            assert_eq!(bolt_id(&s.encode_utf16().collect::<Vec<_>>()), expected);
        }
    }

    #[test]
    fn missing_or_unrecognized_profile_never_implies_a_paired_mouse() {
        let mut p = Profile::default();
        p.add("other_c83", "ASSIGNMENT_NAME_BACK", "", "");
        let info = p.describe(true);
        assert_eq!(info.device_name, "Windows mouse");
        assert!(info.receiver_present);
        assert_eq!(info.mappings, ["Unknown"; 5]);
        assert!(info.detail.chars().count() <= 60);
    }

    #[test]
    fn saved_assignments_are_allowlisted_and_wheel_direction_is_observed() {
        let mut p = Profile::default();
        p.add("mx-master-3s-2b034_c83", "Private title", "", "");
        p.add(
            "mx-master-3s-2b034_c195",
            "ASSIGNMENT_NAME_GESTURE",
            "virtual_desktops",
            "",
        );
        p.add(
            "mx-master-3s-2b034_mouse_thumb_wheel_settings",
            "",
            "",
            "INVERTED",
        );
        p.add(
            "mx-master-3s-2b034_thumb_wheel_adapter",
            "ASSIGNMENT_NAME_HORIZONTAL_SCROLL",
            "",
            "",
        );
        p.add("mx-keys-s-2b378_c10", "", "", "");
        let info = p.describe(false);
        assert_eq!(info.keyboard, "MX Keys S");
        assert_eq!(info.gesture, "Virtual desktops");
        assert_eq!(info.mappings[0], "Custom action");
        assert_eq!(&info.mappings[3..], ["Scroll right", "Scroll left"]);
        assert!(!format!("{info:?}").contains("Private title"));
        assert!(!info.receiver_present);
        assert!(info.detail.chars().count() <= 60);
    }

    #[test]
    fn preferences_exclude_custom_text_and_malformed_values() {
        let mut p = Profile::default();
        p.dashboard(
            "mx-master-3s-2b034_mouse_scroll_wheel_settings",
            "",
            "",
            r#"{"direction":"Private title","smart":"invalid","sensitivity":9999}"#,
        );
        p.dashboard(
            "mx-keys-s-2b378_backlighting_settings",
            "",
            "",
            r#"{"seconds":0,"powered":99,"maximum":8,"level":20}"#,
        );
        p.dashboard("mx-keys-s-2b378_c259", "Private title", "", "");
        assert!(p.preferences.mouse.is_empty());
        assert_eq!(
            p.preferences.keyboard,
            vec![("F5".into(), "Custom action".into())]
        );
    }

    #[test]
    fn sqlite_selects_only_enabled_desktop_assignments() {
        let mut db = Db(null_mut());
        let mut fixture = serde_json::json!({
            "applications":{"applications":[{"name":"APPLICATION_NAME_DESKTOP","applicationId":"desk"}]},
            "profile_keys":["app","old","profile/desktop"],
            "app":{"applicationId":"editor","activeForApplication":true,"assignments":[{"slotId":"mx-master-3s-2b034_c83","card":{"name":"ASSIGNMENT_NAME_UNDO"}}]},
            "old":{"applicationId":"desk","activeForApplication":false,"assignments":[{"slotId":"mx-master-3s-2b034_c83","card":{"name":"ASSIGNMENT_NAME_REDO"}}]},
            "profile/desktop":{"applicationId":"desk","activeForApplication":true,"assignments":[
                {"slotId":"mx-master-3s-2b034_c83","card":{"name":"ASSIGNMENT_NAME_BACK"}},
                {"slotId":"mx-master-3s-2b034_c86","card":{"name":"ASSIGNMENT_NAME_FORWARD"}},
                {"slotId":"mx-master-3s-2b034_c82","card":{"name":"ASSIGNMENT_NAME_MIDDLE_BUTTON"}},
                {"slotId":"mx-master-3s-2b034_mouse_thumb_wheel_settings","card":{"mouseThumbWheelSettings":{"dir":"STANDARD"}}},
                {"slotId":"mx-master-3s-2b034_thumb_wheel_adapter","card":{"name":"ASSIGNMENT_NAME_HORIZONTAL_SCROLL"}}
            ]}
        });
        let controls = fixture["profile/desktop"]["assignments"]
            .as_array_mut()
            .unwrap();
        controls.push(serde_json::json!({
            "slotId":"mx-master-3s-2b034_mouse_scroll_wheel_settings",
            "card":{"mouseScrollWheelSettings":{"smartshift":{"isEnabled":false,"sensitivity":45}}}
        }));
        controls.push(serde_json::json!({
            "slotId":"mx-keys-s-2b378_backlighting_settings",
            "card":{"backlightingSettings":{
                "enabled":true,
                "backlightLevel":{"currentBlMode":"BLModeAutomatic","currentBlLevel":6,"numLevels":8},
                "backlightDuration":{"durationData":{"multiplierForSecondsConversion":5},
                                     "manualDuration":{"bldHandsout":4,"bldPowered":36}}
            }}
        }));
        // SAFETY: tests only use an anonymous, disposable in-memory database.
        unsafe {
            assert_eq!(
                sqlite3_open_v2(c":memory:".as_ptr(), &mut db.0, 2 | 4, null()),
                0
            );
            for sql in [
                "CREATE TABLE data(file BLOB)".to_owned(),
                format!("INSERT INTO data VALUES(CAST('{fixture}' AS BLOB))"),
                "PRAGMA query_only=ON".to_owned(),
            ] {
                let s = db.prepare(&sql).unwrap();
                assert_eq!(sqlite3_step(s.0), SQLITE_DONE);
            }
        }
        let p = db.profile().unwrap();
        assert!(p
            .preferences
            .mouse
            .contains(&("SmartShift".into(), "Off".into())));
        assert_eq!(
            p.preferences.keyboard,
            vec![
                ("Backlighting".into(), "Automatic".into()),
                ("Brightness".into(), "6 of 8".into()),
                ("Hands away".into(), "20 s".into()),
                ("On USB power".into(), "3 min".into()),
            ]
        );
        assert_eq!(
            p.describe(true).mappings,
            [
                "Back",
                "Forward",
                "Middle click",
                "Scroll left",
                "Scroll right"
            ]
        );
    }
}
