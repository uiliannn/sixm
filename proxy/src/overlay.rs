//! SixM Fork-Agnostic In-Game HUD Overlay (Chat `T` + Player List `Tab` + Status/AC Pill)
//!
//! - Renderer-agnostic (funciona sobre DX12, DLSS, FSR, FrameGen e qualquer fork sem hooks invasivos).
//! - Double-buffered GDI com janela Win32 layered/transparente sincronizada ao HWND do jogo.
//! - Zero cheats: exibe apenas status SixM/AC, chat multiplayer e lista de jogadores conectados.

#![allow(non_snake_case, non_camel_case_types)]

use std::collections::VecDeque;
use std::ffi::{c_void, CStr, CString};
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
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const GWL_EXSTYLE: i32 = -20;

const LWA_COLORKEY: u32 = 0x0000_0001;
const LWA_ALPHA: u32 = 0x0000_0002;
const SW_SHOWNOACTIVATE: i32 = 4;
const SW_HIDE: i32 = 0;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const HWND_TOPMOST: HWND = -1isize as HWND;

const WM_PAINT: u32 = 0x000F;
const WM_DESTROY: u32 = 0x0002;
const WM_KEYDOWN: u32 = 0x0100;
const WM_SYSKEYDOWN: u32 = 0x0104;
const WM_KEYUP: u32 = 0x0101;
const WM_TIMER: u32 = 0x0113;
const WH_KEYBOARD_LL: i32 = 13;

const PM_REMOVE: u32 = 0x0001;
const TRANSPARENT_BK: i32 = 1;
const SRCCOPY: u32 = 0x00CC_0020;

const VK_F6: i32 = 0x75;
const VK_RETURN: i32 = 0x0D;
const VK_ESCAPE: i32 = 0x1B;
const VK_BACK: i32 = 0x08;
const VK_T: i32 = 0x54;
const VK_F9: i32 = 0x78;
const VK_SHIFT: i32 = 0x10;
const VK_CONTROL: i32 = 0x11;
const VK_MENU: i32 = 0x12;

type HHOOK = *mut c_void;

#[repr(C)]
struct KBDLLHOOKSTRUCT {
    vkCode: u32,
    scanCode: u32,
    flags: u32,
    time: u32,
    dwExtraInfo: usize,
}

const COLOR_KEY: u32 = 0x00FF_00FF; // Magenta colorkey (transparente)

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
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
    fn SetLayeredWindowAttributes(hwnd: HWND, crKey: u32, bAlpha: u8, dwFlags: u32) -> BOOL;
    fn ShowWindow(hwnd: HWND, nCmdShow: i32) -> BOOL;
    fn SetWindowPos(hwnd: HWND, insertAfter: HWND, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> BOOL;
    fn GetWindowLongA(hwnd: HWND, nIndex: i32) -> i32;
    fn SetWindowLongA(hwnd: HWND, nIndex: i32, dwNewLong: i32) -> i32;
    fn SetForegroundWindow(hwnd: HWND) -> BOOL;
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
    fn BeginPaint(hwnd: HWND, lpPaint: *mut PAINTSTRUCT) -> HDC;
    fn EndPaint(hwnd: HWND, lpPaint: *const PAINTSTRUCT) -> BOOL;
    fn FillRect(hdc: HDC, lprc: *const RECT, hbr: HBRUSH) -> i32;
    fn DrawTextW(hdc: HDC, lpchText: *const u16, cchText: i32, lprc: *mut RECT, format: u32) -> i32;
    fn GetAsyncKeyState(vKey: i32) -> i16;
    fn GetKeyboardState(lpKeyState: *mut u8) -> BOOL;
    fn ToUnicode(
        wVirtKey: u32,
        wScanCode: u32,
        lpKeyState: *const u8,
        pwszBuff: *mut u16,
        cchBuff: i32,
        wFlags: u32,
    ) -> i32;
    fn SetWindowsHookExA(
        idHook: i32,
        lpfn: unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT,
        hmod: HINSTANCE,
        dwThreadId: u32,
    ) -> HHOOK;
    fn UnhookWindowsHookEx(hhk: HHOOK) -> BOOL;
    fn CallNextHookEx(hhk: HHOOK, nCode: i32, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    fn SetTimer(hwnd: HWND, nIDEvent: usize, uElapse: u32, lpTimerFunc: *const c_void) -> usize;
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
    fn RoundRect(hdc: HDC, left: i32, top: i32, right: i32, bottom: i32, w: i32, h: i32) -> BOOL;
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
    exclude: HWND,
    found: HWND,
    best_area: i64,
}

unsafe fn is_console_window(hwnd: HWND) -> bool {
    let mut cls = [0u8; 64];
    let n = GetClassNameA(hwnd, cls.as_mut_ptr(), cls.len() as i32) as usize;
    if n == 0 { return false; }
    let s = std::str::from_utf8(&cls[..n]).unwrap_or("");
    s.eq_ignore_ascii_case("ConsoleWindowClass") || s.eq_ignore_ascii_case("PseudoConsoleWindow")
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam as *mut EnumCtx);
    if hwnd == ctx.exclude || IsWindowVisible(hwnd) == 0 || is_console_window(hwnd) {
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

unsafe fn find_game_window(exclude: HWND) -> HWND {
    // Primeiro tenta a janela em foco se pertencer ao nosso processo (e nao for console)
    let fg = GetForegroundWindow();
    if !fg.is_null() && fg != exclude && !is_console_window(fg) {
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, &mut pid);
        if pid == GetCurrentProcessId() {
            return fg;
        }
    }
    // Senao escolhe a maior janela visivel do processo (ignorando ConsoleWindowClass)
    let mut ctx = EnumCtx {
        pid: GetCurrentProcessId(),
        exclude,
        found: std::ptr::null_mut(),
        best_area: 0,
    };
    EnumWindows(enum_proc, &mut ctx as *mut EnumCtx as LPARAM);
    ctx.found
}

unsafe fn set_click_through(hwnd: HWND, click_through: bool) {
    let ex = GetWindowLongA(hwnd, GWL_EXSTYLE) as u32;
    let new_ex = if click_through {
        ex | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE
    } else {
        ex & !(WS_EX_TRANSPARENT | WS_EX_NOACTIVATE)
    };
    SetWindowLongA(hwnd, GWL_EXSTYLE, new_ex as i32);
}

unsafe fn draw_panel(hdc: HDC, l: i32, t: i32, r: i32, b: i32, bg: u32, border: u32) {
    let brush = CreateSolidBrush(bg);
    let pen = CreatePen(0, 1, border);
    let old_b = SelectObject(hdc, brush);
    let old_p = SelectObject(hdc, pen);
    RoundRect(hdc, l, t, r, b, 10, 10);
    SelectObject(hdc, old_b);
    SelectObject(hdc, old_p);
    DeleteObject(brush);
    DeleteObject(pen);
}

unsafe fn draw_text_line(hdc: HDC, text: &str, l: i32, t: i32, r: i32, b: i32, color: u32) {
    SetTextColor(hdc, color);
    let mut rc = RECT { left: l, top: t, right: r, bottom: b };
    let wide: Vec<u16> = text.encode_utf16().collect();
    DrawTextW(hdc, wide.as_ptr(), wide.len() as i32, &mut rc, 0x0000_0020 | 0x0000_0004); // DT_SINGLELINE | DT_VCENTER
}

unsafe fn paint_hud(hwnd: HWND, hdc: HDC, shared: &OverlayShared) {
    let mut rc = RECT::default();
    GetWindowRect(hwnd, &mut rc);
    let w = (rc.right - rc.left).max(1);
    let h = (rc.bottom - rc.top).max(1);

    let mem_dc = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, w, h);
    let old_bmp = SelectObject(mem_dc, bmp);

    // Fundo magenta transparente (colorkey)
    let key_brush = CreateSolidBrush(COLOR_KEY);
    let full = RECT { left: 0, top: 0, right: w, bottom: h };
    FillRect(mem_dc, &full, key_brush);
    DeleteObject(key_brush);

    if shared.visible {
        SetBkMode(mem_dc, TRANSPARENT_BK);
        let font = CreateFontA(
            16, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, b"Segoe UI\0".as_ptr(),
        );
        let old_font = SelectObject(mem_dc, font);

        let connected = sixm_client::sixm_is_connected() == 1;
        let pid = sixm_client::sixm_get_local_player_id();
        let rtt = sixm_client::sixm_get_rtt_ms();
        let mut wh = 12u8;
        let mut wm = 0u8;
        let mut ww = 0u8;
        sixm_client::sixm_get_world_state(&mut wh, &mut wm, &mut ww);

        // 0. M4: 3D Nametags flutuantes sobre cada jogador remoto (projetados pela camera 3D)
        let mut remotes = [sixm_client::SixMRemotePlayer {
            player_id: 0,
            x: 0.0, y: 0.0, z: 0.0, heading: 0.0,
            vx: 0.0, vy: 0.0, vz: 0.0,
            health: 100, flags: 0, model_hash: 0, veh_model_hash: 0,
            name: [0; 32],
        }; 32];
        let remote_count = if connected {
            sixm_client::sixm_get_remote_players(remotes.as_mut_ptr(), 32) as usize
        } else {
            0
        };

        if connected && remote_count > 0 {
            if let Some(cam) = shared.camera {
                for rp in remotes.iter().take(remote_count) {
                    if rp.x == 0.0 && rp.y == 0.0 && rp.z == 0.0 {
                        continue;
                    }
                    if let Some((sx, sy, dist)) =
                        cam.project_world_to_screen([rp.x, rp.y, rp.z + 1.15], w as f32, h as f32)
                    {
                        if dist > 250.0 {
                            continue;
                        }
                        let name = CStr::from_bytes_until_nul(&rp.name)
                            .ok()
                            .and_then(|c| c.to_str().ok())
                            .unwrap_or("Jogador");
                        let state_tag = if (rp.flags & FLAG_DEAD) != 0 {
                            " [Morto]"
                        } else if (rp.flags & FLAG_IN_VEHICLE) != 0 {
                            " [Carro]"
                        } else if (rp.flags & FLAG_SPRINTING) != 0 {
                            " [Correndo]"
                        } else {
                            ""
                        };
                        let tag = format!("{} #{}{}  •  {:.0}m", name, rp.player_id, state_tag, dist);
                        let tag_w = ((tag.chars().count() as i32) * 8 + 26).clamp(110, 320);
                        let tag_h = 30;
                        let tx = (sx as i32) - tag_w / 2;
                        let ty = (sy as i32) - tag_h - 6;

                        draw_panel(mem_dc, tx, ty, tx + tag_w, ty + tag_h, rgb(14, 16, 28), rgb(0, 225, 255));
                        draw_text_line(mem_dc, &tag, tx + 8, ty + 2, tx + tag_w - 8, ty + 20, rgb(245, 248, 255));

                        // Mini barra de HP
                        let hp_pct = (rp.health.min(100) as f32) / 100.0;
                        let bar_w = tag_w - 16;
                        let fill_w = ((bar_w as f32) * hp_pct) as i32;
                        let bar_bg = CreateSolidBrush(rgb(40, 44, 62));
                        let bg_rc = RECT { left: tx + 8, top: ty + 22, right: tx + 8 + bar_w, bottom: ty + 26 };
                        FillRect(mem_dc, &bg_rc, bar_bg);
                        DeleteObject(bar_bg);

                        let hp_col = if rp.health > 50 { rgb(43, 230, 122) } else { rgb(255, 70, 90) };
                        let bar_fg = CreateSolidBrush(hp_col);
                        let fg_rc = RECT { left: tx + 8, top: ty + 22, right: tx + 8 + fill_w.max(0), bottom: ty + 26 };
                        FillRect(mem_dc, &fg_rc, bar_fg);
                        DeleteObject(bar_fg);
                    }
                }
            }
        }

        // 1. Top-center Status & Anti-Cheat Pill (nao sobrepoe o monitor de FPS no canto superior esquerdo)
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
                    "SixM  |  ID #{}  |  {} ms  |  {:02}:{:02}  |  AC OK  |  {}   [T Chat | F6 Players | F9 HUD]",
                    pid, rtt, wh, wm, sync_tag
                ),
                rgb(255, 64, 160),
                rgb(240, 244, 255),
            )
        } else {
            (
                "SixM  |  Conectando ao servidor (Anti-Cheat Handshake)...".into(),
                rgb(0, 210, 255),
                rgb(200, 230, 255),
            )
        };

        let pill_w = 660.min(w - 32);
        let pill_x = ((w - pill_w) / 2).max(16);
        draw_panel(mem_dc, pill_x, 12, pill_x + pill_w, 42, rgb(14, 16, 26), pill_border);
        draw_text_line(mem_dc, &pill_text, pill_x + 14, 14, pill_x + pill_w - 10, 40, pill_color);

        // 2. Bottom-left Chat Feed + Input (`T`)
        let recent_count = shared
            .chat_lines
            .iter()
            .filter(|l| shared.chat_open || l.at.elapsed() < Duration::from_secs(12))
            .count();

        if shared.chat_open || recent_count > 0 {
            let box_w = 460.min(w - 32);
            let lines_h = (recent_count.min(8) as i32) * 22;
            let input_h = if shared.chat_open { 34 } else { 0 };
            let box_h = (lines_h + input_h + 18).max(48);
            let top = (h - box_h - 24).max(60);

            draw_panel(mem_dc, 16, top, 16 + box_w, top + box_h, rgb(12, 14, 24), rgb(0, 200, 255));

            let mut y = top + 8;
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
                draw_text_line(mem_dc, &msg, 26, y, 16 + box_w - 10, y + 20, rgb(235, 240, 250));
                y += 22;
            }

            if shared.chat_open {
                let in_top = top + box_h - 36;
                draw_panel(mem_dc, 24, in_top, 16 + box_w - 8, in_top + 28, rgb(24, 28, 44), rgb(255, 64, 160));
                let prompt = format!("> {}_", shared.chat_input);
                draw_text_line(mem_dc, &prompt, 32, in_top + 2, 16 + box_w - 16, in_top + 26, rgb(255, 255, 255));
            }
        }

        // 3. Center-top Player List (`Tab`)
        if shared.tab_held && connected {
            let count = remote_count;
            let tbl_w = 540.min(w - 40);
            let tbl_x = (w - tbl_w) / 2;
            let tbl_y = 70;
            let row_h = 24;
            let tbl_h = 44 + ((count + 1) as i32) * row_h + 12;

            draw_panel(mem_dc, tbl_x, tbl_y, tbl_x + tbl_w, tbl_y + tbl_h, rgb(14, 16, 28), rgb(255, 64, 160));
            let title = format!("SixM Jogadores Online ({})  •  Relógio {:02}:{:02}", count + 1, wh, wm);
            draw_text_line(mem_dc, &title, tbl_x + 14, tbl_y + 8, tbl_x + tbl_w - 14, tbl_y + 32, rgb(0, 225, 255));

            let mut ry = tbl_y + 38;
            let me_row = format!(
                "#{}  Você (Local)   ({:.0}, {:.0}, {:.0})   Ping: {} ms   AC: OK",
                pid, shared.local_pos[0], shared.local_pos[1], shared.local_pos[2], rtt
            );
            draw_text_line(mem_dc, &me_row, tbl_x + 16, ry, tbl_x + tbl_w - 16, ry + row_h, rgb(140, 255, 190));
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
                draw_text_line(mem_dc, &row, tbl_x + 16, ry, tbl_x + tbl_w - 16, ry + row_h, rgb(235, 240, 255));
                ry += row_h;
            }
        }

        SelectObject(mem_dc, old_font);
        DeleteObject(font);
    }

    BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    DeleteObject(bmp);
    DeleteDC(mem_dc);
}

unsafe extern "system" fn ll_keyboard_proc(nCode: i32, wParam: WPARAM, lParam: LPARAM) -> LRESULT {
    if nCode >= 0 {
        let kb = &*(lParam as *const KBDLLHOOKSTRUCT);
        let vk = kb.vkCode as i32;
        let is_down = wParam == WM_KEYDOWN as usize || wParam == WM_SYSKEYDOWN as usize;
        let is_up = wParam == WM_KEYUP as usize;

        if let Some(lock) = OVERLAY_PTR.get() {
            if let Ok(mut st) = lock.lock() {
                let game = st.game_hwnd as HWND;
                let ov = st.overlay_hwnd as HWND;
                let fg = GetForegroundWindow();
                let game_focused = !game.is_null() && (fg == game || fg == ov);

                if game_focused {
                    // F9: toggle HUD
                    if vk == VK_F9 && is_down {
                        st.visible = !st.visible;
                        if !ov.is_null() { InvalidateRect(ov, std::ptr::null(), 0); }
                        return 1;
                    }
                    // F6: segurar para ver lista de jogadores (sem conflitar com Tab / Weapon Wheel)
                    if vk == VK_F6 && !st.chat_open {
                        if is_down { st.tab_held = true; }
                        if is_up { st.tab_held = false; }
                        if !ov.is_null() { InvalidateRect(ov, std::ptr::null(), 0); }
                        return 1;
                    }
                    // T: abre chat (sem roubar foco do jogo!)
                    if vk == VK_T && is_down && !st.chat_open {
                        let ctrl = (GetAsyncKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
                        let alt = (GetAsyncKeyState(VK_MENU) as u16 & 0x8000) != 0;
                        if !ctrl && !alt {
                            st.chat_open = true;
                            st.chat_input.clear();
                            if !ov.is_null() { InvalidateRect(ov, std::ptr::null(), 0); }
                            return 1;
                        }
                    }

                    // Enquanto chat esta aberto: consome todas as teclas para nao andar/atirar no jogo!
                    if st.chat_open {
                        if is_down {
                            if vk == VK_ESCAPE {
                                st.chat_open = false;
                                st.chat_input.clear();
                            } else if vk == VK_RETURN {
                                let text = st.chat_input.trim().to_string();
                                st.chat_input.clear();
                                st.chat_open = false;
                                if !text.is_empty() {
                                    if let Ok(c) = CString::new(text.as_bytes()) {
                                        sixm_client::sixm_send_chat(c.as_ptr());
                                    }
                                }
                            } else if vk == VK_BACK {
                                st.chat_input.pop();
                            } else {
                                let mut ks = [0u8; 256];
                                GetKeyboardState(ks.as_mut_ptr());
                                if (GetAsyncKeyState(VK_SHIFT) as u16 & 0x8000) != 0 {
                                    ks[VK_SHIFT as usize] = 0x80;
                                }
                                let mut out_w = [0u16; 4];
                                let n = ToUnicode(kb.vkCode, kb.scanCode, ks.as_ptr(), out_w.as_mut_ptr(), 4, 0);
                                if n > 0 {
                                    let s = String::from_utf16_lossy(&out_w[..n as usize]);
                                    for ch in s.chars() {
                                        if !ch.is_control() && st.chat_input.len() < 200 {
                                            st.chat_input.push(ch);
                                        }
                                    }
                                }
                            }
                            if !ov.is_null() { InvalidateRect(ov, std::ptr::null(), 0); }
                        }
                        return 1;
                    }
                }
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), nCode, wParam, lParam)
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wParam: WPARAM, lParam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(lock) = OVERLAY_PTR.get() {
                if let Ok(st) = lock.lock() {
                    paint_hud(hwnd, hdc, &st);
                }
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_TIMER => {
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_DESTROY => 0,
        _ => DefWindowProcA(hwnd, msg, wParam, lParam),
    }
}

pub fn spawn_overlay(shared: Arc<Mutex<OverlayShared>>, stop: &'static AtomicBool) {
    let _ = OVERLAY_PTR.set(Arc::clone(&shared));

    std::thread::spawn(move || unsafe {
        let hinst = GetModuleHandleA(std::ptr::null());
        let cls = b"SixMHudOverlayClass\0";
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

        let hwnd = CreateWindowExA(
            WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            cls.as_ptr(),
            b"SixM HUD\0".as_ptr(),
            WS_POPUP,
            0,
            0,
            1280,
            720,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null_mut(),
        );
        if hwnd.is_null() {
            return;
        }

        SetLayeredWindowAttributes(hwnd, COLOR_KEY, 235, LWA_COLORKEY | LWA_ALPHA);
        SetTimer(hwnd, 1, 50, std::ptr::null());

        let kb_hook = SetWindowsHookExA(WH_KEYBOARD_LL, ll_keyboard_proc, std::ptr::null_mut(), 0);

        if let Ok(mut st) = shared.lock() {
            st.overlay_hwnd = hwnd as usize;
        }

        let mut shown = false;

        while !stop.load(Ordering::Relaxed) {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageA(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageA(&msg);
            }

            let game = find_game_window(hwnd);
            if !game.is_null() {
                let mut gr = RECT::default();
                if GetWindowRect(game, &mut gr) != 0 {
                    let gw = (gr.right - gr.left).max(320);
                    let gh = (gr.bottom - gr.top).max(240);
                    let fg = GetForegroundWindow();
                    let active = fg == game || fg == hwnd;

                    if let Ok(mut st) = shared.lock() {
                        st.game_hwnd = game as usize;
                        if !active {
                            st.tab_held = false;
                        }
                    }

                    if active {
                        SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            gr.left,
                            gr.top,
                            gw,
                            gh,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                        if !shown {
                            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                            shown = true;
                        }
                    } else if shown {
                        ShowWindow(hwnd, SW_HIDE);
                        shown = false;
                    }
                }
            }

            std::thread::sleep(Duration::from_millis(16));
        }

        if !kb_hook.is_null() {
            UnhookWindowsHookEx(kb_hook);
        }
        DestroyWindow(hwnd);
    });
}
