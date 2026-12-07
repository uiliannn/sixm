//! SixM Fork-Agnostic In-Game HUD Overlay (Chat `Y` + Player List `F3` + HUD `F4` + Status/AC Pill)
//!
//! - Arquitetura ultra-leve sem `WS_EX_LAYERED` / sem janela fullscreen transparente:
//!   usa janelas `WS_POPUP | WS_EX_TOPMOST` compactas e opacas (Pill 680x32 no topo,
//!   Chat 540x220 embaixo e Player List 560x260 quando abertos).
//! - 100% imune a drops de colorkey/alpha do DWM, DX12 Flip, DLSS FrameGen e RTSS.
//! - Zero cheats: exibe apenas status SixM/AC, chat multiplayer e lista de jogadores.

#![allow(non_snake_case, non_camel_case_types)]

use std::collections::VecDeque;
use std::ffi::{c_void, CStr, CString};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sixm_protocol::{FLAG_DEAD, FLAG_IN_VEHICLE, FLAG_SPRINTING};

use crate::memory::CameraFrame;

type HWND = *mut c_void;
type HDC = *mut c_void;
type HBITMAP = *mut c_void;
type HBRUSH = *mut c_void;
type HPEN = *mut c_void;
type HFONT = *mut c_void;
type HGDIOBJ = *mut c_void;
type HINSTANCE = *mut c_void;
type LPARAM = isize;
type WPARAM = usize;
type LRESULT = isize;
type BOOL = i32;

const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

const SW_SHOWNOACTIVATE: i32 = 4;
const SW_HIDE: i32 = 0;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const SWP_NOOWNERZORDER: u32 = 0x0200;
const HWND_TOPMOST: HWND = -1isize as HWND;

const WM_PAINT: u32 = 0x000F;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_DESTROY: u32 = 0x0002;
const PM_REMOVE: u32 = 0x0001;
const TRANSPARENT_BK: i32 = 1;
const SRCCOPY: u32 = 0x00CC_0020;

const VK_F3: i32 = 0x72;
const VK_F4: i32 = 0x73;
const VK_RETURN: i32 = 0x0D;
const VK_ESCAPE: i32 = 0x1B;
const VK_BACK: i32 = 0x08;
const VK_Y: i32 = 0x59;
const VK_SHIFT: i32 = 0x10;
const VK_CONTROL: i32 = 0x11;
const VK_MENU: i32 = 0x12;

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

#[repr(C)]
#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: u32,
    wParam: WPARAM,
    lParam: LPARAM,
    time: u32,
    pt: POINT,
    lPrivate: u32,
}

#[repr(C)]
struct WNDCLASSEXA {
    cbSize: u32,
    style: u32,
    lpfnWndProc: Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: HINSTANCE,
    hIcon: *mut c_void,
    hCursor: *mut c_void,
    hbrBackground: HBRUSH,
    lpszMenuName: *const u8,
    lpszClassName: *const u8,
    hIconSm: *mut c_void,
}

#[repr(C)]
struct PAINTSTRUCT {
    hdc: HDC,
    fErase: BOOL,
    rcPaint: RECT,
    fRestore: BOOL,
    fIncUpdate: BOOL,
    rgbReserved: [u8; 32],
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExA(wc: *const WNDCLASSEXA) -> u16;
    fn CreateWindowExA(
        dwExStyle: u32,
        lpClassName: *const u8,
        lpWindowName: *const u8,
        dwStyle: u32,
        x: i32,
        y: i32,
        nWidth: i32,
        nHeight: i32,
        hWndParent: HWND,
        hMenu: *mut c_void,
        hInstance: HINSTANCE,
        lpParam: *mut c_void,
    ) -> HWND;
    fn DefWindowProcA(hwnd: HWND, msg: u32, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    fn ShowWindow(hwnd: HWND, nCmdShow: i32) -> BOOL;
    fn SetWindowPos(hwnd: HWND, insertAfter: HWND, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> BOOL;
    fn GetForegroundWindow() -> HWND;
    fn GetWindowThreadProcessId(hwnd: HWND, lpdwProcessId: *mut u32) -> u32;
    fn GetClassNameA(hwnd: HWND, lpClassName: *mut u8, nMaxCount: i32) -> i32;
    fn GetWindowRect(hwnd: HWND, lpRect: *mut RECT) -> BOOL;
    fn IsWindowVisible(hwnd: HWND) -> BOOL;
    fn EnumWindows(lpEnumFunc: unsafe extern "system" fn(HWND, LPARAM) -> BOOL, lParam: LPARAM) -> BOOL;
    fn PeekMessageA(lpMsg: *mut MSG, hwnd: HWND, min: u32, max: u32, remove: u32) -> BOOL;
    fn TranslateMessage(lpMsg: *const MSG) -> BOOL;
    fn DispatchMessageA(lpMsg: *const MSG) -> LRESULT;
    fn InvalidateRect(hwnd: HWND, lpRect: *const RECT, bErase: BOOL) -> BOOL;
    fn UpdateWindow(hwnd: HWND) -> BOOL;
    fn BeginPaint(hwnd: HWND, lpPaint: *mut PAINTSTRUCT) -> HDC;
    fn EndPaint(hwnd: HWND, lpPaint: *const PAINTSTRUCT) -> BOOL;
    fn FillRect(hdc: HDC, lprc: *const RECT, hbr: HBRUSH) -> i32;
    fn DrawTextW(hdc: HDC, lpchText: *const u16, cchText: i32, lprc: *mut RECT, format: u32) -> i32;
    fn GetAsyncKeyState(vKey: i32) -> i16;
    fn MapVirtualKeyA(uCode: u32, uMapType: u32) -> u32;
    fn ToUnicode(
        wVirtKey: u32,
        wScanCode: u32,
        lpKeyState: *const u8,
        pwszBuff: *mut u16,
        cchBuff: i32,
        wFlags: u32,
    ) -> i32;
    fn DestroyWindow(hwnd: HWND) -> BOOL;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: HDC) -> HDC;
    fn DeleteDC(hdc: HDC) -> BOOL;
    fn CreateCompatibleBitmap(hdc: HDC, cx: i32, cy: i32) -> HBITMAP;
    fn SelectObject(hdc: HDC, h: HGDIOBJ) -> HGDIOBJ;
    fn DeleteObject(ho: HGDIOBJ) -> BOOL;
    fn BitBlt(hdc: HDC, x: i32, y: i32, cx: i32, cy: i32, src: HDC, x1: i32, y1: i32, rop: u32) -> BOOL;
    fn CreateSolidBrush(color: u32) -> HBRUSH;
    fn CreatePen(iStyle: i32, cWidth: i32, color: u32) -> HPEN;
    fn Rectangle(hdc: HDC, left: i32, top: i32, right: i32, bottom: i32) -> BOOL;
    fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    fn SetTextColor(hdc: HDC, color: u32) -> u32;
    fn CreateFontA(
        cHeight: i32, cWidth: i32, cEscapement: i32, cOrientation: i32, cWeight: i32,
        bItalic: u32, bUnderline: u32, bStrikeOut: u32, iCharSet: u32,
        iOutPrecision: u32, iClipPrecision: u32, iQuality: u32, iPitchAndFamily: u32,
        pszFaceName: *const u8,
    ) -> HFONT;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleA(lpModuleName: *const u8) -> HINSTANCE;
    fn GetCurrentProcessId() -> u32;
}

fn hud_log(msg: &str) {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("sixm_runtime.log"))
            {
                let _ = writeln!(f, "[SixM-HUD] {}", msg);
            }
        }
    }
}

pub struct ChatLine {
    pub sender: String,
    pub text: String,
    pub at: Instant,
}

pub struct OverlayShared {
    pub visible: bool,
    pub chat_open: bool,
    pub tab_held: bool,
    pub chat_input: String,
    pub chat_lines: VecDeque<ChatLine>,
    pub kick_banner: Option<String>,
    pub rva_active: bool,
    pub camera: Option<CameraFrame>,
    pub local_pos: [f32; 3],
    pub synced_avatars: usize,
    pub game_hwnd: usize,
    pub overlay_hwnd: usize,
    pub chat_hwnd: usize,
    pub players_hwnd: usize,
}

impl Default for OverlayShared {
    fn default() -> Self {
        Self {
            visible: true,
            chat_open: false,
            tab_held: false,
            chat_input: String::new(),
            chat_lines: VecDeque::new(),
            kick_banner: None,
            rva_active: false,
            camera: None,
            local_pos: [0.0; 3],
            synced_avatars: 0,
            game_hwnd: 0,
            overlay_hwnd: 0,
            chat_hwnd: 0,
            players_hwnd: 0,
        }
    }
}

impl OverlayShared {
    pub fn push_chat(&mut self, sender: String, text: String) {
        if self.chat_lines.len() >= 10 {
            self.chat_lines.pop_front();
        }
        self.chat_lines.push_back(ChatLine {
            sender,
            text,
            at: Instant::now(),
        });
    }
}

static OVERLAY_PTR: std::sync::OnceLock<Arc<Mutex<OverlayShared>>> = std::sync::OnceLock::new();

struct EnumCtx {
    pid: u32,
    exclude: [HWND; 3],
    found: HWND,
    best_area: i64,
}

unsafe fn is_console_window(hwnd: HWND) -> bool {
    let mut cls = [0u8; 64];
    let n = GetClassNameA(hwnd, cls.as_mut_ptr(), cls.len() as i32) as usize;
    if n == 0 {
        return false;
    }
    let s = std::str::from_utf8(&cls[..n]).unwrap_or("");
    s.eq_ignore_ascii_case("ConsoleWindowClass") || s.eq_ignore_ascii_case("PseudoConsoleWindow")
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam as *mut EnumCtx);
    if ctx.exclude.contains(&hwnd) || IsWindowVisible(hwnd) == 0 || is_console_window(hwnd) {
        return 1;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == ctx.pid {
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r) != 0 {
            let w = (r.right - r.left) as i64;
            let h = (r.bottom - r.top) as i64;
            let area = w * h;
            if w >= 320 && h >= 240 && area > ctx.best_area {
                ctx.best_area = area;
                ctx.found = hwnd;
            }
        }
    }
    1
}

unsafe fn find_game_window(exclude: [HWND; 3]) -> HWND {
    let fg = GetForegroundWindow();
    if !fg.is_null() && !exclude.contains(&fg) && !is_console_window(fg) {
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, &mut pid);
        if pid == GetCurrentProcessId() {
            return fg;
        }
    }
    let mut ctx = EnumCtx {
        pid: GetCurrentProcessId(),
        exclude,
        found: std::ptr::null_mut(),
        best_area: 0,
    };
    EnumWindows(enum_proc, &mut ctx as *mut EnumCtx as LPARAM);
    ctx.found
}

unsafe fn draw_box(hdc: HDC, l: i32, t: i32, r: i32, b: i32, bg: u32, border: u32) {
    let brush = CreateSolidBrush(bg);
    let pen = CreatePen(0, 2, border);
    let old_b = SelectObject(hdc, brush);
    let old_p = SelectObject(hdc, pen);
    Rectangle(hdc, l, t, r, b);
    SelectObject(hdc, old_b);
    SelectObject(hdc, old_p);
    DeleteObject(brush);
    DeleteObject(pen);
}

unsafe fn draw_text_line(hdc: HDC, text: &str, l: i32, t: i32, r: i32, b: i32, color: u32) {
    SetTextColor(hdc, color);
    let mut rc = RECT { left: l, top: t, right: r, bottom: b };
    let wide: Vec<u16> = text.encode_utf16().collect();
    DrawTextW(hdc, wide.as_ptr(), wide.len() as i32, &mut rc, 0x0000_0020 | 0x0000_0004);
}

unsafe fn with_backbuffer(hwnd: HWND, hdc: HDC, f: impl FnOnce(HDC, i32, i32, HFONT)) {
    let mut rc = RECT::default();
    GetWindowRect(hwnd, &mut rc);
    let w = (rc.right - rc.left).max(1);
    let h = (rc.bottom - rc.top).max(1);

    let mem_dc = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, w, h);
    let old_bmp = SelectObject(mem_dc, bmp);
    SetBkMode(mem_dc, TRANSPARENT_BK);
    let font = CreateFontA(
        16, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, b"Segoe UI\0".as_ptr(),
    );
    let old_font = SelectObject(mem_dc, font);

    f(mem_dc, w, h, font);

    SelectObject(mem_dc, old_font);
    DeleteObject(font);
    BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    DeleteObject(bmp);
    DeleteDC(mem_dc);
}

unsafe fn paint_pill(hwnd: HWND, hdc: HDC, shared: &OverlayShared) {
    with_backbuffer(hwnd, hdc, |mem_dc, w, h, _| {
        let connected = sixm_client::sixm_is_connected() == 1;
        let pid = sixm_client::sixm_get_local_player_id();
        let rtt = sixm_client::sixm_get_rtt_ms();
        let mut wh = 12u8;
        let mut wm = 0u8;
        let mut ww = 0u8;
        sixm_client::sixm_get_world_state(&mut wh, &mut wm, &mut ww);

        let (pill_text, pill_border, pill_color) = if let Some(ref kick) = shared.kick_banner {
            (format!("SixM-AC KICK: {}", kick), rgb(255, 70, 90), rgb(255, 130, 140))
        } else if connected {
            let sync_tag = if shared.rva_active {
                if shared.synced_avatars > 0 {
                    format!("Sync ON ({} 3D)", shared.synced_avatars)
                } else {
                    "Sync ON".into()
                }
            } else {
                "Passivo".into()
            };
            (
                format!(
                    "SixM  |  ID #{}  |  {} ms  |  {:02}:{:02}  |  AC OK  |  {}   [Y Chat | F3 Players | F4 HUD]",
                    pid, rtt, wh, wm, sync_tag
                ),
                rgb(255, 64, 160),
                rgb(245, 248, 255),
            )
        } else {
            (
                "SixM  |  Conectando ao servidor (Anti-Cheat Handshake)...".into(),
                rgb(0, 210, 255),
                rgb(200, 230, 255),
            )
        };

        draw_box(mem_dc, 0, 0, w, h, rgb(14, 16, 26), pill_border);
        draw_text_line(mem_dc, &pill_text, 12, 0, w - 10, h, pill_color);
    });
}

unsafe fn paint_chat(hwnd: HWND, hdc: HDC, shared: &OverlayShared) {
    with_backbuffer(hwnd, hdc, |mem_dc, w, h, _| {
        draw_box(mem_dc, 0, 0, w, h, rgb(12, 14, 24), rgb(0, 200, 255));

        let mut cy = 8;
        for line in shared
            .chat_lines
            .iter()
            .filter(|l| shared.chat_open || l.at.elapsed() < Duration::from_secs(12))
            .rev()
            .take(8)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            let msg = format!("[{}] {}", line.sender, line.text);
            draw_text_line(mem_dc, &msg, 12, cy, w - 12, cy + 20, rgb(235, 240, 250));
            cy += 22;
        }

        if shared.chat_open {
            let in_top = h - 38;
            draw_box(mem_dc, 8, in_top, w - 8, in_top + 30, rgb(24, 28, 44), rgb(255, 64, 160));
            let prompt = format!("Chat > {}_", shared.chat_input);
            draw_text_line(mem_dc, &prompt, 16, in_top + 2, w - 16, in_top + 28, rgb(255, 255, 255));
        }
    });
}

unsafe fn paint_players(hwnd: HWND, hdc: HDC, shared: &OverlayShared) {
    with_backbuffer(hwnd, hdc, |mem_dc, w, h, _| {
        let connected = sixm_client::sixm_is_connected() == 1;
        let pid = sixm_client::sixm_get_local_player_id();
        let rtt = sixm_client::sixm_get_rtt_ms();
        let mut wh = 12u8;
        let mut wm = 0u8;
        let mut ww = 0u8;
        sixm_client::sixm_get_world_state(&mut wh, &mut wm, &mut ww);

        let mut remotes = [sixm_client::SixMRemotePlayer {
            player_id: 0,
            x: 0.0, y: 0.0, z: 0.0, heading: 0.0,
            vx: 0.0, vy: 0.0, vz: 0.0,
            health: 100, flags: 0, model_hash: 0, veh_model_hash: 0,
            name: [0; 32],
        }; 32];
        let count = if connected {
            sixm_client::sixm_get_remote_players(remotes.as_mut_ptr(), 32) as usize
        } else {
            0
        };

        draw_box(mem_dc, 0, 0, w, h, rgb(14, 16, 28), rgb(255, 64, 160));
        let title = format!("SixM Jogadores Online ({})  •  Relógio {:02}:{:02}", count + 1, wh, wm);
        draw_text_line(mem_dc, &title, 14, 8, w - 14, 32, rgb(0, 225, 255));

        let mut ry = 38;
        let row_h = 24;
        let me_row = format!(
            "#{}  Você (Local)   ({:.0}, {:.0}, {:.0})   Ping: {} ms   AC: OK",
            pid, shared.local_pos[0], shared.local_pos[1], shared.local_pos[2], rtt
        );
        draw_text_line(mem_dc, &me_row, 16, ry, w - 16, ry + row_h, rgb(140, 255, 190));
        ry += row_h;

        for rp in remotes.iter().take(count) {
            let name = CStr::from_bytes_until_nul(&rp.name)
                .ok()
                .and_then(|c| c.to_str().ok())
                .unwrap_or("Jogador");
            let dx = rp.x - shared.local_pos[0];
            let dy = rp.y - shared.local_pos[1];
            let dz = rp.z - shared.local_pos[2];
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            let state_badge = if (rp.flags & FLAG_DEAD) != 0 {
                " [Morto]"
            } else if (rp.flags & FLAG_IN_VEHICLE) != 0 {
                " [Carro]"
            } else if (rp.flags & FLAG_SPRINTING) != 0 {
                " [Correndo]"
            } else {
                ""
            };
            let row = format!(
                "#{}  {:<14}{}  {:.0}m  ({:.0}, {:.0}, {:.0})   HP: {}",
                rp.player_id, name, state_badge, dist, rp.x, rp.y, rp.z, rp.health
            );
            draw_text_line(mem_dc, &row, 16, ry, w - 16, ry + row_h, rgb(235, 240, 255));
            ry += row_h;
        }
    });
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wParam: WPARAM, lParam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(lock) = OVERLAY_PTR.get() {
                if let Ok(st) = lock.lock() {
                    let h = hwnd as usize;
                    if h == st.overlay_hwnd {
                        paint_pill(hwnd, hdc, &st);
                    } else if h == st.chat_hwnd {
                        paint_chat(hwnd, hdc, &st);
                    } else if h == st.players_hwnd {
                        paint_players(hwnd, hdc, &st);
                    }
                }
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_DESTROY => 0,
        _ => DefWindowProcA(hwnd, msg, wParam, lParam),
    }
}

unsafe fn poll_keyboard_input(
    shared: &Arc<Mutex<OverlayShared>>,
    prev_keys: &mut [bool; 256],
    key_logs: &mut u32,
) -> bool {
    let mut curr = [false; 256];
    for vk in 8..255usize {
        curr[vk] = (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0;
    }

    let edge = |vk: i32, c: &[bool; 256], p: &[bool; 256]| -> bool {
        let idx = vk as usize;
        c[idx] && !p[idx]
    };

    let mut dirty = false;
    if let Ok(mut st) = shared.lock() {
        if edge(VK_F4, &curr, prev_keys) {
            st.visible = !st.visible;
            dirty = true;
            if *key_logs < 6 {
                *key_logs += 1;
                hud_log(&format!("Tecla F4 -> visible={}", st.visible));
            }
        }

        if edge(VK_F3, &curr, prev_keys) && !st.chat_open {
            st.tab_held = !st.tab_held;
            dirty = true;
            if *key_logs < 6 {
                *key_logs += 1;
                hud_log(&format!("Tecla F3 -> players_open={}", st.tab_held));
            }
        }

        if !st.chat_open {
            if edge(VK_Y, &curr, prev_keys) && !curr[VK_CONTROL as usize] && !curr[VK_MENU as usize] {
                st.chat_open = true;
                st.chat_input.clear();
                dirty = true;
                if *key_logs < 6 {
                    *key_logs += 1;
                    hud_log("Tecla Y -> chat_open=true");
                }
            }
        } else {
            if edge(VK_ESCAPE, &curr, prev_keys) {
                st.chat_open = false;
                st.chat_input.clear();
                dirty = true;
            } else if edge(VK_RETURN, &curr, prev_keys) {
                let text = st.chat_input.trim().to_string();
                st.chat_input.clear();
                st.chat_open = false;
                if !text.is_empty() {
                    if let Ok(c) = CString::new(text.as_bytes()) {
                        sixm_client::sixm_send_chat(c.as_ptr());
                    }
                }
                dirty = true;
            } else if edge(VK_BACK, &curr, prev_keys) {
                st.chat_input.pop();
                dirty = true;
            } else {
                let mut ks = [0u8; 256];
                if curr[VK_SHIFT as usize] {
                    ks[VK_SHIFT as usize] = 0x80;
                }
                for vk in 0x20..=0xDFusize {
                    if curr[vk] && !prev_keys[vk] {
                        let scan = MapVirtualKeyA(vk as u32, 0);
                        let mut out_w = [0u16; 4];
                        let n = ToUnicode(vk as u32, scan, ks.as_ptr(), out_w.as_mut_ptr(), 4, 0);
                        if n > 0 {
                            let s = String::from_utf16_lossy(&out_w[..n as usize]);
                            for ch in s.chars() {
                                if !ch.is_control() && st.chat_input.len() < 200 {
                                    st.chat_input.push(ch);
                                    dirty = true;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    *prev_keys = curr;
    dirty
}

unsafe fn create_hud_window(hinst: HINSTANCE, cls: &[u8], title: &[u8], w: i32, h: i32) -> HWND {
    CreateWindowExA(
        WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        cls.as_ptr(),
        title.as_ptr(),
        WS_POPUP,
        0,
        0,
        w,
        h,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        hinst,
        std::ptr::null_mut(),
    )
}

pub fn spawn_overlay(shared: Arc<Mutex<OverlayShared>>, stop: &'static AtomicBool) {
    let _ = OVERLAY_PTR.set(Arc::clone(&shared));

    std::thread::spawn(move || unsafe {
        let hinst = GetModuleHandleA(std::ptr::null());
        let cls = b"SixMCompactHudClass\0";
        let wc = WNDCLASSEXA {
            cbSize: std::mem::size_of::<WNDCLASSEXA>() as u32,
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        RegisterClassExA(&wc);

        let mut game_seen_at: Option<Instant> = None;
        while !stop.load(Ordering::Relaxed) {
            let g = find_game_window([std::ptr::null_mut(); 3]);
            if !g.is_null() {
                let t0 = *game_seen_at.get_or_insert_with(Instant::now);
                if t0.elapsed() >= Duration::from_secs(6) {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        if stop.load(Ordering::Relaxed) {
            return;
        }

        let pill_hwnd = create_hud_window(hinst, cls, b"SixM Pill\0", 680, 32);
        let chat_hwnd = create_hud_window(hinst, cls, b"SixM Chat\0", 540, 220);
        let players_hwnd = create_hud_window(hinst, cls, b"SixM Players\0", 560, 220);
        if pill_hwnd.is_null() {
            return;
        }

        if let Ok(mut st) = shared.lock() {
            st.overlay_hwnd = pill_hwnd as usize;
            st.chat_hwnd = chat_hwnd as usize;
            st.players_hwnd = players_hwnd as usize;
        }

        let exclude = [pill_hwnd, chat_hwnd, players_hwnd];
        let mut pill_shown = false;
        let mut chat_shown = false;
        let mut players_shown = false;
        let mut prev_keys = [false; 256];
        let mut key_logs: u32 = 0;
        let mut tick_n: u32 = 0;

        while !stop.load(Ordering::Relaxed) {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageA(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageA(&msg);
            }

            let game = find_game_window(exclude);
            if !game.is_null() {
                let mut gr = RECT::default();
                if GetWindowRect(game, &mut gr) != 0 {
                    let gw = (gr.right - gr.left).max(320);
                    let gh = (gr.bottom - gr.top).max(240);
                    let fg = GetForegroundWindow();
                    let mut fg_pid = 0u32;
                    if !fg.is_null() {
                        GetWindowThreadProcessId(fg, &mut fg_pid);
                    }
                    let active = fg == game
                        || exclude.contains(&fg)
                        || (fg_pid == GetCurrentProcessId() && !is_console_window(fg));

                    let dirty = if active {
                        poll_keyboard_input(&shared, &mut prev_keys, &mut key_logs)
                    } else {
                        false
                    };

                    let (visible, chat_open, show_players, recent_chat) = if let Ok(mut st) = shared.lock() {
                        st.game_hwnd = game as usize;
                        if !active {
                            st.tab_held = false;
                        }
                        let rc = st
                            .chat_lines
                            .iter()
                            .filter(|l| st.chat_open || l.at.elapsed() < Duration::from_secs(12))
                            .count();
                        (st.visible, st.chat_open, st.tab_held, rc)
                    } else {
                        (false, false, false, 0)
                    };

                    let want_pill = active && visible;
                    let want_chat = active && visible && (chat_open || recent_chat > 0);
                    let want_players = active && visible && show_players;

                    tick_n = tick_n.wrapping_add(1);
                    let repaint = dirty || tick_n % 6 == 0;

                    // 1. Pill compacto (680x32 no topo-centro — sem WS_EX_LAYERED!)
                    if want_pill {
                        let pw = 680.min(gw - 32);
                        let px = gr.left + ((gw - pw) / 2).max(16);
                        let py = gr.top + 38; // logo abaixo da barra de titulo
                        if !pill_shown || tick_n % 15 == 0 {
                            SetWindowPos(
                                pill_hwnd,
                                HWND_TOPMOST,
                                px,
                                py,
                                pw,
                                32,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                            );
                            if !pill_shown {
                                ShowWindow(pill_hwnd, SW_SHOWNOACTIVATE);
                                pill_shown = true;
                                hud_log(&format!("Compact Pill ativo em ({},{}) {}x32", px, py, pw));
                            }
                        }
                        if repaint {
                            InvalidateRect(pill_hwnd, std::ptr::null(), 0);
                            UpdateWindow(pill_hwnd);
                        }
                    } else if pill_shown {
                        ShowWindow(pill_hwnd, SW_HIDE);
                        pill_shown = false;
                    }

                    // 2. Chat compacto (centro-inferior)
                    if want_chat {
                        let cw = 540.min(gw - 32);
                        let lines_h = (recent_chat.min(8) as i32) * 22;
                        let input_h = if chat_open { 42 } else { 0 };
                        let ch = (lines_h + input_h + 22).max(56);
                        let cx = gr.left + ((gw - cw) / 2).max(16);
                        let cy = gr.top + (gh - ch - 36).max(80);
                        SetWindowPos(
                            chat_hwnd,
                            HWND_TOPMOST,
                            cx,
                            cy,
                            cw,
                            ch,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                        );
                        if !chat_shown {
                            ShowWindow(chat_hwnd, SW_SHOWNOACTIVATE);
                            chat_shown = true;
                        }
                        if repaint {
                            InvalidateRect(chat_hwnd, std::ptr::null(), 0);
                            UpdateWindow(chat_hwnd);
                        }
                    } else if chat_shown {
                        ShowWindow(chat_hwnd, SW_HIDE);
                        chat_shown = false;
                    }

                    // 3. Player List compacta (centro-topo)
                    if want_players {
                        let tw = 560.min(gw - 40);
                        let th = 180;
                        let tx = gr.left + (gw - tw) / 2;
                        let ty = gr.top + 80;
                        SetWindowPos(
                            players_hwnd,
                            HWND_TOPMOST,
                            tx,
                            ty,
                            tw,
                            th,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                        );
                        if !players_shown {
                            ShowWindow(players_hwnd, SW_SHOWNOACTIVATE);
                            players_shown = true;
                        }
                        if repaint {
                            InvalidateRect(players_hwnd, std::ptr::null(), 0);
                            UpdateWindow(players_hwnd);
                        }
                    } else if players_shown {
                        ShowWindow(players_hwnd, SW_HIDE);
                        players_shown = false;
                    }
                }
            }

            std::thread::sleep(Duration::from_millis(16));
        }

        DestroyWindow(pill_hwnd);
        DestroyWindow(chat_hwnd);
        DestroyWindow(players_hwnd);
    });
}
