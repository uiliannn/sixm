//! SixM Cleanroom Fork-Agnostic Memory Bridge (M3 + M4)
//!
//! - Zero cheats:
//!   - Le posicao/heading/vida do jogador local e matriz da camera 3D (para nametags).
//!   - Aplica relogio autoritativo do servidor.
//!   - Sincroniza avatares remotos (peds do pool) com as coordenadas interpoladas dos outros jogadores.
//! - Seguro: valida todas as paginas via `VirtualQuery` antes de qualquer leitura/escrita.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::Instant;

use sixm_client::SixMRemotePlayer;
use sixm_protocol::{PlayerMotion, FLAG_DEAD, FLAG_IN_VEHICLE, FLAG_SPRINTING};

const MEM_COMMIT: u32 = 0x1000;
const PAGE_NOACCESS: u32 = 0x01;
const PAGE_GUARD: u32 = 0x100;
const PAGE_READWRITE: u32 = 0x04;
const PAGE_EXECUTE_READWRITE: u32 = 0x40;
const PREFERRED_TITLE_BASE: usize = 0x1_4000_0000;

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

pub fn unpack_sector_pos(raw: [u32; 4]) -> [f32; 3] {
    let lx = f32::from_bits(raw[0]);
    let ly = f32::from_bits(raw[1]);
    let z = f32::from_bits(raw[2]);
    let sec_x = (raw[3] & 0xFFFF) as u16 as i16;
    let sec_y = ((raw[3] >> 16) & 0xFFFF) as u16 as i16;
    [
        f32::from(sec_x) * 32.0 + lx,
        f32::from(sec_y) * 32.0 + ly,
        z,
    ]
}

pub fn pack_sector_pos(world: [f32; 3]) -> [u32; 4] {
    let sec_x = (world[0] / 32.0).floor().clamp(-32000.0, 32000.0) as i16;
    let sec_y = (world[1] / 32.0).floor().clamp(-32000.0, 32000.0) as i16;
    let lx = world[0] - f32::from(sec_x) * 32.0;
    let ly = world[1] - f32::from(sec_y) * 32.0;
    let packed_sec = u32::from(sec_x as u16) | (u32::from(sec_y as u16) << 16);
    [lx.to_bits(), ly.to_bits(), world[2].to_bits(), packed_sec]
}

#[derive(Debug, Clone, Copy)]
pub struct CameraFrame {
    pub right: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub pos: [f32; 3],
    pub vfov_deg: f32,
}

impl CameraFrame {
    /// Projeta uma coordenada 3D do mundo para pixels 2D `(sx, sy, dist_m)` na tela.
    /// Retorna `None` se o ponto estiver atras da camera ou fora do frustum.
    pub fn project_world_to_screen(
        &self,
        world: [f32; 3],
        screen_w: f32,
        screen_h: f32,
    ) -> Option<(f32, f32, f32)> {
        if screen_w <= 1.0 || screen_h <= 1.0 {
            return None;
        }
        let dx = world[0] - self.pos[0];
        let dy = world[1] - self.pos[1];
        let dz = world[2] - self.pos[2];

        let depth = dx * self.forward[0] + dy * self.forward[1] + dz * self.forward[2];
        if depth <= 0.25 {
            return None;
        }

        let rx = dx * self.right[0] + dy * self.right[1] + dz * self.right[2];
        let uy = dx * self.up[0] + dy * self.up[1] + dz * self.up[2];

        let vfov = self.vfov_deg.clamp(20.0, 130.0).to_radians();
        let tan_half_v = (vfov * 0.5).tan();
        if tan_half_v <= 0.001 {
            return None;
        }
        let aspect = screen_w / screen_h;
        let tan_half_h = tan_half_v * aspect;

        let ndc_x = rx / (depth * tan_half_h);
        let ndc_y = uy / (depth * tan_half_v);

        if ndc_x.abs() > 1.25 || ndc_y.abs() > 1.25 {
            return None;
        }

        let sx = (ndc_x + 1.0) * 0.5 * screen_w;
        let sy = (1.0 - ndc_y) * 0.5 * screen_h;
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        Some((sx, sy, dist))
    }
}

#[derive(Debug, Clone, Default)]
pub struct RvaProfile {
    pub local_player_ped: usize,
    pub current_vehicle: usize,
    pub ped_right_vec: usize,
    pub ped_forward_vec: usize,
    pub ped_up_vec: usize,
    pub ped_pos_packed: usize,
    pub entity_ph_inst: usize,
    pub ped_entity_id: usize,
    pub entity_model_info_off: usize,
    pub model_info_hash64_off: usize,
    pub health_comp_cur_off: usize,
    pub clock_datetime: usize,
    pub clock_hour: usize,
    pub clock_minute: usize,
    pub cam_mat_base: usize,
    pub cam_fov_deg: usize,
    pub ped_pool: usize,
    pub pool_storage: usize,
    pub pool_elem_size: usize,
    pub pool_max_count: usize,
    pub pool_flags: usize,
    pub main_tick_callsite: usize,
    pub main_tick_orig_target: usize,
    pub fn_get_model_id_from_hash64: usize,
    pub fn_request_model_by_id: usize,
    pub fn_has_model_loaded: usize,
    pub fn_ped_params_ctor: usize,
    pub fn_create_ped_direct: usize,
    pub fn_add_ped_to_world: usize,
    pub fn_ped_teleport: usize,
    pub fn_set_ped_random_variation: usize,
    pub fn_pick_random_metaped_outfit: usize,
    pub fn_stream_and_apply_metaped_outfit: usize,
    pub fn_set_entity_velocity: usize,
    pub fn_destroy_entity: usize,
}

impl RvaProfile {
    pub fn is_active(&self) -> bool {
        self.local_player_ped != 0 && self.ped_pos_packed != 0
    }

    pub fn has_camera(&self) -> bool {
        self.cam_mat_base != 0
    }

    pub fn has_ped_pool(&self) -> bool {
        self.ped_pool != 0 && self.pool_elem_size != 0 && self.pool_max_count != 0 && self.pool_flags != 0
    }

    pub fn has_spawner(&self) -> bool {
        self.main_tick_callsite != 0
            && self.main_tick_orig_target != 0
            && self.fn_get_model_id_from_hash64 != 0
            && self.fn_request_model_by_id != 0
            && self.fn_has_model_loaded != 0
            && self.fn_ped_params_ctor != 0
            && self.fn_create_ped_direct != 0
            && self.fn_add_ped_to_world != 0
            && self.fn_ped_teleport != 0
    }

    pub fn load_from_json(raw: &str) -> Self {
        Self {
            local_player_ped: parse_hex_field(raw, "local_player_ped"),
            current_vehicle: parse_hex_field(raw, "current_vehicle"),
            ped_right_vec: parse_hex_field(raw, "ped_right_vec"),
            ped_forward_vec: parse_hex_field(raw, "ped_forward_vec"),
            ped_up_vec: parse_hex_field(raw, "ped_up_vec"),
            ped_pos_packed: parse_hex_field(raw, "ped_pos_packed"),
            entity_ph_inst: parse_hex_field(raw, "entity_ph_inst"),
            ped_entity_id: parse_hex_field(raw, "ped_entity_id"),
            entity_model_info_off: parse_hex_field(raw, "entity_model_info_off"),
            model_info_hash64_off: parse_hex_field(raw, "model_info_hash64_off"),
            health_comp_cur_off: parse_hex_field(raw, "health_comp_cur_off"),
            clock_datetime: parse_hex_field(raw, "clock_datetime"),
            clock_hour: parse_hex_field(raw, "clock_hour"),
            clock_minute: parse_hex_field(raw, "clock_minute"),
            cam_mat_base: parse_hex_field(raw, "cam_mat_base"),
            cam_fov_deg: parse_hex_field(raw, "cam_fov_deg"),
            ped_pool: parse_hex_field(raw, "ped_pool"),
            pool_storage: parse_hex_field(raw, "pool_storage"),
            pool_elem_size: parse_hex_field(raw, "pool_elem_size"),
            pool_max_count: parse_hex_field(raw, "pool_max_count"),
            pool_flags: parse_hex_field(raw, "pool_flags"),
            main_tick_callsite: parse_hex_field(raw, "main_tick_callsite"),
            main_tick_orig_target: parse_hex_field(raw, "main_tick_orig_target"),
            fn_get_model_id_from_hash64: parse_hex_field(raw, "get_model_id_from_hash64"),
            fn_request_model_by_id: parse_hex_field(raw, "request_model_by_id"),
            fn_has_model_loaded: parse_hex_field(raw, "has_model_loaded"),
            fn_ped_params_ctor: parse_hex_field(raw, "ped_params_ctor"),
            fn_create_ped_direct: parse_hex_field(raw, "create_ped_direct"),
            fn_add_ped_to_world: parse_hex_field(raw, "add_ped_to_world"),
            fn_ped_teleport: parse_hex_field(raw, "ped_teleport"),
            fn_set_ped_random_variation: parse_hex_field(raw, "set_ped_random_variation"),
            fn_pick_random_metaped_outfit: parse_hex_field(raw, "pick_random_metaped_outfit"),
            fn_stream_and_apply_metaped_outfit: parse_hex_field(raw, "stream_and_apply_metaped_outfit"),
            fn_set_entity_velocity: parse_hex_field(raw, "set_entity_velocity"),
            fn_destroy_entity: parse_hex_field(raw, "destroy_entity"),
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

unsafe fn write_val<T: Copy>(addr: usize, val: T) -> bool {
    if !is_writable(addr, std::mem::size_of::<T>()) {
        return false;
    }
    std::ptr::write_unaligned(addr as *mut T, val);
    true
}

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
    if looks_like_title_base(PREFERRED_TITLE_BASE, probe_rva) {
        return PREFERRED_TITLE_BASE;
    }
    let main_mod = unsafe { GetModuleHandleA(std::ptr::null()) as usize };
    if looks_like_title_base(main_mod, probe_rva) {
        return main_mod;
    }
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
    last_local_ped: usize,
    last_pos: Option<[f32; 3]>,
    last_sample: Instant,
    remote_avatars: HashMap<u32, usize>,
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
            last_local_ped: 0,
            last_pos: None,
            last_sample: Instant::now(),
            remote_avatars: HashMap::new(),
        }
    }

    pub fn profile_path(&self) -> Option<&Path> {
        self.loaded_from.as_deref()
    }

    pub fn title_base(&mut self) -> usize {
        self.ensure_base();
        self.title_base
    }

    fn ensure_base(&mut self) -> bool {
        if self.title_base != 0 {
            return true;
        }
        if self.profile.is_active() {
            self.title_base = detect_title_image_base(self.profile.local_player_ped);
        }
        self.title_base != 0
    }

    /// Le a posicao, heading, velocidade estimada e vida do jogador local.
    pub fn read_local_motion(&mut self) -> Option<PlayerMotion> {
        if !self.profile.is_active() || !self.ensure_base() {
            return None;
        }

        unsafe {
            let ped_ptr_addr = self.title_base.checked_add(self.profile.local_player_ped)?;
            let ped_ptr = read_val::<usize>(ped_ptr_addr)?;
            if ped_ptr < 0x10000 {
                return None;
            }
            self.last_local_ped = ped_ptr;

            let pos_addr = ped_ptr.checked_add(self.profile.ped_pos_packed)?;
            let raw_pos = read_val::<[u32; 4]>(pos_addr)?;
            let pos = unpack_sector_pos(raw_pos);
            if !(pos[0].is_finite() && pos[1].is_finite() && pos[2].is_finite()
                && pos[0].abs() < 100_000.0 && pos[1].abs() < 100_000.0)
            {
                return None;
            }

            let heading = if self.profile.ped_forward_vec != 0 {
                ped_ptr
                    .checked_add(self.profile.ped_forward_vec)
                    .and_then(|a| read_val::<[f32; 2]>(a))
                    .filter(|v| v[0].is_finite() && v[1].is_finite())
                    .map(|v| (-v[0]).atan2(v[1]))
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

            let ped_model_hash = self.read_entity_model_hash(ped_ptr);

            // Detecta se o jogador local esta dirigindo, correndo ou morto (M6 + M8)
            let (mut flags, veh_model_hash) = if self.profile.current_vehicle != 0 {
                let veh_ptr = self
                    .title_base
                    .checked_add(self.profile.current_vehicle)
                    .and_then(|a| read_val::<usize>(a))
                    .unwrap_or(0);
                if veh_ptr > 0x10000 {
                    (FLAG_IN_VEHICLE, self.read_entity_model_hash(veh_ptr))
                } else {
                    (0u16, 0u64)
                }
            } else {
                (0u16, 0u64)
            };
            if (flags & FLAG_IN_VEHICLE) == 0 && vx.hypot(vy) > 4.5 {
                flags |= FLAG_SPRINTING;
            }
            if health == 0 {
                flags |= FLAG_DEAD;
            }

            Some(PlayerMotion {
                x: pos[0],
                y: pos[1],
                z: pos[2],
                heading,
                vx,
                vy,
                vz,
                health,
                flags,
                model_hash: ped_model_hash,
                veh_model_hash,
            })
        }
    }

    unsafe fn read_entity_model_hash(&self, ent: usize) -> u64 {
        if ent < 0x10000
            || self.profile.entity_model_info_off == 0
            || self.profile.model_info_hash64_off == 0
        {
            return 0;
        }
        let Some(mi_addr) = ent.checked_add(self.profile.entity_model_info_off) else {
            return 0;
        };
        let Some(mi) = read_val::<usize>(mi_addr) else {
            return 0;
        };
        if mi < 0x10000 {
            return 0;
        }
        mi.checked_add(self.profile.model_info_hash64_off)
            .and_then(|a| read_val::<u64>(a))
            .unwrap_or(0)
    }

    /// Le a matriz 3D da camera ativa para projetar nametags 3D na tela.
    pub fn read_camera(&mut self) -> Option<CameraFrame> {
        if !self.profile.has_camera() || !self.ensure_base() {
            return None;
        }
        unsafe {
            let base = self.title_base.checked_add(self.profile.cam_mat_base)?;
            let r = read_val::<[f32; 3]>(base)?;
            let f = read_val::<[f32; 3]>(base + 0x10)?;
            let u = read_val::<[f32; 3]>(base + 0x20)?;
            let p = read_val::<[f32; 3]>(base + 0x30)?;
            if !(r[0].is_finite() && f[0].is_finite() && u[0].is_finite() && p[0].is_finite()) {
                return None;
            }
            let vfov_deg = if self.profile.cam_fov_deg != 0 {
                self.title_base
                    .checked_add(self.profile.cam_fov_deg)
                    .and_then(|a| read_val::<f32>(a))
                    .filter(|v| v.is_finite() && *v >= 20.0 && *v <= 130.0)
                    .unwrap_or(55.0)
            } else {
                55.0
            };
            Some(CameraFrame {
                right: r,
                forward: f,
                up: u,
                pos: p,
                vfov_deg,
            })
        }
    }

    /// Aplica relogio autoritativo do servidor (i32) se RVAs de clock estiverem configurados.
    pub fn apply_world_clock(&self, hour: u8, minute: u8) {
        if self.title_base == 0 || self.profile.clock_datetime == 0 {
            return;
        }
        unsafe {
            if let Some(base) = self.title_base.checked_add(self.profile.clock_datetime) {
                if self.profile.clock_hour != 0 {
                    if let Some(a) = base.checked_add(self.profile.clock_hour) {
                        let _ = write_val::<i32>(a, (hour % 24) as i32);
                    }
                }
                if self.profile.clock_minute != 0 {
                    if let Some(a) = base.checked_add(self.profile.clock_minute) {
                        let _ = write_val::<i32>(a, (minute % 60) as i32);
                    }
                }
            }
        }
    }

    /// M4: Vincula um ped ativo do pool (nao-local) a cada jogador remoto e atualiza sua matriz
    /// de posicao/rotacao em tempo real. Retorna quantos avatares remotos estao sincronizados.
    pub fn sync_remote_avatars(&mut self, remotes: &[SixMRemotePlayer]) -> usize {
        if remotes.is_empty() || !self.profile.has_ped_pool() || !self.ensure_base() {
            self.remote_avatars.clear();
            return 0;
        }

        let active_ids: HashSet<u32> = remotes.iter().map(|r| r.player_id).collect();
        self.remote_avatars.retain(|id, _| active_ids.contains(id));

        let Some(pool_peds) = self.enumerate_pool_peds() else {
            return 0;
        };
        let pool_set: HashSet<usize> = pool_peds.iter().copied().collect();
        self.remote_avatars
            .retain(|_, ped| *ped != self.last_local_ped && pool_set.contains(ped));

        let mut used: HashSet<usize> = self.remote_avatars.values().copied().collect();
        used.insert(self.last_local_ped);

        let mut synced = 0usize;
        for rp in remotes {
            if !(rp.x.is_finite() && rp.y.is_finite() && rp.z.is_finite()) {
                continue;
            }
            if rp.x == 0.0 && rp.y == 0.0 && rp.z == 0.0 {
                continue;
            }

            let ped_ptr = match self.remote_avatars.get(&rp.player_id).copied() {
                Some(p) => p,
                None => {
                    let Some(&free_ped) = pool_peds.iter().find(|p| !used.contains(p)) else {
                        continue;
                    };
                    used.insert(free_ped);
                    self.remote_avatars.insert(rp.player_id, free_ped);
                    free_ped
                }
            };

            unsafe {
                let s = rp.heading.sin();
                let c = rp.heading.cos();
                // Matriz ortonormal Z-up consistente com heading = atan2(-fwd.x, fwd.y)
                let right = [c, s, 0.0f32];
                let forward = [-s, c, 0.0f32];
                let up = [0.0f32, 0.0, 1.0];

                let packed = pack_sector_pos([rp.x, rp.y, rp.z]);
                let ok_pos = ped_ptr
                    .checked_add(self.profile.ped_pos_packed)
                    .map(|a| write_val(a, packed))
                    .unwrap_or(false);

                if ok_pos {
                    if self.profile.ped_right_vec != 0 {
                        if let Some(a) = ped_ptr.checked_add(self.profile.ped_right_vec) {
                            let _ = write_val(a, right);
                        }
                    }
                    if self.profile.ped_forward_vec != 0 {
                        if let Some(a) = ped_ptr.checked_add(self.profile.ped_forward_vec) {
                            let _ = write_val(a, forward);
                        }
                    }
                    if self.profile.ped_up_vec != 0 {
                        if let Some(a) = ped_ptr.checked_add(self.profile.ped_up_vec) {
                            let _ = write_val(a, up);
                        }
                    }
                    synced += 1;
                }
            }
        }
        synced
    }

    fn enumerate_pool_peds(&self) -> Option<Vec<usize>> {
        unsafe {
            let pool_ptr_addr = self.title_base.checked_add(self.profile.ped_pool)?;
            let pool_ptr = read_val::<usize>(pool_ptr_addr)?;
            if pool_ptr < 0x10000 {
                return None;
            }
            let storage = read_val::<usize>(pool_ptr.checked_add(self.profile.pool_storage)?)?;
            let elem_size = read_val::<u32>(pool_ptr.checked_add(self.profile.pool_elem_size)?)? as usize;
            let max_count = read_val::<u32>(pool_ptr.checked_add(self.profile.pool_max_count)?)? as usize;
            let flags_ptr = read_val::<usize>(pool_ptr.checked_add(self.profile.pool_flags)?)?;

            if storage < 0x10000 || flags_ptr < 0x10000 || elem_size < 0x80 || elem_size > 0x4000 {
                return None;
            }
            let cap = max_count.min(256);
            let mut candidates: Vec<(f32, usize)> = Vec::with_capacity(32);
            let ref_pos = self.last_pos.unwrap_or([0.0; 3]);
            for i in 0..cap {
                let Some(flag) = read_val::<u8>(flags_ptr.checked_add(i)?) else { break; };
                if (flag & 0x80) == 0 {
                    let ped = storage.checked_add(i.checked_mul(elem_size)?)?;
                    if ped != self.last_local_ped && is_writable(ped + self.profile.ped_pos_packed, 16) {
                        let d2 = read_val::<[u32; 4]>(ped + self.profile.ped_pos_packed)
                            .map(unpack_sector_pos)
                            .filter(|p| p[0].is_finite() && p[1].is_finite() && p[2].is_finite())
                            .map(|p| {
                                let dx = p[0] - ref_pos[0];
                                let dy = p[1] - ref_pos[1];
                                let dz = p[2] - ref_pos[2];
                                dx * dx + dy * dy + dz * dz
                            })
                            .unwrap_or(1e12);
                        candidates.push((d2, ped));
                    }
                }
            }
            // Prioriza peds ja renderizados/proximos do jogador local
            candidates.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            Some(candidates.into_iter().map(|(_, ped)| ped).collect())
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
                "local_player_ped": "0xab56e38",
                "clock_datetime": "0xab5cdc0",
                "cam_mat_base": "0xa02cf40",
                "cam_fov_deg": "0xa02cf90",
                "ped_pool": "0xabb6918"
            },
            "offsets": {
                "ped_right_vec": "0x40",
                "ped_forward_vec": "0x50",
                "ped_up_vec": "0x60",
                "ped_pos_packed": "0x70",
                "clock_hour": "0x10",
                "clock_minute": "0x14",
                "pool_storage": "0x00",
                "pool_elem_size": "0x08",
                "pool_max_count": "0x0c",
                "pool_flags": "0x28"
            }
        }"#;
        let p = RvaProfile::load_from_json(sample);
        assert!(p.is_active());
        assert!(p.has_camera());
        assert!(p.has_ped_pool());
        assert_eq!(p.cam_mat_base, 0xa02cf40);
        assert_eq!(p.ped_pool, 0xabb6918);
        assert!(!is_readable(0, 4));
    }

    #[test]
    fn camera_world_to_screen_projection() {
        let cam = CameraFrame {
            right: [1.0, 0.0, 0.0],
            forward: [0.0, 1.0, 0.0],
            up: [0.0, 0.0, 1.0],
            pos: [0.0, 0.0, 10.0],
            vfov_deg: 60.0,
        };
        // Ponto exatamente a frente da camera (10m) deve projetar no centro (960, 540)
        let (sx, sy, dist) = cam
            .project_world_to_screen([0.0, 10.0, 10.0], 1920.0, 1080.0)
            .expect("center point should project");
        assert!((sx - 960.0).abs() < 0.5);
        assert!((sy - 540.0).abs() < 0.5);
        assert!((dist - 10.0).abs() < 0.01);

        // Ponto a direita deve projetar com sx > 960
        let (rx, _, _) = cam
            .project_world_to_screen([3.0, 10.0, 10.0], 1920.0, 1080.0)
            .expect("right point should project");
        assert!(rx > 960.0);

        // Ponto atras da camera deve retornar None
        assert!(cam.project_world_to_screen([0.0, -5.0, 10.0], 1920.0, 1080.0).is_none());
    }

    #[test]
    fn sector_pos_roundtrip() {
        for sample in [
            [0.0, 0.0, 0.0],
            [1542.75, -2310.25, 18.5],
            [-64.0, 31.99, -5.0],
        ] {
            let packed = pack_sector_pos(sample);
            let unpacked = unpack_sector_pos(packed);
            assert!((unpacked[0] - sample[0]).abs() < 0.001);
            assert!((unpacked[1] - sample[1]).abs() < 0.001);
            assert!((unpacked[2] - sample[2]).abs() < 0.001);
        }
    }
}
