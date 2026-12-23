//! Small things asked of Windows: open a file or folder, select it in Explorer, the clipboard, a sound.
use std::io;
use std::path::Path;
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

/// Opens a file with its program, a folder in Explorer, or an address in the browser.
pub fn open(what: &Path) -> io::Result<()> {
    let target = HSTRING::from(what.as_os_str());
    // SAFETY: the strings live through the call.
    let code = unsafe { ShellExecuteW(None, w!("open"), &target, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    if code.0 as isize > 32 { Ok(()) } else { Err(io::Error::other(format!("ShellExecute {}", code.0 as isize))) }
}

/// Explorer with this file or folder selected. Not `explorer /select,`: a comma in the name breaks that.
pub fn select(path: &Path) {
    let path = HSTRING::from(path.as_os_str());
    std::thread::spawn(move || unsafe {
        // SAFETY: COM for this thread only; the item list is freed after use.
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let item = ILCreateFromPathW(&path);
        if !item.is_null() {
            let _ = SHOpenFolderAndSelectItems(item, None, 0);
            ILFree(Some(item));
        }
        if com {
            CoUninitialize();
        }
    });
}

/// Puts plain text on the clipboard. Another program may hold it for a moment.
pub fn copy_text(text: &str) -> io::Result<()> {
    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).collect();
    for _ in 0..10 {
        // SAFETY: the memory is ours until SetClipboardData takes it.
        unsafe {
            if OpenClipboard(None::<HWND>).is_err() {
                std::thread::sleep(Duration::from_millis(30));
                continue;
            }
            let put = (|| {
                EmptyClipboard()?;
                let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)?;
                let to = GlobalLock(memory).cast::<u16>();
                if to.is_null() {
                    return Err(windows::core::Error::from_thread());
                }
                std::ptr::copy_nonoverlapping(wide.as_ptr(), to, wide.len());
                let _ = GlobalUnlock(memory);
                SetClipboardData(CF_UNICODETEXT, Some(HANDLE(memory.0))).map(|_| ())
            })();
            let _ = CloseClipboard();
            return put.map_err(io::Error::other);
        }
    }
    Err(io::ErrorKind::ResourceBusy.into())
}

/// The files somebody copied in Explorer (empty for anything else on the clipboard).
pub fn copied_files() -> Vec<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::DataExchange::GetClipboardData;
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
    const CF_HDROP: u32 = 15;
    let mut found = Vec::new();
    for _ in 0..10 {
        // SAFETY: the clipboard stays open while its data is read; the handle belongs to the clipboard.
        unsafe {
            if OpenClipboard(None::<HWND>).is_err() {
                std::thread::sleep(Duration::from_millis(30));
                continue;
            }
            if let Ok(data) = GetClipboardData(CF_HDROP) {
                let drop = HDROP(data.0);
                for i in 0..DragQueryFileW(drop, u32::MAX, None) {
                    let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                    let n = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                    found.push(std::ffi::OsString::from_wide(&name[..n]).into());
                }
            }
            let _ = CloseClipboard();
        }
        break;
    }
    found
}

/// The user's desktop (it may lie in OneDrive).
pub fn desktop() -> Option<std::path::PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: plain query; the string is freed after copying.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(Into::into)
    }
}

/// The files themselves on the clipboard, as with Ctrl+C in Explorer: they can be pasted into a chat or a folder.
pub fn copy_files(paths: &[std::path::PathBuf]) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::DROPFILES;
    const CF_HDROP: u32 = 15;
    let names: Vec<u16> = paths.iter().flat_map(|p| p.as_os_str().encode_wide().chain([0])).chain([0]).collect();
    let head = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() };
    for _ in 0..10 {
        // SAFETY: the memory is ours until SetClipboardData takes it, and big enough for the head and the names.
        unsafe {
            if OpenClipboard(None::<HWND>).is_err() {
                std::thread::sleep(Duration::from_millis(30));
                continue;
            }
            let put = (|| {
                EmptyClipboard()?;
                let memory = GlobalAlloc(GMEM_MOVEABLE, size_of::<DROPFILES>() + names.len() * 2)?;
                let to = GlobalLock(memory).cast::<u8>();
                if to.is_null() {
                    return Err(windows::core::Error::from_thread());
                }
                std::ptr::copy_nonoverlapping((&raw const head).cast::<u8>(), to, size_of::<DROPFILES>());
                std::ptr::copy_nonoverlapping(names.as_ptr().cast::<u8>(), to.add(size_of::<DROPFILES>()), names.len() * 2);
                let _ = GlobalUnlock(memory);
                SetClipboardData(CF_HDROP, Some(HANDLE(memory.0))).map(|_| ())
            })();
            let _ = CloseClipboard();
            return put.map_err(io::Error::other);
        }
    }
    Err(io::ErrorKind::ResourceBusy.into())
}

/// Drags files out of the window into another program; returns when they were dropped. On the window's own thread,
/// while the mouse button is down.
pub fn drag_files(owner: HWND, paths: &[std::path::PathBuf]) -> bool {
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_NONE};
    use windows::Win32::UI::Shell::{BHID_DataObject, SHCreateShellItemArrayFromIDLists, SHDoDragDrop};
    // SAFETY: the item lists live until the data object was made and are freed afterwards.
    unsafe {
        let items: Vec<_> = paths.iter().map(|p| ILCreateFromPathW(&HSTRING::from(p.as_os_str())).cast_const()).filter(|p| !p.is_null()).collect();
        if items.is_empty() {
            return false;
        }
        let data = SHCreateShellItemArrayFromIDLists(&items).and_then(|a| a.BindToHandler::<_, IDataObject>(None, &BHID_DataObject));
        items.iter().for_each(|i| ILFree(Some(*i)));
        let Ok(data) = data else { return false };
        // (without a source of our own Windows uses its default one: Esc and the right button end it)
        SHDoDragDrop(Some(owner), &data, None, DROPEFFECT_COPY).is_ok_and(|e| e != DROPEFFECT_NONE)
    }
}
