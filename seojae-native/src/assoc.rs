//! Windows 파일 연결 등록. 사용자 영역(HKCU)에만 씁니다.
//! 이지를 기본 앱으로 고르면 epub·pdf·txt·md 파일이 이지 아이콘으로 보입니다.
//! 기본 앱을 대신 바꾸지는 않습니다. 그건 Windows 설정에서 사용자가 고릅니다.

use std::ffi::c_void;
use winreg::{RegKey, enums::*};

const TYPES: [(&str, &str, u32); 5] = [
    ("epub", "EPUB 문서", 2),
    ("pdf", "PDF 문서", 3),
    ("txt", "텍스트 문서", 4),
    ("md", "Markdown 문서", 5),
    ("markdown", "Markdown 문서", 5),
];
const EXE_KEY: &str = r"Software\Classes\Applications\Eji.exe";

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHChangeNotify(event: i32, flags: u32, a: *const c_void, b: *const c_void);
}

fn exe() -> Option<String> {
    std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().trim_start_matches(r"\\?\").to_string())
}

fn registered(hkcu: &RegKey) -> Option<String> {
    hkcu.open_subkey(format!(r"{EXE_KEY}\shell\open\command"))
        .ok()?
        .get_value::<String, _>("")
        .ok()
}

/// 등록이 현재 exe 위치와 다르면 다시 씁니다. 바뀐 게 있으면 true.
/// 아이콘 파일 내용이 바뀌면 달라지는 값 (아이콘 갱신 알림용)
const ICON_VER: u32 = {
    const fn sum(b: &[u8]) -> u32 {
        let mut i = 0;
        let mut h: u32 = 2166136261;
        while i < b.len() {
            h = (h ^ b[i] as u32).wrapping_mul(16777619);
            i += 1;
        }
        h
    }
    sum(include_bytes!("../assets/icons/Eji.ico"))
        ^ sum(include_bytes!("../assets/icons/Eji-EPUB.ico")).rotate_left(8)
        ^ sum(include_bytes!("../assets/icons/Eji-PDF.ico")).rotate_left(16)
        ^ sum(include_bytes!("../assets/icons/Eji-TXT.ico")).rotate_left(24)
        ^ sum(include_bytes!("../assets/icons/Eji-MD.ico")).rotate_left(4)
};
pub fn ensure() -> bool {
    let Some(exe) = exe() else { return false };
    let cmd = format!("\"{exe}\" \"%1\"");
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    // 아이콘이 바뀐 새 버전이면 탐색기에 아이콘을 새로 고치라고 알립니다 (exe 위치가 같아도).
    let icons_same = hkcu
        .open_subkey(r"Software\Eji")
        .and_then(|k| k.get_value::<u32, _>("IconVersion"))
        .ok()
        == Some(ICON_VER);
    if registered(&hkcu).as_deref() == Some(cmd.as_str()) && icons_same {
        return false;
    }
    let ok = write(&hkcu, &exe, &cmd).is_ok();
    if ok {
        if let Ok((k, _)) = hkcu.create_subkey(r"Software\Eji") {
            let _ = k.set_value("IconVersion", &ICON_VER);
        }
    }
    if ok {
        unsafe { SHChangeNotify(0x0800_0000, 0, std::ptr::null(), std::ptr::null()) };
    }
    ok
}

fn write(hkcu: &RegKey, exe: &str, cmd: &str) -> std::io::Result<()> {
    let (app, _) = hkcu.create_subkey(EXE_KEY)?;
    app.set_value("FriendlyAppName", &"이지")?;
    let (c, _) = app.create_subkey(r"shell\open\command")?;
    c.set_value("", &cmd)?;
    let (ic, _) = app.create_subkey("DefaultIcon")?;
    ic.set_value("", &format!("\"{exe}\",-1"))?;
    let (sup, _) = app.create_subkey("SupportedTypes")?;
    let (cap, _) = hkcu.create_subkey(r"Software\Eji\Capabilities")?;
    cap.set_value("ApplicationName", &"이지")?;
    cap.set_value(
        "ApplicationDescription",
        &"EPUB·PDF·TXT·MD를 가볍고 빠르게 보는 책 뷰어",
    )?;
    let (fa, _) = cap.create_subkey("FileAssociations")?;
    for (ext, name, icon) in TYPES {
        let dot = format!(".{ext}");
        let prog = format!("Eji.{ext}");
        sup.set_value(&dot, &"")?;
        fa.set_value(&dot, &prog)?;
        let (p, _) = hkcu.create_subkey(format!(r"Software\Classes\{prog}"))?;
        p.set_value("", &format!("{name} (이지)"))?;
        let (i, _) = p.create_subkey("DefaultIcon")?;
        i.set_value("", &format!("\"{exe}\",-{icon}"))?;
        let (pc, _) = p.create_subkey(r"shell\open\command")?;
        pc.set_value("", &cmd)?;
        // '연결 프로그램' 목록에 이지가 나오게
        let (ow, _) = hkcu.create_subkey(format!(r"Software\Classes\{dot}\OpenWithProgids"))?;
        ow.set_value(&prog, &"")?;
    }
    let (ra, _) = hkcu.create_subkey(r"Software\RegisteredApplications")?;
    ra.set_value("Eji", &r"Software\Eji\Capabilities")?;
    Ok(())
}

/// 등록을 모두 지웁니다.
pub fn remove() {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(EXE_KEY);
    let _ = hkcu.delete_subkey_all(r"Software\Eji");
    if let Ok(ra) = hkcu.open_subkey_with_flags(r"Software\RegisteredApplications", KEY_SET_VALUE) {
        let _ = ra.delete_value("Eji");
    }
    for (ext, _, _) in TYPES {
        let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\Eji.{ext}"));
        if let Ok(ow) = hkcu.open_subkey_with_flags(
            format!(r"Software\Classes\.{ext}\OpenWithProgids"),
            KEY_SET_VALUE,
        ) {
            let _ = ow.delete_value(format!("Eji.{ext}"));
        }
    }
    unsafe { SHChangeNotify(0x0800_0000, 0, std::ptr::null(), std::ptr::null()) };
}
