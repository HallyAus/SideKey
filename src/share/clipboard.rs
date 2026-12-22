//! Explicit, one-shot text transfers. No listener, polling, or clipboard log.
use std::{char::decode_utf16, mem, ptr, slice};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{GetLastError, GlobalFree, SetLastError, HGLOBAL, HWND, NO_ERROR},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
                OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{
                GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
            },
        },
    },
};

const CF_UNICODETEXT: u32 = 13;
const MAX_BYTES: usize = 1024 * 1024;
const TOO_LONG: &str = "Clipboard text is limited to 1 MiB of UTF-8.";
const INVALID: &str = "The clipboard does not contain valid Unicode text.";
const EMPTY: &str = "There is no text to copy.";

fn encode(text: &str) -> Result<Vec<u16>, String> {
    if text.is_empty() {
        return Err(EMPTY.into());
    }
    if text.len() > MAX_BYTES {
        return Err(TOO_LONG.into());
    }
    if text.contains('\0') {
        return Err("Clipboard text cannot contain a NUL character.".into());
    }
    Ok(text.encode_utf16().chain(Some(0)).collect())
}

fn decode(units: &[u16]) -> Result<String, String> {
    let end = units.iter().position(|&u| u == 0).ok_or(INVALID)?;
    if end == 0 {
        return Err(EMPTY.into());
    }
    if end > MAX_BYTES {
        return Err(TOO_LONG.into());
    }
    // GlobalSize can include zero padding. Reject multiple strings or a
    // hidden suffix instead of silently transferring only the first part.
    if units[end + 1..].iter().any(|&u| u != 0) {
        return Err(INVALID.into());
    }
    let mut text = String::with_capacity(end);
    for ch in decode_utf16(units[..end].iter().copied()) {
        let ch = ch.map_err(|_| INVALID)?;
        if text.len() + ch.len_utf8() > MAX_BYTES {
            return Err(TOO_LONG.into());
        }
        text.push(ch);
    }
    Ok(text)
}

struct Clipboard;
impl Clipboard {
    unsafe fn open(owner: HWND) -> Result<Self, String> {
        if owner.is_null() || OpenClipboard(owner) == 0 {
            return Err("Could not open the Windows clipboard. Please try again.".into());
        }
        Ok(Self)
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: Each successful OpenClipboard creates exactly one guard.
        unsafe { CloseClipboard() };
    }
}

struct Lock(HGLOBAL);
impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: Balance a successful GlobalLock if the callback unwinds.
        unsafe { GlobalUnlock(self.0) };
    }
}

unsafe fn locked<T>(
    handle: HGLOBAL,
    access: impl FnOnce(*mut u16) -> Result<T, String>,
) -> Result<T, String> {
    let pointer = GlobalLock(handle).cast::<u16>();
    if pointer.is_null() {
        return Err("Windows could not lock the clipboard text.".into());
    }
    let guard = Lock(handle);
    let result = access(pointer);
    // A zero return means the last lock was released OR a failure.
    SetLastError(NO_ERROR);
    let success = GlobalUnlock(guard.0) != 0 || GetLastError() == NO_ERROR;
    mem::forget(guard);
    if !success {
        return Err("Windows could not unlock the clipboard text.".into());
    }
    result
}

// Allocations belong to us only until a successful SetClipboardData call.
struct Block(HGLOBAL);
impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: Unpublished allocations are owned exclusively by this guard.
        unsafe { GlobalFree(self.0) };
    }
}
impl Block {
    unsafe fn prepare(units: &[u16]) -> Result<Self, String> {
        let handle = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, mem::size_of_val(units));
        if handle.is_null() {
            return Err("Windows could not prepare the clipboard data.".into());
        }
        let block = Self(handle);
        locked(handle, |ptr| {
            ptr::copy_nonoverlapping(units.as_ptr(), ptr, units.len());
            Ok(())
        })?;
        Ok(block)
    }

    unsafe fn publish(self, format: u32) -> Result<(), String> {
        if SetClipboardData(format, self.0).is_null() {
            return Err(
                "Windows cleared the clipboard but could not finish copying. Retry the copy."
                    .into(),
            );
        }
        mem::forget(self);
        Ok(())
    }
}

/// Read one bounded, owned Unicode string. Never free a clipboard-owned handle.
///
/// # Safety
/// Call on the UI thread with its live owner window after an explicit request.
pub unsafe fn read(owner: HWND) -> Result<String, String> {
    let _clipboard = Clipboard::open(owner)?;
    if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
        return Err("Copy some text to the clipboard first.".into());
    }
    let handle = GetClipboardData(CF_UNICODETEXT);
    if handle.is_null() {
        return Err("Windows could not read the clipboard text.".into());
    }
    let bytes = GlobalSize(handle);
    // At most one UTF-16 unit per UTF-8 byte, a terminator, and a bounded
    // allowance for allocator rounding. The actual UTF-8 limit is enforced
    // separately while decoding, including supplementary characters.
    if bytes > (MAX_BYTES + 1) * 2 + 4096 {
        return Err(TOO_LONG.into());
    }
    if bytes < 2 || !bytes.is_multiple_of(2) {
        return Err(INVALID.into());
    }
    locked(handle, |ptr| decode(slice::from_raw_parts(ptr, bytes / 2)))
}

/// Replace the clipboard only after both movable allocations are ready.
///
/// # Safety
/// Call on the UI thread with its live owner window after an explicit request.
pub unsafe fn write(owner: HWND, text: &str) -> Result<(), String> {
    let units = encode(text)?;
    // Microsoft's single exclusion marker covers both Cloud Clipboard and
    // Windows clipboard history. Publish it first, failing closed on error.
    // https://learn.microsoft.com/windows/win32/dataxchg/clipboard-formats
    let exclude = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
    if exclude == 0 {
        return Err("Windows could not exclude this copy from history and sync.".into());
    }
    let privacy = Block::prepare(&[0, 0])?;
    let content = Block::prepare(&units)?;
    let _clipboard = Clipboard::open(owner)?;
    if EmptyClipboard() == 0 {
        return Err("Windows could not replace the clipboard contents.".into());
    }
    privacy.publish(exclude)?;
    content.publish(CF_UNICODETEXT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_multilingual_text_and_newlines_with_zero_padding() {
        let original = "  Hello\r\n中文 🐓\n";
        let mut units = encode(original).unwrap();
        assert_eq!(units.last(), Some(&0));
        units.extend([0; 7]);
        assert_eq!(decode(&units).unwrap(), original);
    }

    #[test]
    fn rejects_empty_truncated_malformed_and_embedded_nul() {
        for units in [&[][..], &[0], &[65], &[0xD800, 0], &[65, 0, 66, 0]] {
            assert!(decode(units).is_err());
        }
        assert!(encode("").is_err());
        assert!(encode("a\0b").is_err());
    }

    #[test]
    fn limit_is_measured_in_utf8_bytes_on_both_paths() {
        let mut text = "🦀".repeat(MAX_BYTES / 4);
        assert_eq!(decode(&encode(&text).unwrap()).unwrap(), text);
        text.push('x');
        assert_eq!(encode(&text).unwrap_err(), TOO_LONG);
        let over: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        assert_eq!(decode(&over).unwrap_err(), TOO_LONG);
    }
}
