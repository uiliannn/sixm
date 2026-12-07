//! SixM Clean Multiplayer DXGI Proxy (`dxgi.dll`)
//!
//! - Zero cheats, zero mod menu, zero memory tampering tools.
//! - Encaminha chamadas DXGI diretamente para C:\Windows\System32\dxgi.dll.
//! - Le SIXM_SESSION (ou sixm-session.json ao lado do executavel) e conecta ao sixm-server.

#![allow(non_snake_case)]

mod memory;
mod overlay;
mod spawner;

use std::ffi::{c_void, CString};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use sixm_protocol::{sha256_hex, AC_FLAG_DEBUGGER, AC_FLAG_SUSPICIOUS_DLL};

type HMODULE = *mut c_void;
type HANDLE = *mut c_void;
type FARPROC = *const c_void;
type HRESULT = i32;
type BOOL = i32;

const DLL_PROCESS_ATTACH: u32 = 1;
const DLL_PROCESS_DETACH: u32 = 0;
const E_FAIL: HRESULT = -2147467259; // 0x80004005
const TH32CS_SNAPMODULE: u32 = 0x0000_0008;
const TH32CS_SNAPMODULE32: u32 = 0x0000_0010;
const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;

#[repr(C)]
struct MODULEENTRY32A {
    dwSize: u32,
    th32ModuleID: u32,
    th32ProcessID: u32,
    GlblcntUsage: u32,
    ProccntUsage: u32,
    modBaseAddr: *mut u8,
    modBaseSize: u32,
    hModule: HMODULE,
    szModule: [u8; 256],
    szExePath: [u8; 260],
}

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemDirectoryA(lpBuffer: *mut u8, uSize: u32) -> u32;
    fn LoadLibraryA(lpLibFileName: *const u8) -> HMODULE;
    fn GetProcAddress(hModule: HMODULE, lpProcName: *const u8) -> FARPROC;
    fn DisableThreadLibraryCalls(hLibModule: HMODULE) -> BOOL;
    fn GetModuleFileNameA(hModule: HMODULE, lpFilename: *mut u8, nSize: u32) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn IsDebuggerPresent() -> BOOL;
    fn CreateToolhelp32Snapshot(dwFlags: u32, th32ProcessID: u32) -> HANDLE;
    fn Module32First(hSnapshot: HANDLE, lpme: *mut MODULEENTRY32A) -> BOOL;
    fn Module32Next(hSnapshot: HANDLE, lpme: *mut MODULEENTRY32A) -> BOOL;
    fn CloseHandle(hObject: HANDLE) -> BOOL;
}

static REAL_DXGI: OnceLock<usize> = OnceLock::new();
static SELF_MODULE: AtomicUsize = AtomicUsize::new(0);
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

fn compute_self_sha256() -> String {
    let hmod = SELF_MODULE.load(Ordering::Relaxed) as HMODULE;
    let mut buf = [0u8; 1024];
    let len = unsafe { GetModuleFileNameA(hmod, buf.as_mut_ptr(), (buf.len() - 1) as u32) as usize };
    if len == 0 || len >= buf.len() {
        return String::new();
    }
    let path = String::from_utf8_lossy(&buf[..len]).into_owned();
    match std::fs::read(&path) {
        Ok(bytes) => sha256_hex(&bytes),
        Err(_) => String::new(),
    }
}

const BLOCKED_MODULE_PATTERNS: &[&str] = &[
    "vtbr-dx12",
    "modmenu",
    "cheatengine",
    "vehdebug",
    "speedhack",
    "scripthook",
    "trainer",
    "x64dbg",
    "scylla",
    "luahook",
];

fn scan_process_integrity() -> (u32, Vec<String>) {
    let mut flags: u32 = 0;
    let mut hits: Vec<String> = Vec::new();

    unsafe {
        if IsDebuggerPresent() != 0 {
            flags |= AC_FLAG_DEBUGGER;
            hits.push("IsDebuggerPresent".into());
        }

        let snap = CreateToolhelp32Snapshot(
            TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32,
            GetCurrentProcessId(),
        );
        if !snap.is_null() && snap != INVALID_HANDLE_VALUE {
            let mut me: MODULEENTRY32A = std::mem::zeroed();
            me.dwSize = std::mem::size_of::<MODULEENTRY32A>() as u32;
            if Module32First(snap, &mut me) != 0 {
                loop {
                    let end = me.szModule.iter().position(|&b| b == 0).unwrap_or(me.szModule.len());
                    let name = String::from_utf8_lossy(&me.szModule[..end]).to_ascii_lowercase();
                    if BLOCKED_MODULE_PATTERNS.iter().any(|pat| name.contains(pat)) {
                        flags |= AC_FLAG_SUSPICIOUS_DLL;
                        hits.push(name);
                    }
                    if Module32Next(snap, &mut me) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
    }

    (flags, hits)
}

fn bootstrap_sixm() {
    let log_path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("sixm_runtime.log")))
        .unwrap_or_else(|| PathBuf::from("sixm_runtime.log"));

    let self_hash = compute_self_sha256();
    let (module_flags, hits) = scan_process_integrity();

    log_line(
        &log_path,
        &format!(
            "[SixM] Clean MP dxgi.dll attached (zero cheats) sha256={} ac_flags=0x{:x}",
            self_hash, module_flags
        ),
    );
    if !hits.is_empty() {
        log_line(&log_path, &format!("[SixM-AC] Alertas locais: {}", hits.join(", ")));
    }

    let Some(session_path) = find_session_path() else {
        log_line(&log_path, "[SixM] SIXM_SESSION nao encontrado; proxy em modo passthrough.");
        return;
    };

    let Ok(c_path) = CString::new(session_path.to_string_lossy().as_bytes()) else {
        log_line(&log_path, "[SixM] Caminho de sessao invalido.");
        return;
    };
    let c_hash = CString::new(self_hash.as_bytes()).unwrap_or_else(|_| CString::new("").unwrap());

    let rc = unsafe {
        sixm_client::sixm_init_with_integrity(c_path.as_ptr(), c_hash.as_ptr(), module_flags)
    };
    if rc != 0 {
        log_line(&log_path, &format!("[SixM] sixm_init falhou (rc={}) para {:?}", rc, session_path));
        return;
    }

    let mut bridge = memory::GameBridge::new();
    if let Some(p) = bridge.profile_path() {
        log_line(
            &log_path,
            &format!(
                "[SixM] Perfil RVA carregado de {:?} (active={})",
                p,
                bridge.profile.is_active()
            ),
        );
    } else {
        log_line(
            &log_path,
            "[SixM] Nenhum sixm-rvas.json encontrado; sync de posicao em modo passivo (chat/players ativos).",
        );
    }

    let overlay_state = Arc::new(Mutex::new(overlay::OverlayShared {
        rva_active: bridge.profile.is_active(),
        ..Default::default()
    }));
    overlay::spawn_overlay(Arc::clone(&overlay_state), &STOP_FLAG);

    log_line(&log_path, &format!("[SixM] Sessao iniciada via {:?}; aguardando handshake Anti-Cheat UDP...", session_path));

    let mut logged_conn = false;
    let mut logged_kick = false;
    let mut hook_installed = false;
    while !STOP_FLAG.load(Ordering::Relaxed) {
        let mut kick_code: u16 = 0;
        let mut kick_buf = [0u8; 160];
        if !logged_kick
            && unsafe {
                sixm_client::sixm_get_kick_reason(
                    &mut kick_code,
                    kick_buf.as_mut_ptr(),
                    kick_buf.len() as u32,
                )
            } == 1
        {
            logged_kick = true;
            let reason = std::ffi::CStr::from_bytes_until_nul(&kick_buf)
                .ok()
                .and_then(|c| c.to_str().ok())
                .unwrap_or("Desconectado");
            let msg = format!("({}) {}", kick_code, reason);
            log_line(&log_path, &format!("[SixM-AC] Desconectado pelo servidor {}", msg));
            if let Ok(mut st) = overlay_state.lock() {
                st.kick_banner = Some(msg);
            }
        }

        if sixm_client::sixm_is_connected() == 1 {
            let mut h = 0u8;
            let mut m = 0u8;
            let mut w = 0u8;
            unsafe { sixm_client::sixm_get_world_state(&mut h, &mut m, &mut w); }

            if !logged_conn {
                logged_conn = true;
                let pid = sixm_client::sixm_get_local_player_id();
                log_line(
                    &log_path,
                    &format!(
                        "[SixM] Conectado (AC verificado)! player_id={} world={:02}:{:02} weather={}",
                        pid, h, m, w
                    ),
                );
                if let Ok(mut st) = overlay_state.lock() {
                    st.push_chat(
                        "SixM".into(),
                        format!("Conectado (ID #{}). Pressione T para chat ou segure Tab para jogadores.", pid),
                    );
                }
            }

            // Sincroniza posicao/vida/skin/veiculo local -> servidor e aplica relogio autoritativo do servidor
            let mut cur_pos = [0.0f32; 3];
            if let Some(motion) = bridge.read_local_motion() {
                cur_pos = [motion.x, motion.y, motion.z];
                sixm_client::sixm_set_local_state_ex(
                    motion.x,
                    motion.y,
                    motion.z,
                    motion.heading,
                    motion.vx,
                    motion.vy,
                    motion.vz,
                    motion.health,
                    motion.flags,
                    motion.model_hash,
                    motion.veh_model_hash,
                );
            }
            bridge.apply_world_clock(h, m);

            // M5: Instala hook limpo em main_tick_callsite assim que title_image_base estiver pronto
            if !hook_installed && bridge.profile.has_spawner() {
                let tb = bridge.title_base();
                if tb != 0 {
                    match spawner::try_install_main_tick_hook(tb, &bridge.profile) {
                        Ok(()) => {
                            hook_installed = true;
                            log_line(
                                &log_path,
                                &format!("[SixM-M5] Hook main_tick instalado em title_base=0x{:x} (spawner remoto ativo).", tb),
                            );
                        }
                        Err(_) => {}
                    }
                }
            }

            // M4/M5: Atualiza camera 3D (para nametags) e movimenta/spawna avatares remotos na main thread
            let cam = bridge.read_camera();
            let mut remotes = [sixm_client::SixMRemotePlayer {
                player_id: 0,
                x: 0.0, y: 0.0, z: 0.0, heading: 0.0,
                vx: 0.0, vy: 0.0, vz: 0.0,
                health: 100, flags: 0, model_hash: 0, veh_model_hash: 0,
                name: [0; 32],
            }; 32];
            let rcount = unsafe { sixm_client::sixm_get_remote_players(remotes.as_mut_ptr(), 32) } as usize;
            let synced_avatars = if hook_installed {
                spawner::update_remote_targets(&remotes[..rcount]);
                spawner::spawned_avatar_count()
            } else {
                bridge.sync_remote_avatars(&remotes[..rcount])
            };

            if let Ok(mut st) = overlay_state.lock() {
                st.camera = cam;
                if cur_pos != [0.0, 0.0, 0.0] {
                    st.local_pos = cur_pos;
                }
                st.synced_avatars = synced_avatars;
            }
        }

        // Poll chat incoming -> log + overlay HUD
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
            if let Ok(mut st) = overlay_state.lock() {
                st.push_chat(name.to_string(), text.to_string());
            }
        }

        std::thread::sleep(Duration::from_millis(50));
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllMain(hinst: HMODULE, reason: u32, _reserved: *mut c_void) -> BOOL {
    match reason {
        DLL_PROCESS_ATTACH => {
            SELF_MODULE.store(hinst as usize, Ordering::Relaxed);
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
