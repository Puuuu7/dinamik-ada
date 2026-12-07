//! Surukle-birak: adaya dosya birakma (IDropTarget) ve raftan disari surukleme (IDropSource + kabuk veri nesnesi).

use crate::util::*;
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

pub const WM_DROPEV: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 20;
/// wParam degerleri
pub const DROP_ENTER: usize = 1;
pub const DROP_OVER: usize = 2;
pub const DROP_LEAVE: usize = 3;
pub const DROP_DROP: usize = 4;

/// Birakilan dosyalar burada bekler; pencere WM_DROPEV/DROP_DROP ile alir.
pub static DROPPED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn files_of(data: &IDataObject) -> Option<Vec<String>> {
    unsafe {
        let fmt = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let mut med = data.GetData(&fmt).ok()?;
        let drop = HDROP(med.u.hGlobal.0);
        let n = DragQueryFileW(drop, u32::MAX, None);
        let mut v = vec![];
        for i in 0..n {
            let len = DragQueryFileW(drop, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            DragQueryFileW(drop, i, Some(&mut buf));
            v.push(from_wide(&buf));
        }
        ReleaseStgMedium(&mut med);
        Some(v)
    }
}

fn has_files(data: &IDataObject) -> bool {
    unsafe {
        let fmt = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        data.QueryGetData(&fmt) == S_OK
    }
}

#[implement(IDropTarget)]
pub struct DropTarget {
    hwnd: isize,
    ok: Mutex<bool>,
}

impl DropTarget {
    fn send(&self, kind: usize) -> bool {
        unsafe { SendMessageW(HWND(self.hwnd as _), WM_DROPEV, Some(WPARAM(kind)), Some(LPARAM(0))).0 != 0 }
    }
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _k: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let ok = data.ok().map(has_files).unwrap_or(false) && self.send(DROP_ENTER);
        *self.ok.lock().unwrap() = ok;
        unsafe { *effect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
        Ok(())
    }
    fn DragOver(&self, _k: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let ok = *self.ok.lock().unwrap() && self.send(DROP_OVER);
        unsafe { *effect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.send(DROP_LEAVE);
        Ok(())
    }
    fn Drop(&self, data: Ref<IDataObject>, _k: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let files = data.ok().ok().and_then(files_of).unwrap_or_default();
        let ok = *self.ok.lock().unwrap() && !files.is_empty();
        if ok {
            *DROPPED.lock().unwrap() = files;
        }
        self.send(if ok { DROP_DROP } else { DROP_LEAVE });
        unsafe { *effect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
        Ok(())
    }
}

pub fn register(hwnd: HWND) {
    unsafe {
        let t: IDropTarget = DropTarget { hwnd: hwnd.0 as isize, ok: Mutex::new(false) }.into();
        let _ = RegisterDragDrop(hwnd, &t);
    }
}

pub fn unregister(hwnd: HWND) {
    unsafe {
        let _ = RevokeDragDrop(hwnd);
    }
}

#[implement(IDropSource)]
struct Source;

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, esc: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if esc.as_bool() {
            DRAGDROP_S_CANCEL
        } else if keys.0 & MK_LBUTTON.0 == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }
    fn GiveFeedback(&self, _e: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Dosyayi kabuk veri nesnesiyle surukler (Gezgin'e, masaustune, uygulamalara birakilabilir).
pub fn drag_out(path: &str) {
    unsafe {
        let p = HSTRING::from(path);
        let Ok(item): Result<IShellItem> = SHCreateItemFromParsingName(&p, None) else { return };
        let Ok(arr): Result<IShellItemArray> = SHCreateShellItemArrayFromShellItem(&item) else { return };
        let Ok(data): Result<IDataObject> = arr.BindToHandler(None, &BHID_DataObject) else { return };
        let src: IDropSource = Source.into();
        let mut eff = DROPEFFECT_NONE;
        let _ = DoDragDrop(&data, &src, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK, &mut eff);
    }
}
