//! Привлечение внимания к новым задачам и уведомлениям:
//! вывод окна на передний план и звук ICQ «Uh-oh!».

use eframe::egui;

/// Классический звук ICQ (WAV встроен в exe, чтобы не тащить отдельный файл).
static ICQ_SOUND: &[u8] = include_bytes!("../assets/icq-message.wav");

/// Проигрывает звук ICQ в фоновом потоке, не блокируя интерфейс.
pub fn play_icq() {
    std::thread::spawn(|| {
        #[cfg(target_os = "windows")]
        {
            #[link(name = "winmm")]
            unsafe extern "system" {
                fn PlaySoundW(
                    sound: *const u16,
                    module: *mut std::ffi::c_void,
                    flags: u32,
                ) -> i32;
            }
            // WAV лежит в памяти; SND_NODEFAULT — без системного «динь» при ошибке.
            const SND_MEMORY: u32 = 0x0004;
            const SND_NODEFAULT: u32 = 0x0002;
            unsafe {
                PlaySoundW(
                    ICQ_SOUND.as_ptr().cast(),
                    std::ptr::null_mut(),
                    SND_MEMORY | SND_NODEFAULT,
                );
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = ICQ_SOUND;
    });
}

/// Выводит окно виджета на передний план и даёт ему фокус.
#[cfg(target_os = "windows")]
pub fn bring_to_front(ctx: &egui::Context) {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> *mut c_void;
        fn ShowWindow(hwnd: *mut c_void, cmd: i32) -> i32;
        fn IsIconic(hwnd: *mut c_void) -> i32;
        fn SetWindowPos(
            hwnd: *mut c_void,
            after: *mut c_void,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
        fn BringWindowToTop(hwnd: *mut c_void) -> i32;
        fn GetForegroundWindow() -> *mut c_void;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn GetCurrentThreadId() -> u32;
        fn AttachThreadInput(id_attach: u32, id_attach_to: u32, attach: i32) -> i32;
    }

    let title: Vec<u16> = std::ffi::OsStr::new("AgenaHub")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    if hwnd.is_null() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        return;
    }

    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, 9); // SW_RESTORE
        } else {
            ShowWindow(hwnd, 5); // SW_SHOW
        }

        // Кратко поднимаем поверх всех окон, чтобы виджет не остался под чужим окном,
        // а затем возвращаем обычный z-order — «поверх всех» навсегда не включаем.
        const SWP_NOSIZE: u32 = 0x0001;
        const SWP_NOMOVE: u32 = 0x0002;
        const SWP_NOACTIVATE: u32 = 0x0010;
        const SWP_SHOWWINDOW: u32 = 0x0040;
        let flags = SWP_NOSIZE | SWP_NOMOVE | SWP_SHOWWINDOW;
        SetWindowPos(hwnd, (-1isize) as *mut c_void, 0, 0, 0, 0, flags); // HWND_TOPMOST
        SetWindowPos(
            hwnd,
            (-2isize) as *mut c_void,
            0,
            0,
            0,
            0,
            flags | SWP_NOACTIVATE,
        ); // HWND_NOTOPMOST

        // Windows не даёт фоновому процессу просто так украсть фокус; цепляемся
        // к потоку текущего активного окна на время SetForegroundWindow.
        let fg = GetForegroundWindow();
        let fg_thread = if fg.is_null() {
            0
        } else {
            GetWindowThreadProcessId(fg, std::ptr::null_mut())
        };
        let current = GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != current;
        if attached {
            AttachThreadInput(current, fg_thread, 1);
        }
        SetForegroundWindow(hwnd);
        BringWindowToTop(hwnd);
        if attached {
            AttachThreadInput(current, fg_thread, 0);
        }
    }

    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    ctx.request_repaint();
}

/// Выводит окно виджета на передний план и даёт ему фокус.
#[cfg(not(target_os = "windows"))]
pub fn bring_to_front(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icq_sound_is_wav() {
        assert!(ICQ_SOUND.starts_with(b"RIFF"));
        assert_eq!(&ICQ_SOUND[8..12], b"WAVE");
        assert!(ICQ_SOUND.len() > 1000);
    }
}
