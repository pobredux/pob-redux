use std::ffi::c_void;

use tauri_runtime_cef::{Cef, RemoteDebugging};

pub fn runtime() -> Cef {
    let cef = Cef::default();
    let cef = match std::env::var("POB_REDUX_CDP_PORT").ok().and_then(|p| p.parse().ok()) {
        Some(port) => cef.remote_debugging(RemoteDebugging::Port { port, allowed_origins: Vec::new() }),
        None => cef,
    };
    match std::env::var("POB_REDUX_CEF_ARGS") {
        Ok(args) => cef.command_line_args(args.split_whitespace().map(|arg| {
            let arg = arg.trim_start_matches("--");
            match arg.split_once('=') {
                Some((key, value)) => (key.to_string(), Some(value.to_string())),
                None => (arg.to_string(), None),
            }
        })),
        Err(_) => cef,
    }
}

fn module_of(address: *const c_void) -> Option<*mut c_void> {
    let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
    (unsafe { libc::dladdr(address, &mut info) } != 0).then_some(info.dli_fbase)
}

// tauri-apps/tauri#16189: Chromium's unused GLib work source reports a zero timeout forever, so the GTK loop never blocks.
pub fn drop_idle_spin() -> usize {
    if std::env::var_os("POB_REDUX_CEF_NO_IDLE_FIX").is_some() {
        return 0;
    }
    let entry = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"cef_initialize".as_ptr()) };
    let Some(libcef) = (!entry.is_null()).then(|| module_of(entry)).flatten() else { return 0 };
    let mut dropped = 0;
    unsafe {
        let context = glib_sys::g_main_context_default();
        let probe = glib_sys::g_idle_source_new();
        let next_id = glib_sys::g_source_attach(probe, context);
        glib_sys::g_source_destroy(probe);
        glib_sys::g_source_unref(probe);
        for id in 1..next_id {
            let source = glib_sys::g_main_context_find_source_by_id(context, id);
            if source.is_null() || (*source).source_funcs.is_null() {
                continue;
            }
            let Some(prepare) = (*(*source).source_funcs).prepare else { continue };
            if module_of(prepare as *const c_void) != Some(libcef) || glib_sys::g_source_get_priority(source) != glib_sys::G_PRIORITY_DEFAULT_IDLE {
                continue;
            }
            let fds = (*source).poll_fds;
            if fds.is_null() || !(*fds).next.is_null() {
                continue;
            }
            let fd = (*((*fds).data as *const glib_sys::GPollFD)).fd;
            let mut stat: libc::stat = std::mem::zeroed();
            if libc::fstat(fd, &mut stat) != 0 || (stat.st_mode & libc::S_IFMT) != libc::S_IFIFO {
                continue;
            }
            glib_sys::g_source_destroy(source);
            dropped += 1;
        }
    }
    dropped
}
