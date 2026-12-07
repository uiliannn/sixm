//! SixM Clean Multiplayer DXGI Proxy (`dxgi.dll`)
//!
//! - Zero cheats, zero mod menu, zero memory tampering tools.
//! - Encaminha chamadas DXGI diretamente para C:\Windows\System32\dxgi.dll.
//! - Le SIXM_SESSION (ou sixm-session.json ao lado do executavel) e conecta ao sixm-server.

#![allow(non_snake_case)]

use std::ffi::{c_void, CString};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

type HMODULE = *mut c_void;
type FARPROC = *const c_void;
type HRESULT = i32;
type BOOL = i32;

const DLL_PROCESS_ATTACH: u32 = 1;
const DLL_PROCESS_DETACH: u32 = 0;
const E_FAIL: HRESULT = -2147467259; // 0x80004005

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemDirectoryA(lpBuffer: *mut u8, uSize: u32) -> u32;
    fn LoadLibraryA(lpLibFileName: *const u8) -> HMODULE;
    fn GetProcAddress(hModule: HMODULE, lpProcName: *const u8) -> FARPROC;
    fn DisableThreadLibraryCalls(hLibModule: HMODULE) -> BOOL;
}

static REAL_DXGI: OnceLock<usize> = OnceLock::new();
static STOP_FLAG: AtomicBool = AtomicBool::new(false);

fn load_real_dxgi() -> HMODULE {
    let addr = *REAL_DXGI.get_or_init(|| unsafe {
        let mut buf = [0u8; 512];
        let len = GetSystemDirectoryA(buf.as_mut_ptr(), (buf.len() - 16) as u32) as usize;
        if len == 0 || len + 10 >= buf.len() {
            return 0;
        }
        let suffix = b"\\dxgi.dll\0";
        buf[len..len + suffix.len()].copy_from_slice(suffix);
        LoadLibraryA(buf.as_ptr()) as usize
    });
    addr as HMODULE
}

fn resolve_real(name: &[u8]) -> FARPROC {
    let hmod = load_real_dxgi();
    if hmod.is_null() {
        return std::ptr::null();
    }
    unsafe { GetProcAddress(hmod, name.as_ptr()) }
}

// ─── DXGI Exports (encaminhamento transparente para System32\dxgi.dll) ──────

#[no_mangle]
pub unsafe extern "system" fn CreateDXGIFactory(riid: *const c_void, ppFactory: *mut *mut c_void) -> HRESULT {
    let p = resolve_real(b"CreateDXGIFactory\0");
    if p.is_null() { return E_FAIL; }
    let f: unsafe extern "system" fn(*const c_void, *mut *mut c_void) -> HRESULT = std::mem::transmute(p);
    f(riid, ppFactory)
}

#[no_mangle]
pub unsafe extern "system" fn CreateDXGIFactory1(riid: *const c_void, ppFactory: *mut *mut c_void) -> HRESULT {
    let p = resolve_real(b"CreateDXGIFactory1\0");
    if p.is_null() { return E_FAIL; }
    let f: unsafe extern "system" fn(*const c_void, *mut *mut c_void) -> HRESULT = std::mem::transmute(p);
    f(riid, ppFactory)
}

#[no_mangle]
pub unsafe extern "system" fn CreateDXGIFactory2(flags: u32, riid: *const c_void, ppFactory: *mut *mut c_void) -> HRESULT {
    let p = resolve_real(b"CreateDXGIFactory2\0");
    if p.is_null() { return E_FAIL; }
    let f: unsafe extern "system" fn(u32, *const c_void, *mut *mut c_void) -> HRESULT = std::mem::transmute(p);
    f(flags, riid, ppFactory)
}

#[no_mangle]
pub unsafe extern "system" fn DXGIGetDebugInterface1(flags: u32, riid: *const c_void, ppDebug: *mut *mut c_void) -> HRESULT {
    let p = resolve_real(b"DXGIGetDebugInterface1\0");
    if p.is_null() { return E_FAIL; }
    let f: unsafe extern "system" fn(u32, *const c_void, *mut *mut c_void) -> HRESULT = std::mem::transmute(p);
    f(flags, riid, ppDebug)
}

#[no_mangle]
pub unsafe extern "system" fn DXGIDeclareAdapterRemovalSupport() -> HRESULT {
    let p = resolve_real(b"DXGIDeclareAdapterRemovalSupport\0");
    if p.is_null() { return E_FAIL; }
    let f: unsafe extern "system" fn() -> HRESULT = std::mem::transmute(p);
    f()
}

// ─── Logging & Session Bootstrap ────────────────────────────────────────────

fn log_line(log_path: &PathBuf, msg: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path) {
        let _ = writeln!(f, "{}", msg);
    }
}

fn find_session_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("SIXM_SESSION") {
        let pb = PathBuf::from(p);
        if pb.exists() { return Some(pb); }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let pb = dir.join("sixm-session.json");
            if pb.exists() { return Some(pb); }
        }
    }
    None
}

fn bootstrap_sixm() {
    let log_path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("sixm_runtime.log")))
        .unwrap_or_else(|| PathBuf::from("sixm_runtime.log"));

    log_line(&log_path, "[SixM] Clean MP dxgi.dll attached (zero cheats).");

    let Some(session_path) = find_session_path() else {
        log_line(&log_path, "[SixM] SIXM_SESSION nao encontrado; proxy em modo passthrough.");
        return;
    };

    let Ok(c_path) = CString::new(session_path.to_string_lossy().as_bytes()) else {
        log_line(&log_path, "[SixM] Caminho de sessao invalido.");
        return;
    };

    let rc = unsafe { sixm_client::sixm_init(c_path.as_ptr()) };
    if rc != 0 {
        log_line(&log_path, &format!("[SixM] sixm_init falhou (rc={}) para {:?}", rc, session_path));
        return;
    }

    log_line(&log_path, &format!("[SixM] Sessao iniciada via {:?}; aguardando handshake UDP...", session_path));

    let mut logged_conn = false;
    while !STOP_FLAG.load(Ordering::Relaxed) {
        if !logged_conn && sixm_client::sixm_is_connected() == 1 {
            logged_conn = true;
            let pid = sixm_client::sixm_get_local_player_id();
            let mut h = 0u8;
            let mut m = 0u8;
            let mut w = 0u8;
            unsafe { sixm_client::sixm_get_world_state(&mut h, &mut m, &mut w); }
            log_line(&log_path, &format!("[SixM] Conectado! player_id={} world={:02}:{:02} weather={}", pid, h, m, w));
        }

        // Poll chat incoming para log (ponte de overlay ImGui entra no proximo passo)
        let mut ev = sixm_client::SixMChatEvent {
            sender_id: 0,
            sender_name: [0; 32],
            text: [0; 240],
        };
        while unsafe { sixm_client::sixm_poll_chat(&mut ev) } == 1 {
            let name = std::ffi::CStr::from_bytes_until_nul(&ev.sender_name)
                .ok().and_then(|c| c.to_str().ok()).unwrap_or("?");
            let text = std::ffi::CStr::from_bytes_until_nul(&ev.text)
                .ok().and_then(|c| c.to_str().ok()).unwrap_or("");
            log_line(&log_path, &format!("[Chat] {}: {}", name, text));
        }

        std::thread::sleep(Duration::from_millis(50));
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllMain(hinst: HMODULE, reason: u32, _reserved: *mut c_void) -> BOOL {
    match reason {
        DLL_PROCESS_ATTACH => {
            DisableThreadLibraryCalls(hinst);
            let _ = load_real_dxgi();
            std::thread::spawn(bootstrap_sixm);
        }
        DLL_PROCESS_DETACH => {
            STOP_FLAG.store(true, Ordering::Relaxed);
            sixm_client::sixm_shutdown();
        }
        _ => {}
    }
    1
}
