//! SixM Fork-Agnostic In-Game HUD Overlay (Chat `Y` + Player List `F3` + HUD `F4` + Status/AC Pill)
//!
//! - Renderer-agnostic (funciona sobre DX12, DLSS, FSR, FrameGen, borderless e qualquer fork).
//! - Usa `UpdateLayeredWindow` (per-pixel alpha DIB 32-bit `ULW_ALPHA`) — superficie DWM de primeira
//!   classe no Windows 10/11, imune a drops de colorkey sobre DX12 Flip / Borderless.
//! - Zero cheats: exibe apenas status SixM/AC, nametags 3D, chat multiplayer e lista de jogadores.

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
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const GWL_EXSTYLE: i32 = -20;

const SW_SHOWNOACTIVATE: i32 = 4;
const SW_HIDE: i32 = 0;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const SWP_NOOWNERZORDER: u32 = 0x0200;
const HWND_TOPMOST: HWND = -1isize as HWND;

const WM_DESTROY: u32 = 0x0002;
const PM_REMOVE: u32 = 0x0001;
const TRANSPARENT_BK: i32 = 1;
const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;
const AC_SRC_OVER: u8 = 0x00;
const AC_SRC_ALPHA: u8 = 0x01;
const ULW_ALPHA: u32 = 0x0000_0002;

const VK_F3: i32 = 0x72;
const VK_F4: i32 = 0x73;
const VK_RETURN: i32 = 0x0D;
const VK_ESCAPE: i32 = 0x1B;
const VK_BACK: i32 = 0x08;
const VK_Y: i32 = 0x59;
const VK_SHIFT: i32 = 0x10;
const VK_CONTROL: i32 = 0x11;
const VK_MENU: i32 = 0x12;

const COLOR_KEY: u32 = 0x00FF_00FF; // Magenta sentinela (convertido para alpha=0 antes do UpdateLayeredWindow)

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
#[derive(Default, Clone, Copy)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct SIZE {
    cx: i32,
    cy: i32,
}

#[repr(C)]
struct BLENDFUNCTION {
    BlendOp: u8,
    BlendFlags: u8,
    SourceConstantAlpha: u8,
    AlphaFormat: u8,
}

#[repr(C)]
struct BITMAPINFOHEADER {
    biSize: u32,
    biWidth: i32,
    biHeight: i32,
    biPlanes: u16,
    biBitCount: u16,
    biCompression: u32,
    biSizeImage: u32,
    biXPelsPerMeter: i32,
    biYPelsPerMeter: i32,
    biClrUsed: u32,
    biClrImportant: u32,
}

#[repr(C)]
struct BITMAPINFO {
    bmiHeader: BITMAPINFOHEADER,
    bmiColors: [u32; 1],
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
    fn UpdateLayeredWindow(
        hwnd: HWND,
        hdcDst: HDC,
        pptDst: *const POINT,
        psize: *const SIZE,
        hdcSrc: HDC,
        pptSrc: *const POINT,
        crKey: u32,
        pblend: *const BLENDFUNCTION,
        dwFlags: u32,
    ) -> BOOL;
    fn ShowWindow(hwnd: HWND, nCmdShow: i32) -> BOOL;
    fn SetWindowPos(hwnd: HWND, insertAfter: HWND, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> BOOL;
    fn GetWindowLongA(hwnd: HWND, nIndex: i32) -> i32;
    fn GetForegroundWindow() -> HWND;
    fn GetWindowThreadProcessId(hwnd: HWND, lpdwProcessId: *mut u32) -> u32;
    fn GetClassNameA(hwnd: HWND, lpClassName: *mut u8, nMaxCount: i32) -> i32;
    fn GetWindowRect(hwnd: HWND, lpRect: *mut RECT) -> BOOL;
    fn IsWindowVisible(hwnd: HWND) -> BOOL;
    fn EnumWindows(lpEnumFunc: unsafe extern "system" fn(HWND, LPARAM) -> BOOL, lParam: LPARAM) -> BOOL;
    fn PeekMessageA(lpMsg: *mut MSG, hwnd: HWND, min: u32, max: u32, remove: u32) -> BOOL;
    fn TranslateMessage(lpMsg: *const MSG) -> BOOL;
    fn DispatchMessageA(lpMsg: *const MSG) -> LRESULT;
    fn GetDC(hwnd: HWND) -> HDC;
    fn ReleaseDC(hwnd: HWND, hdc: HDC) -> i32;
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
    fn CreateDIBSection(
        hdc: HDC,
        lpbmi: *const BITMAPINFO,
        usage: u32,
        ppvBits: *mut *mut c_void,
        hSection: *mut c_void,
        offset: u32,
    ) -> HBITMAP;
    fn SelectObject(hdc: HDC, h: HGDIOBJ) -> HGDIOBJ;
    fn DeleteObject(ho: HGDIOBJ) -> BOOL;
    fn GdiFlush() -> BOOL;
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
    fn GetLastError() -> u32;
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

struct EnumCtx {
    pid: u32,
    exclude: HWND,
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
    let fg = GetForegroundWindow();
    if !fg.is_null() && fg != exclude && !is_console_window(fg) {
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
    DrawTextW(hdc, wide.as_ptr(), wide.len() as i32, &mut rc, 0x0000_0020 | 0x0000_0004);
}

struct DibSurface {
    mem_dc: HDC,
    bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl DibSurface {
    unsafe fn new(screen_dc: HDC, w: i32, h: i32) -> Option<Self> {
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [0],
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(mem_dc);
            return None;
        }
        let old_bmp = SelectObject(mem_dc, bmp);
        Some(Self {
            mem_dc,
            bmp,
            old_bmp,
            bits: bits as *mut u32,
            w,
            h,
        })
    }

    unsafe fn destroy(self) {
        SelectObject(self.mem_dc, self.old_bmp);
        DeleteObject(self.bmp);
        DeleteDC(self.mem_dc);
    }
}

unsafe fn render_layered_hud(
    hwnd: HWND,
    screen_dc: HDC,
    surf: &DibSurface,
    x: i32,
    y: i32,
    shared: &OverlayShared,
    font: HFONT,
    logged_ulw_err: &mut bool,
) {
    let w = surf.w;
    let h = surf.h;
    let mem_dc = surf.mem_dc;

    // Preenche com sentinela magenta (0x00FF00FF)
    let key_brush = CreateSolidBrush(COLOR_KEY);
    let full = RECT { left: 0, top: 0, right: w, bottom: h };
    FillRect(mem_dc, &full, key_brush);
    DeleteObject(key_brush);

    if shared.visible {
        SetBkMode(mem_dc, TRANSPARENT_BK);
        let old_font = SelectObject(mem_dc, font);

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
        let remote_count = if connected {
            sixm_client::sixm_get_remote_players(remotes.as_mut_ptr(), 32) as usize
        } else {
            0
        };

        // 0. 3D Nametags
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

        // 1. Top-center Status & Anti-Cheat Pill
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
                rgb(240, 244, 255),
            )
        } else {
            (
                "SixM  |  Conectando ao servidor (Anti-Cheat Handshake)...".into(),
                rgb(0, 210, 255),
                rgb(200, 230, 255),
            )
        };

        let pill_w = 680.min(w - 32);
        let pill_x = ((w - pill_w) / 2).max(16);
        draw_panel(mem_dc, pill_x, 12, pill_x + pill_w, 42, rgb(14, 16, 26), pill_border);
        draw_text_line(mem_dc, &pill_text, pill_x + 14, 14, pill_x + pill_w - 10, 40, pill_color);

        // 2. Bottom-center Chat Feed + Input (`Y`)
        let recent_count = shared
            .chat_lines
            .iter()
            .filter(|l| shared.chat_open || l.at.elapsed() < Duration::from_secs(12))
            .count();

        if shared.chat_open || recent_count > 0 {
            let box_w = 540.min(w - 32);
            let box_x = ((w - box_w) / 2).max(16);
            let lines_h = (recent_count.min(8) as i32) * 22;
            let input_h = if shared.chat_open { 42 } else { 0 };
            let box_h = (lines_h + input_h + 22).max(56);
            let top = (h - box_h - 36).max(60);

            draw_panel(mem_dc, box_x, top, box_x + box_w, top + box_h, rgb(12, 14, 24), rgb(0, 200, 255));

            let mut cy = top + 8;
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
                draw_text_line(mem_dc, &msg, box_x + 12, cy, box_x + box_w - 12, cy + 20, rgb(235, 240, 250));
                cy += 22;
            }

            if shared.chat_open {
                let in_top = top + box_h - 38;
                draw_panel(mem_dc, box_x + 10, in_top, box_x + box_w - 10, in_top + 30, rgb(24, 28, 44), rgb(255, 64, 160));
                let prompt = format!("Chat > {}_", shared.chat_input);
                draw_text_line(mem_dc, &prompt, box_x + 18, in_top + 3, box_x + box_w - 18, in_top + 27, rgb(255, 255, 255));
            }
        }

        // 3. Center-top Player List (`F3`)
        if shared.tab_held && connected {
            let count = remote_count;
            let tbl_w = 560.min(w - 40);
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
    }

    GdiFlush();

    // Converte sentinela magenta -> alpha=0 e pixels desenhados -> alpha=255 (premultiplied ARGB)
    let total = (w as usize) * (h as usize);
    let slice = std::slice::from_raw_parts_mut(surf.bits, total);
    for px in slice.iter_mut() {
        let rgb24 = *px & 0x00FF_FFFF;
        if rgb24 == COLOR_KEY {
            *px = 0x0000_0000;
        } else {
            *px = rgb24 | 0xFF00_0000;
        }
    }

    let pt_dst = POINT { x, y };
    let sz = SIZE { cx: w, cy: h };
    let pt_src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER,
        BlendFlags: 0,
        SourceConstantAlpha: 235,
        AlphaFormat: AC_SRC_ALPHA,
    };

    let ok = UpdateLayeredWindow(
        hwnd,
        screen_dc,
        &pt_dst,
        &sz,
        mem_dc,
        &pt_src,
        0,
        &blend,
        ULW_ALPHA,
    );
    if ok == 0 && !*logged_ulw_err {
        *logged_ulw_err = true;
        hud_log(&format!("UpdateLayeredWindow falhou err={}", GetLastError()));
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

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wParam: WPARAM, lParam: LPARAM) -> LRESULT {
    match msg {
        WM_DESTROY => 0,
        _ => DefWindowProcA(hwnd, msg, wParam, lParam),
    }
}

pub fn spawn_overlay(shared: Arc<Mutex<OverlayShared>>, stop: &'static AtomicBool) {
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
            hud_log(&format!("CreateWindowExA falhou err={}", GetLastError()));
            return;
        }

        if let Ok(mut st) = shared.lock() {
            st.overlay_hwnd = hwnd as usize;
        }

        let screen_dc = GetDC(std::ptr::null_mut());
        let font = CreateFontA(
            16, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 3, 0, b"Segoe UI\0".as_ptr(), // NONANTIALIASED_QUALITY (3) p/ borda limpa
        );

        let mut surface: Option<DibSurface> = None;
        let mut shown = false;
        let mut last_rect = RECT::default();
        let mut last_active: Option<bool> = None;
        let mut prev_keys = [false; 256];
        let mut key_logs: u32 = 0;
        let mut logged_ulw_err = false;
        let mut tick_n: u32 = 0;

        while !stop.load(Ordering::Relaxed) {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageA(&mut msg, hwnd, 0, 0, PM_REMOVE) != 0 {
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
                    let mut fg_pid = 0u32;
                    if !fg.is_null() {
                        GetWindowThreadProcessId(fg, &mut fg_pid);
                    }
                    let active = fg == game || fg == hwnd || (fg_pid == GetCurrentProcessId() && !is_console_window(fg));

                    if last_active != Some(active) {
                        last_active = Some(active);
                        let gex = GetWindowLongA(game, GWL_EXSTYLE) as u32;
                        hud_log(&format!(
                            "active={} game=0x{:x} ({}x{} at {},{} ex=0x{:x}) fg=0x{:x} fg_pid={}",
                            active, game as usize, gw, gh, gr.left, gr.top, gex, fg as usize, fg_pid
                        ));
                    }

                    if let Ok(mut st) = shared.lock() {
                        st.game_hwnd = game as usize;
                        if !active {
                            st.tab_held = false;
                        }
                    }

                    if active {
                        let rect_changed = gr != last_rect;
                        if rect_changed {
                            last_rect = gr;
                            let gex = GetWindowLongA(game, GWL_EXSTYLE) as u32;
                            hud_log(&format!(
                                "Resize game=0x{:x} -> {}x{} at {},{} (ex=0x{:x})",
                                game as usize, gw, gh, gr.left, gr.top, gex
                            ));
                            if let Some(old) = surface.take() {
                                old.destroy();
                            }
                            surface = DibSurface::new(screen_dc, gw, gh);
                        }

                        if surface.is_none() {
                            surface = DibSurface::new(screen_dc, gw, gh);
                        }

                        let dirty = poll_keyboard_input(&shared, &mut prev_keys, &mut key_logs);
                        tick_n = tick_n.wrapping_add(1);

                        // Repinta a 20 Hz ou imediatamente em input/resize
                        if dirty || rect_changed || !shown || tick_n % 3 == 0 {
                            if let Some(ref surf) = surface {
                                if let Ok(st) = shared.lock() {
                                    render_layered_hud(
                                        hwnd,
                                        screen_dc,
                                        surf,
                                        gr.left,
                                        gr.top,
                                        &st,
                                        font,
                                        &mut logged_ulw_err,
                                    );
                                }
                            }
                        }

                        // Mantem Z-order TOPMOST sem thrashar o DWM (na criacao, resize ou a cada ~300ms)
                        if !shown || rect_changed || tick_n % 18 == 0 {
                            SetWindowPos(
                                hwnd,
                                HWND_TOPMOST,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                            );
                            if !shown {
                                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                                shown = true;
                            }
                        }
                    } else if shown {
                        ShowWindow(hwnd, SW_HIDE);
                        shown = false;
                    }
                }
            }

            std::thread::sleep(Duration::from_millis(16));
        }

        if let Some(old) = surface.take() {
            old.destroy();
        }
        DeleteObject(font);
        ReleaseDC(std::ptr::null_mut(), screen_dc);
        DestroyWindow(hwnd);
    });
}
