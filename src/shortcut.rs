// Start menu and autostart entries are plain .lnk files in the user's Start menu folder.
// Windows search finds apps through the Start menu; Startup holds what starts at sign-in.
// The file itself is the setting, so nothing is stored in settings.json.

use std::path::PathBuf;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};

fn path(kind: &str) -> Option<PathBuf> {
    let programs = PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Start Menu\Programs");
    match kind {
        "startmenu" => Some(programs.join("tube.lnk")),
        "autostart" => Some(programs.join(r"Startup\tube.lnk")),
        _ => None,
    }
}

pub fn exists(kind: &str) -> bool {
    path(kind).is_some_and(|p| p.exists())
}

/// Creates or removes the entry. The shortcut points at the running tube.exe.
pub fn set(kind: &str, on: bool) -> Result<(), String> {
    let lnk = path(kind).ok_or("unknown entry")?;
    if !on {
        return match std::fs::remove_file(&lnk) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    write(&lnk).map_err(|e| e.to_string())
}

fn write(lnk: &std::path::Path) -> windows::core::Result<()> {
    let exe = std::env::current_exe().map_err(|e| windows::core::Error::new(windows::core::HRESULT(-1), e.to_string()))?;
    let exe_h = HSTRING::from(exe.as_os_str());
    unsafe {
        // Already initialized by tao/WebView2 on this thread; this only adds a reference.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&exe_h)?;
        if let Some(dir) = exe.parent() {
            link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
        }
        link.SetIconLocation(&exe_h, 0)?;
        link.SetDescription(&HSTRING::from("YouTube in tabs"))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(lnk.as_os_str()), true)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn writes_a_shortcut_file() {
        let lnk = std::env::temp_dir().join(format!("tube-test-{}.lnk", std::process::id()));
        super::write(&lnk).unwrap();
        // .lnk files start with the 0x4C header size.
        assert_eq!(std::fs::read(&lnk).unwrap()[0], 0x4C);
        std::fs::remove_file(lnk).unwrap();
    }
}
