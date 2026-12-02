//! One tube per data folder. A second start signals the running one (which opens a new window)
//! and exits, instead of opening the same tabs again on top of the running windows.

use std::path::Path;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows::core::HSTRING;

/// Kernel object names derived from the data folder, so a test instance with TUBE_DATA does not
/// collide with the real one.
fn names(dir: &Path) -> (HSTRING, HSTRING) {
    let key: String = dir.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    (HSTRING::from(format!("Local\\tube-{key}-instance")), HSTRING::from(format!("Local\\tube-{key}-new-window")))
}

/// True: this is the only instance; `on_second_start` runs whenever tube.exe is started again.
/// False: another instance runs and was asked for a new window; this process should exit.
pub fn claim(dir: &Path, on_second_start: impl Fn() + Send + 'static) -> bool {
    let (mutex_name, event_name) = names(dir);
    unsafe {
        let mutex = CreateMutexW(None, true, &mutex_name);
        if mutex.is_err() || GetLastError() == ERROR_ALREADY_EXISTS {
            // The first instance creates its event right after the mutex; give it a moment.
            for _ in 0..20 {
                if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, &event_name) {
                    let _ = SetEvent(ev);
                    return false;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            return false;
        }
        // The mutex handle stays open for the life of the process: that is the "running" marker.
        let Ok(event) = CreateEventW(None, false, false, &event_name) else { return true };
        let raw = event.0 as usize;
        std::thread::spawn(move || {
            let event = HANDLE(raw as *mut _);
            loop {
                if WaitForSingleObject(event, INFINITE).0 != 0 {
                    return;
                }
                on_second_start();
            }
        });
    }
    true
}
