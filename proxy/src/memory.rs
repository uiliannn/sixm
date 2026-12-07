//! SixM Cleanroom Fork-Agnostic Memory Bridge (Read-Only Player State + World Clock Sync)
//!
//! - Zero cheats: le apenas posicao/heading/vida do jogador local para enviar ao servidor,
//!   e aplica relogio/clima autoritativos do servidor quando os RVAs estiverem configurados.
//! - Seguro: valida todas as paginas via `VirtualQuery` antes de ler/escrever, evitando crash.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::Instant;

use sixm_protocol::PlayerMotion;

const MEM_COMMIT: u32 = 0x1000;
const PAGE_NOACCESS: u32 = 0x01;
const PAGE_GUARD: u32 = 0x100;
const PAGE_READWRITE: u32 = 0x04;
const PAGE_EXECUTE_READWRITE: u32 = 0x40;

#[repr(C)]
struct MEMORY_BASIC_INFORMATION {
    BaseAddress: *mut c_void,
    AllocationBase: *mut c_void,
    AllocationProtect: u32,
    PartitionId: u16,
    _pad: u16,
    RegionSize: usize,
    State: u32,
    Protect: u32,
    Type: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleA(lpModuleName: *const u8) -> *mut c_void;
    fn VirtualQuery(
        lpAddress: *const c_void,
        lpBuffer: *mut MEMORY_BASIC_INFORMATION,
        dwLength: usize,
    ) -> usize;
}

#[derive(Debug, Clone, Default)]
pub struct RvaProfile {
    pub local_player_ped: usize,
    pub ped_pos_packed: usize,
    pub ped_forward_vec: usize,
    pub health_comp_cur_off: usize,
    pub clock_datetime: usize,
    pub clock_hour: usize,
    pub clock_minute: usize,
}

impl RvaProfile {
    pub fn is_active(&self) -> bool {
        self.local_player_ped != 0 && self.ped_pos_packed != 0
    }

    pub fn load_from_json(raw: &str) -> Self {
        Self {
            local_player_ped: parse_hex_field(raw, "local_player_ped"),
            ped_pos_packed: parse_hex_field(raw, "ped_pos_packed"),
            ped_forward_vec: parse_hex_field(raw, "ped_forward_vec"),
            health_comp_cur_off: parse_hex_field(raw, "health_comp_cur_off"),
            clock_datetime: parse_hex_field(raw, "clock_datetime"),
            clock_hour: parse_hex_field(raw, "clock_hour"),
            clock_minute: parse_hex_field(raw, "clock_minute"),
        }
    }

    pub fn discover_and_load() -> (Self, Option<PathBuf>) {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(p) = std::env::var("SIXM_RVAS") {
            candidates.push(PathBuf::from(p));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("sixm-rvas.json"));
                candidates.push(dir.join("rvas.json"));
            }
        }
        for path in candidates {
            if path.exists() {
                if let Ok(raw) = std::fs::read_to_string(&path) {
                    let prof = Self::load_from_json(&raw);
                    return (prof, Some(path));
                }
            }
        }
        (Self::default(), None)
    }
}

fn parse_hex_field(json: &str, key: &str) -> usize {
    let needle = format!("\"{}\"", key);
    let Some(idx) = json.find(&needle) else { return 0; };
    let rest = &json[idx + needle.len()..];
    let Some(colon) = rest.find(':') else { return 0; };
    let after = rest[colon + 1..].trim_start();
    let token = if let Some(stripped) = after.strip_prefix('"') {
        stripped.split('"').next().unwrap_or("")
    } else {
        after
            .split(|c: char| c == ',' || c == '}' || c.is_whitespace())
            .next()
            .unwrap_or("")
    };
    let clean = token.trim();
    if let Some(hex) = clean.strip_prefix("0x").or_else(|| clean.strip_prefix("0X")) {
        usize::from_str_radix(hex, 16).unwrap_or(0)
    } else {
        clean.parse::<usize>().unwrap_or(0)
    }
}

pub fn is_readable(addr: usize, len: usize) -> bool {
    if addr < 0x10000 || len == 0 {
        return false;
    }
    unsafe {
        let mut mbi: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
        let ret = VirtualQuery(
            addr as *const c_void,
            &mut mbi,
            std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
        );
        if ret == 0 || mbi.State != MEM_COMMIT {
            return false;
        }
        if (mbi.Protect & (PAGE_NOACCESS | PAGE_GUARD)) != 0 {
            return false;
        }
        let region_end = (mbi.BaseAddress as usize).saturating_add(mbi.RegionSize);
        addr.saturating_add(len) <= region_end
    }
}

fn is_writable(addr: usize, len: usize) -> bool {
    if !is_readable(addr, len) {
        return false;
    }
    unsafe {
        let mut mbi: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
        let ret = VirtualQuery(
            addr as *const c_void,
            &mut mbi,
            std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
        );
        if ret == 0 {
            return false;
        }
        (mbi.Protect & (PAGE_READWRITE | PAGE_EXECUTE_READWRITE)) != 0
    }
}

unsafe fn read_val<T: Copy>(addr: usize) -> Option<T> {
    if !is_readable(addr, std::mem::size_of::<T>()) {
        return None;
    }
    Some(std::ptr::read_unaligned(addr as *const T))
}

unsafe fn write_u8_safe(addr: usize, val: u8) -> bool {
    if !is_writable(addr, 1) {
        return false;
    }
    std::ptr::write_unaligned(addr as *mut u8, val);
    true
}

const PREFERRED_TITLE_BASE: usize = 0x1_4000_0000;

fn looks_like_title_base(base: usize, probe_rva: usize) -> bool {
    if !is_readable(base, 2) {
        return false;
    }
    let mz = unsafe { std::ptr::read_unaligned(base as *const [u8; 2]) };
    if mz != *b"MZ" {
        return false;
    }
    if probe_rva != 0 {
        if let Some(addr) = base.checked_add(probe_rva) {
            return is_readable(addr, 8);
        }
        return false;
    }
    true
}

fn detect_title_image_base(probe_rva: usize) -> usize {
    // 1. O(1) fast probe no endereco padrao 0x140000000 (usado por VTBR, CNF, larp, larp-amd)
    if looks_like_title_base(PREFERRED_TITLE_BASE, probe_rva) {
        return PREFERRED_TITLE_BASE;
    }
    // 2. Fallback: imagem do modulo principal (executaveis nativos)
    let main_mod = unsafe { GetModuleHandleA(std::ptr::null()) as usize };
    if looks_like_title_base(main_mod, probe_rva) {
        return main_mod;
    }
    // 3. Fallback VAD scan via VirtualQuery para forks que realocam o title image
    let mut addr: usize = 0x0001_0000;
    let max_addr: usize = 0x0000_7FFF_0000_0000;
    let mut steps = 0usize;
    while addr < max_addr && steps < 4096 {
        steps += 1;
        unsafe {
            let mut mbi: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
            let ret = VirtualQuery(
                addr as *const c_void,
                &mut mbi,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            );
            if ret == 0 || mbi.RegionSize == 0 {
                break;
            }
            if mbi.State == MEM_COMMIT && (mbi.Protect & (PAGE_NOACCESS | PAGE_GUARD)) == 0 {
                let base = mbi.BaseAddress as usize;
                if base != main_mod && looks_like_title_base(base, probe_rva) {
                    return base;
                }
            }
            addr = (mbi.BaseAddress as usize).saturating_add(mbi.RegionSize);
        }
    }
    0
}

pub struct GameBridge {
    title_base: usize,
    pub profile: RvaProfile,
    pub loaded_from: Option<PathBuf>,
    last_pos: Option<[f32; 3]>,
    last_sample: Instant,
}

impl GameBridge {
    pub fn new() -> Self {
        let (profile, loaded_from) = RvaProfile::discover_and_load();
        let title_base = if profile.is_active() {
            detect_title_image_base(profile.local_player_ped)
        } else {
            0
        };
        Self {
            title_base,
            profile,
            loaded_from,
            last_pos: None,
            last_sample: Instant::now(),
        }
    }

    pub fn title_base(&self) -> usize {
        self.title_base
    }

    pub fn profile_path(&self) -> Option<&Path> {
        self.loaded_from.as_deref()
    }

    /// Le a posicao, heading, velocidade estimada e vida do jogador local.
    pub fn read_local_motion(&mut self) -> Option<PlayerMotion> {
        if !self.profile.is_active() {
            return None;
        }
        if self.title_base == 0 {
            self.title_base = detect_title_image_base(self.profile.local_player_ped);
            if self.title_base == 0 {
                return None;
            }
        }

        unsafe {
            let ped_ptr_addr = self.title_base.checked_add(self.profile.local_player_ped)?;
            let ped_ptr = read_val::<usize>(ped_ptr_addr)?;
            if ped_ptr < 0x10000 {
                return None;
            }

            let pos_addr = ped_ptr.checked_add(self.profile.ped_pos_packed)?;
            let pos = read_val::<[f32; 3]>(pos_addr)?;
            if !(pos[0].is_finite() && pos[1].is_finite() && pos[2].is_finite()) {
                return None;
            }

            let heading = if self.profile.ped_forward_vec != 0 {
                ped_ptr
                    .checked_add(self.profile.ped_forward_vec)
                    .and_then(|a| read_val::<[f32; 2]>(a))
                    .filter(|v| v[0].is_finite() && v[1].is_finite())
                    .map(|v| v[1].atan2(v[0]))
                    .unwrap_or(0.0)
            } else {
                0.0
            };

            let health = if self.profile.health_comp_cur_off != 0 {
                ped_ptr
                    .checked_add(self.profile.health_comp_cur_off)
                    .and_then(|a| read_val::<f32>(a))
                    .filter(|h| h.is_finite() && *h >= 0.0 && *h <= 200.0)
                    .map(|h| h.round() as u16)
                    .unwrap_or(100)
            } else {
                100
            };

            let now = Instant::now();
            let dt = now.duration_since(self.last_sample).as_secs_f32().max(0.02);
            let (vx, vy, vz) = if let Some(prev) = self.last_pos {
                (
                    ((pos[0] - prev[0]) / dt).clamp(-120.0, 120.0),
                    ((pos[1] - prev[1]) / dt).clamp(-120.0, 120.0),
                    ((pos[2] - prev[2]) / dt).clamp(-120.0, 120.0),
                )
            } else {
                (0.0, 0.0, 0.0)
            };
            self.last_pos = Some(pos);
            self.last_sample = now;

            Some(PlayerMotion {
                x: pos[0],
                y: pos[1],
                z: pos[2],
                heading,
                vx,
                vy,
                vz,
                health,
                flags: 1,
            })
        }
    }

    /// Aplica relogio autoritativo do servidor (se RVAs de clock estiverem configurados).
    pub fn apply_world_clock(&self, hour: u8, minute: u8) {
        if self.title_base == 0 || self.profile.clock_datetime == 0 {
            return;
        }
        unsafe {
            if let Some(base) = self.title_base.checked_add(self.profile.clock_datetime) {
                if self.profile.clock_hour != 0 {
                    if let Some(a) = base.checked_add(self.profile.clock_hour) {
                        let _ = write_u8_safe(a, hour % 24);
                    }
                }
                if self.profile.clock_minute != 0 {
                    if let Some(a) = base.checked_add(self.profile.clock_minute) {
                        let _ = write_u8_safe(a, minute % 60);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_rva_profile_json() {
        let sample = r#"{
            "globals": {
                "local_player_ped": "0x1234560",
                "clock_datetime": "0x2000100"
            },
            "offsets": {
                "ped_pos_packed": "0x90",
                "ped_forward_vec": "0x70",
                "health_comp_cur_off": "0x280",
                "clock_hour": "0x10",
                "clock_minute": "0x14"
            }
        }"#;
        let p = RvaProfile::load_from_json(sample);
        assert!(p.is_active());
        assert_eq!(p.local_player_ped, 0x1234560);
        assert_eq!(p.ped_pos_packed, 0x90);
        assert_eq!(p.ped_forward_vec, 0x70);
        assert_eq!(p.health_comp_cur_off, 0x280);
        assert_eq!(p.clock_datetime, 0x2000100);
        assert_eq!(p.clock_hour, 0x10);
        assert_eq!(p.clock_minute, 0x14);
        assert!(!is_readable(0, 4));
        assert!(!is_readable(0x100, 4));
    }
}
