use super::language::t;
use super::wide;
use std::ptr::null;
use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const EDIT: i32 = 101;

struct Entry<'a> {
    value: &'a str,
    result: Option<String>,
}

pub(super) fn ask(owner: HWND, title: &str, label: &str, value: &str) -> Option<String> {
    let mut template = Vec::<u32>::new();
    let mut words = Vec::<u16>::new();
    dword(
        &mut words,
        WS_POPUP
            | WS_CAPTION
            | WS_SYSMENU
            | DS_MODALFRAME as u32
            | DS_SETFONT as u32
            | DS_CENTER as u32,
    );
    dword(&mut words, 0);
    words.extend([4, 0, 0, 223, 83, 0, 0]);
    words.extend(wide(title));
    words.push(9);
    words.extend(wide("Segoe UI"));
    item(
        &mut words,
        WS_CHILD | WS_VISIBLE,
        [9, 10, 205, 15],
        102,
        0x82,
        label,
    );
    item(
        &mut words,
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        [9, 26, 205, 15],
        EDIT as u16,
        0x81,
        "",
    );
    item(
        &mut words,
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        [104, 55, 52, 16],
        IDOK as u16,
        0x80,
        t("Uygula", "Apply"),
    );
    item(
        &mut words,
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        [162, 55, 52, 16],
        IDCANCEL as u16,
        0x80,
        t("Vazgeç", "Cancel"),
    );
    if !words.len().is_multiple_of(2) {
        words.push(0);
    }
    template.extend(
        words
            .as_chunks::<2>()
            .0
            .iter()
            .map(|word| u32::from(word[0]) | (u32::from(word[1]) << 16)),
    );
    let mut entry = Entry {
        value,
        result: None,
    };
    unsafe {
        DialogBoxIndirectParamW(
            GetModuleHandleW(null()),
            template.as_ptr().cast(),
            owner,
            Some(dialog),
            (&mut entry as *mut Entry<'_>) as LPARAM,
        );
    }
    entry.result
}

fn dword(words: &mut Vec<u16>, value: u32) {
    words.extend([value as u16, (value >> 16) as u16]);
}

fn item(words: &mut Vec<u16>, style: u32, bounds: [u16; 4], id: u16, class: u16, label: &str) {
    if !words.len().is_multiple_of(2) {
        words.push(0);
    }
    dword(words, style);
    dword(words, 0);
    words.extend(bounds);
    words.extend([id, 0xffff, class]);
    words.extend(wide(label));
    words.push(0);
}

unsafe extern "system" fn dialog(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> isize {
    unsafe {
        if message == WM_INITDIALOG {
            SetWindowLongPtrW(window, GWLP_USERDATA, lparam);
            let entry = &*(lparam as *const Entry<'_>);
            SetDlgItemTextW(window, EDIT, wide(entry.value).as_ptr());
            let field = GetDlgItem(window, EDIT);
            windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(field);
            SendMessageW(field, 0x00b1, 0, -1); // EM_SETSEL
            return 0;
        }
        if message == WM_COMMAND {
            match (wparam & 0xffff) as i32 {
                IDOK => {
                    let mut buffer = [0u16; 96];
                    let length =
                        GetDlgItemTextW(window, EDIT, buffer.as_mut_ptr(), buffer.len() as i32);
                    let entry = &mut *(GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Entry<'_>);
                    entry.result = Some(String::from_utf16_lossy(&buffer[..length as usize]));
                    EndDialog(window, 1);
                    return 1;
                }
                IDCANCEL => {
                    EndDialog(window, 0);
                    return 1;
                }
                _ => (),
            }
        }
        0
    }
}
