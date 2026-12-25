use super::*;
use crate::{
    maintenance::{self, Destination},
    share::{self, Item, Kind},
};
use std::{
    os::windows::ffi::OsStringExt,
    sync::{Arc, Mutex as Lock},
};

pub(super) enum Finished {
    Items(Vec<Item>, bool),
    Profile(Box<Config>),
    Text(String),
    Saved,
    ListUnavailable,
}
#[derive(Default)]
pub(super) struct Board {
    pub busy: Cell<bool>,
    pub items: RefCell<Vec<Item>>,
    pub offset: Cell<usize>,
    result: Arc<Lock<Option<Result<Finished, String>>>>,
}
unsafe fn file_dialog(h: HWND, name: Option<&str>) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    if let Some(n) = name {
        let proposed = wide(n);
        if proposed.len() >= buf.len() {
            return None;
        }
        buf[..proposed.len()].copy_from_slice(&proposed);
    }
    let mut d = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: h,
        lpstrFilter: w!("All files\0*.*\0"),
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        lpstrTitle: if name.is_some() {
            w!("Save a new copy")
        } else {
            w!("Choose a file to share through personal OneDrive")
        },
        Flags: OFN_PATHMUSTEXIST
            | OFN_DONTADDTORECENT
            | OFN_NOCHANGEDIR
            | if name.is_none() { OFN_FILEMUSTEXIST } else { 0 },
        ..Default::default()
    };
    let ok = if name.is_some() {
        GetSaveFileNameW(&mut d)
    } else {
        GetOpenFileNameW(&mut d)
    };
    if ok == 0 {
        return None;
    }
    let end = buf.iter().position(|&u| u == 0)?;
    Some(PathBuf::from(std::ffi::OsString::from_wide(&buf[..end])))
}
fn published(base: &std::path::Path) -> Finished {
    match share::latest_local(base) {
        Ok(list) => Finished::Items(list, true),
        Err(_) => Finished::ListUnavailable,
    }
}

fn handoff_warning(dest: Destination, verified: bool, busy: bool) -> Option<&'static str> {
    match dest {
        Destination::OptionsPlus if !verified => {
            Some("SideKey could not verify Logi Options+. You can keep your shortcuts running.")
        }
        Destination::OptionsPlus | Destination::Bluetooth if busy => {
            Some("Pause hardware shortcuts, cancel any edge switch and wait for current device checks to finish first.")
        }
        _ => None,
    }
}

impl App {
    unsafe fn job(&self, f: impl FnOnce(PathBuf) -> Result<Finished, String> + Send + 'static) {
        if self.board.busy.replace(true) {
            return;
        }
        let target = self.h as usize;
        let work = self.board.result.clone();
        self.status.set("Working…");
        if std::thread::Builder::new()
            .name("SideKey transfers".into())
            .spawn(move || {
                let value = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    share::folder().and_then(f)
                }))
                .unwrap_or_else(|_| Err("Transfer interrupted.".into()));
                if let Ok(mut data) = work.lock() {
                    *data = Some(value)
                }
                PostMessageW(target as HWND, TRANSFER_DONE, 0, 0);
            })
            .is_err()
        {
            self.board.busy.set(false);
            self.status.set("Could not start transfer");
        }
        self.invalidate()
    }
    // A transfer finishes after command() has returned. Save the actual
    // draft at acceptance, including any edits made while the file loaded.
    pub(super) unsafe fn accept_profile(&self, mut new: Config) {
        new.retain_local(&self.edit.borrow());
        if new != *self.edit.borrow() {
            let previous = self.edit.replace(new);
            self.journal.borrow_mut().record(&previous);
        }
        self.refresh(0);
        self.page(HOME);
    }
    pub(super) unsafe fn transfer_done(&self) {
        self.board.busy.set(false);
        self.status.set("");
        let result = self
            .board
            .result
            .lock()
            .ok()
            .and_then(|mut data| data.take());
        match result{
            Some(Ok(Finished::Items(items,wrote)))=>{
                self.board.offset.set(0);self.board.items.replace(items);
                if wrote{self.status.set("Saved to sync folder")}
            }
            Some(Ok(Finished::ListUnavailable))=>self.prompt("Saved to the local OneDrive folder. The recent list is unavailable. Refresh the list after OneDrive syncs."),
            Some(Ok(Finished::Profile(cfg)))=>{
                if self.page.get()==SHARING&&msg(self.h,&format!("Load {} profiles into the editor? This replaces unsaved edits. Only load your own trusted profiles. Review actions before saving. Sign-in preferences will stay unchanged.",cfg.profiles.len()),MB_ICONWARNING|MB_YESNO|MB_DEFBUTTON2)==IDYES{
                    self.accept_profile(*cfg);
                }
            }
            Some(Ok(Finished::Text(s)))=>{
                if self.page.get()==SHARING&&msg(self.h,&format!("Replace the Windows clipboard with {} characters of synced text? Only paste content you trust.",s.chars().count()),MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2)==IDYES{
                    match share::clipboard::write(self.h,&s){Ok(())=>self.status.set("Copied to clipboard"),Err(e)=>self.prompt(&e)}
                }
            }
            Some(Ok(Finished::Saved))=>self.status.set("File saved"),
            Some(Err(e))=>self.prompt(&e),
            None=>self.status.set("Transfer interrupted"),
        }
        self.invalidate()
    }
    pub(super) unsafe fn transfer(&self, id: u32) {
        if self.board.busy.get() || self.page.get() != SHARING {
            return;
        }
        match id{
            SYNC_LOCAL=>self.job(|base|Ok(Finished::Items(share::latest_local(&base)?,false))),
            SYNC_REFRESH=>{
                if msg(self.h,"Check recent SideKey transfers in personal OneDrive? Windows may download online-only transfer files to this PC.",MB_YESNO|MB_DEFBUTTON2|MB_ICONQUESTION)==IDYES{
                    self.job(|base|Ok(Finished::Items(share::latest(&base)?,false)))
                }
            }
            SEND_TEXT=>{
                let text=match share::clipboard::read(self.h){
                    Ok(s)=>s,Err(e)=>{self.prompt(&e);return}
                };
                if msg(self.h,&format!("Send the {} characters captured from the clipboard to personal OneDrive? Text remains readable in your sync folder until deleted. Do not send passwords or private keys.",text.chars().count()),MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2)!=IDYES{return}
                self.job(move|base|{share::send_text(&base,&text)?;Ok(published(&base))})
            }
            SEND_FILE=>{
                let Some(p)=file_dialog(self.h,None)else{return};
                let details=match share::file_info(&p){Ok(d)=>d,Err(e)=>{self.prompt(&e);return}};
                if msg(self.h,&format!("Save a copy of {} ({} bytes) in your personal OneDrive folder for use on your devices?",details.name,details.size),MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2)==IDYES{
                    self.job(move|base|{share::send_file(&base,&p,&details)?;Ok(published(&base))})
                }
            }
            SEND_PROFILE=>{
                if msg(self.h,"Publish your current draft to personal OneDrive? This includes app paths, button assignments and plain text in your Smart Actions. Keep secrets out of your profiles.",MB_YESNO|MB_ICONWARNING|MB_DEFBUTTON2)==IDYES{
                    let draft=self.edit.borrow().clone();
                    self.job(move|base|{share::publish(&base,&draft)?;Ok(published(&base))})
                }
            }
            ITEM..=193=>{
                let idx=self.board.offset.get()+(id-ITEM)as usize;
                let Some(item)=self.board.items.borrow().get(idx).cloned()else{return};
                match item.header.kind{
                    Kind::Text=>self.job(move|base|Ok(Finished::Text(share::receive_text(&base,&item)?))),
                    Kind::Profiles=>self.job(move|base|Ok(Finished::Profile(Box::new(share::profiles(&base,&item,false)?)))),
                    Kind::File=>{
                        if msg(self.h,&format!("Save a new copy of {} ({} bytes)? Only save files from devices you trust. SideKey will not open the file.",item.header.name,item.header.size),MB_ICONWARNING|MB_YESNO|MB_DEFBUTTON2)!=IDYES{return}
                        if let Some(p)=file_dialog(self.h,Some(&item.header.name)){
                            self.job(move|base|{share::receive_file(&base,&item,&p)?;Ok(Finished::Saved)})
                        }
                    }
                }
            }
            OLDER|NEWER=>{
                let off=self.board.offset.get();
                if id==NEWER{self.board.offset.set(off.saturating_sub(4))}
                else if off+4<self.board.items.borrow().len(){self.board.offset.set(off+4)}
                self.invalidate()
            }
            _=>{}
        }
    }
    pub(super) unsafe fn device_tool(&self, id: u32) {
        if self.page.get() != TOOLS {
            return;
        }
        let dest = match id {
            201 => Destination::OptionsPlus,
            202 => Destination::Bolt,
            203 => Destination::Bluetooth,
            204 => Destination::Firmware,
            205 => Destination::Recovery,
            206 => Destination::Download,
            207 => Destination::MouseRelease,
            208 => Destination::KeyboardRelease,
            _ => return,
        };
        // The companion may have been removed while the page was open.
        let verified = dest != Destination::OptionsPlus || maintenance::available();
        if !verified {
            self.options_available.set(false);
            self.invalidate();
        }
        let busy = || {
            self.service.borrow().is_some() || self.reading.get() || self.edge.borrow().is_some()
        };
        if let Some(warning) = handoff_warning(dest, verified, busy()) {
            self.prompt(warning);
            return;
        }
        if dest == Destination::OptionsPlus
            && msg(
                self.h,
                "Open Logitech Options+? Its agent can manage your buttons and check for updates. Complete pairing or firmware installation in the official app.",
                MB_ICONQUESTION | MB_YESNO | MB_DEFBUTTON2,
            ) != IDYES
        {
            return;
        }
        if matches!(dest, Destination::OptionsPlus | Destination::Bluetooth) && busy() {
            self.prompt("Device state changed. Check the hardware status and try again.");
            return;
        }
        if let Err(e) = maintenance::open(dest) {
            self.prompt(&e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_companion_never_requests_a_shortcut_pause() {
        use Destination::*;
        let missing = handoff_warning(OptionsPlus, false, false).unwrap();
        assert_eq!(handoff_warning(OptionsPlus, false, true), Some(missing));
        assert!(missing.contains("could not verify"));
        assert!(!missing.contains("Pause"));
        assert!(handoff_warning(OptionsPlus, true, true).is_some());
        assert!(handoff_warning(OptionsPlus, true, false).is_none());
        assert!(handoff_warning(Bluetooth, false, true).is_some());
        assert!(handoff_warning(Bluetooth, false, false).is_none());
        assert!(handoff_warning(Recovery, false, true).is_none());
    }
}
