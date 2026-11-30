use super::{wide, State};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{
        Controls::{
            DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_CHECKED, ODS_DISABLED, ODS_GRAYED, ODS_SELECTED,
            ODT_MENU,
        },
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::*,
    },
};

struct Entry {
    text: Vec<u16>,
    font: HFONT,
    dpi: i32,
}

pub struct Menu {
    pub handle: HMENU,
    font: HFONT,
    dpi: i32,
    // Boxes keep addresses stable while Windows holds itemData pointers.
    entries: Vec<Box<Entry>>,
}
impl Menu {
    pub fn new(state: &State) -> Self {
        let dpi = unsafe { GetDpiForWindow(state.ui_window()) }.max(96) as i32;
        let font = unsafe {
            CreateFontW(
                -((11 * dpi + 36) / 72),
                0,
                0,
                0,
                FW_SEMIBOLD as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                wide("Segoe UI Semibold").as_ptr(),
            )
        };
        Self {
            handle: unsafe { CreatePopupMenu() },
            font,
            dpi,
            entries: Vec::new(),
        }
    }
    pub fn item(
        &mut self,
        parent: HMENU,
        id: usize,
        text: &str,
        checked: bool,
        submenu: bool,
    ) -> bool {
        let entry = Box::new(Entry {
            text: wide(text),
            font: self.font,
            dpi: self.dpi,
        });
        let flags = MF_OWNERDRAW
            | if checked { MF_CHECKED } else { 0 }
            | if submenu { MF_POPUP } else { 0 };
        if unsafe { AppendMenuW(parent, flags, id, (&*entry as *const Entry).cast()) } == 0 {
            return false;
        }
        self.entries.push(entry);
        true
    }
    pub fn command(&mut self, parent: HMENU, id: i32, text: &str, checked: bool) {
        self.item(parent, id as usize, text, checked, false);
    }
    pub fn submenu(&mut self, label: &str) -> HMENU {
        let child = unsafe { CreatePopupMenu() };
        if !child.is_null() && !self.item(self.handle, child as usize, label, false, true) {
            unsafe {
                DestroyMenu(child);
            }
            return null_mut();
        }
        child
    }
}
impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            if !self.handle.is_null() {
                DestroyMenu(self.handle);
            }
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
        }
    }
}
pub unsafe fn measure(item: &mut MEASUREITEMSTRUCT) -> bool {
    if item.CtlType != ODT_MENU || item.itemData == 0 {
        return false;
    }
    let entry = &*(item.itemData as *const Entry);
    let dc = GetDC(null_mut());
    let old = SelectObject(dc, entry.font);
    let mut size = SIZE::default();
    GetTextExtentPoint32W(
        dc,
        entry.text.as_ptr(),
        entry.text.len() as i32 - 1,
        &mut size,
    );
    SelectObject(dc, old);
    ReleaseDC(null_mut(), dc);
    item.itemWidth = (size.cx + 56 * entry.dpi / 96) as u32;
    item.itemHeight = (28 * entry.dpi / 96).max(size.cy + 10 * entry.dpi / 96) as u32;
    true
}
pub unsafe fn draw(item: &DRAWITEMSTRUCT) -> bool {
    if item.CtlType != ODT_MENU || item.itemData == 0 {
        return false;
    }
    let entry = &*(item.itemData as *const Entry);
    let selected = item.itemState & ODS_SELECTED != 0;
    let disabled = item.itemState & (ODS_DISABLED | ODS_GRAYED) != 0;
    let background = if selected {
        COLOR_HIGHLIGHT
    } else {
        COLOR_MENU
    };
    let color = if disabled {
        COLOR_GRAYTEXT
    } else if selected {
        COLOR_HIGHLIGHTTEXT
    } else {
        COLOR_MENUTEXT
    };
    let dc = item.hDC;
    let saved = SaveDC(dc);
    FillRect(dc, &item.rcItem, GetSysColorBrush(background));
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, GetSysColor(color));
    SelectObject(dc, entry.font);
    let unit = |n| n * entry.dpi / 96;
    let mut text = item.rcItem;
    text.left += unit(30);
    text.right -= unit(26);
    DrawTextW(
        dc,
        entry.text.as_ptr(),
        -1,
        &mut text,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
    );
    let center = (item.rcItem.top + item.rcItem.bottom) / 2;
    let pen = CreatePen(PS_SOLID, unit(2).max(1), GetSysColor(color));
    let old_pen = SelectObject(dc, pen);
    if item.itemState & ODS_CHECKED != 0 {
        let x = item.rcItem.left + unit(10);
        let points = [
            POINT { x, y: center },
            POINT {
                x: x + unit(4),
                y: center + unit(4),
            },
            POINT {
                x: x + unit(11),
                y: center - unit(5),
            },
        ];
        Polyline(dc, points.as_ptr(), 3);
    }
    SelectObject(dc, old_pen);
    DeleteObject(pen);
    RestoreDC(dc, saved);
    true
}
