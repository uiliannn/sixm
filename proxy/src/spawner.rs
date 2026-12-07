//! SixM M5 Main-Thread Remote Ped Spawner & Mover (Zero Cheats)
//!
//! - Instala um hook limpo e auto-validado em `main_tick_callsite` (5-byte `E8 rel32`).
//! - Na main simulation thread da engine RAGE:
//!   1. Faz stream do `model_hash` de cada jogador remoto (`request_model_by_id` + `has_model_loaded`).
//!   2. Spawna o ped real (`ped_params_ctor` + `create_ped_direct` + `add_ped_to_world`).
//!   3. Move o ped suavemente via `CPed::TeleportInner` (sem snap-back de fisica/portais).
//! - Nunca mexe no jogador local (zero godmode, zero armas, zero dinheiro, zero trapaça).

#![allow(non_snake_case)]

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use sixm_client::SixMRemotePlayer;
use sixm_protocol::FLAG_IN_VEHICLE;

use crate::memory::{is_readable, unpack_sector_pos, RvaProfile};

const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_RELEASE: u32 = 0x8000;
const PAGE_EXECUTE_READWRITE: u32 = 0x40;

const DEFAULT_REMOTE_MODEL_HASH: u64 = 0x9546_0bfd_b390_7738; // cs_mandy fallback

#[repr(C, align(16))]
struct Vec4A([f32; 4]);

#[repr(C, align(16))]
struct Mat44([f32; 16]);

#[repr(C, align(16))]
#[derive(Default)]
struct AlignedZero32([u8; 32]);

#[repr(C)]
#[derive(Default)]
struct MetaPedOutfitHandle {
    model_id: u32,
    outfit_hash: u32,
    flags: u32,
}

#[repr(C, align(16))]
struct PedCreationParams {
    raw: [u8; 0x180],
}

impl Default for PedCreationParams {
    fn default() -> Self {
        Self { raw: [0u8; 0x180] }
    }
}

#[link(name = "kernel32")]
extern "system" {
    fn VirtualAlloc(lpAddress: *mut c_void, dwSize: usize, flAllocationType: u32, flProtect: u32) -> *mut c_void;
    fn VirtualFree(lpAddress: *mut c_void, dwSize: usize, dwFreeType: u32) -> i32;
    fn VirtualProtect(lpAddress: *mut c_void, dwSize: usize, flNewProtect: u32, lpflOldProtect: *mut u32) -> i32;
    fn FlushInstructionCache(hProcess: *mut c_void, lpBaseAddress: *const c_void, dwSize: usize) -> i32;
    fn GetCurrentProcess() -> *mut c_void;
}

struct PendingSpawn {
    model_hash: u64,
    model_id: u32,
    token: u32,
    retries: u32,
}

struct SpawnerState {
    base: usize,
    rvas: RvaProfile,
    latest_remotes: Vec<SixMRemotePlayer>,
    spawned: HashMap<u32, u64>,
    pending: HashMap<u32, PendingSpawn>,
    ready_ticks: u32,
    diag_logged: u8,
}

static STATE: OnceLock<Mutex<SpawnerState>> = OnceLock::new();
static INSTALLED: AtomicBool = AtomicBool::new(false);
static IN_TICK: AtomicBool = AtomicBool::new(false);
static SPAWNED_COUNT: AtomicUsize = AtomicUsize::new(0);

pub fn spawned_avatar_count() -> usize {
    SPAWNED_COUNT.load(Ordering::Relaxed)
}

fn log_spawner(msg: &str) {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("sixm_runtime.log"))
            {
                use std::io::Write;
                let _ = writeln!(f, "{}", msg);
            }
        }
    }
}

pub fn update_remote_targets(remotes: &[SixMRemotePlayer]) {
    if let Some(lock) = STATE.get() {
        if let Ok(mut st) = lock.lock() {
            st.latest_remotes.clear();
            st.latest_remotes.extend_from_slice(remotes);
        }
    }
}

fn alloc_near(target: usize) -> Option<*mut u8> {
    let step: usize = 0x10000;
    for i in 1..4096usize {
        let delta = i * step;
        for cand in [target.wrapping_sub(delta), target.wrapping_add(delta)] {
            if cand < 0x10000 {
                continue;
            }
            let diff = (cand as isize).wrapping_sub((target + 5) as isize);
            if i32::try_from(diff).is_err() {
                continue;
            }
            let p = unsafe {
                VirtualAlloc(
                    cand as *mut c_void,
                    4096,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_EXECUTE_READWRITE,
                )
            };
            if !p.is_null() {
                let d2 = (p as isize).wrapping_sub((target + 5) as isize);
                if i32::try_from(d2).is_ok() {
                    return Some(p as *mut u8);
                }
                unsafe {
                    VirtualFree(p, 0, MEM_RELEASE);
                }
            }
        }
    }
    None
}

fn write_stub(dst: *mut u8, orig_target: usize, callback: usize) {
    let mut code = [0u8; 33];
    code[0..4].copy_from_slice(&[0x48, 0x83, 0xEC, 0x28]); // sub rsp, 0x28
    code[4..6].copy_from_slice(&[0x48, 0xB8]); // mov rax, orig_target
    code[6..14].copy_from_slice(&(orig_target as u64).to_le_bytes());
    code[14..16].copy_from_slice(&[0xFF, 0xD0]); // call rax
    code[16..18].copy_from_slice(&[0x48, 0xB8]); // mov rax, callback
    code[18..26].copy_from_slice(&(callback as u64).to_le_bytes());
    code[26..28].copy_from_slice(&[0xFF, 0xD0]); // call rax
    code[28..32].copy_from_slice(&[0x48, 0x83, 0xC4, 0x28]); // add rsp, 0x28
    code[32] = 0xC3; // ret
    unsafe {
        std::ptr::copy_nonoverlapping(code.as_ptr(), dst, code.len());
        FlushInstructionCache(GetCurrentProcess(), dst.cast(), code.len());
    }
}

pub fn try_install_main_tick_hook(base: usize, rvas: &RvaProfile) -> Result<(), &'static str> {
    if INSTALLED.load(Ordering::Acquire) {
        return Ok(());
    }
    if base == 0 || !rvas.has_spawner() {
        return Err("RVAs de main_tick/spawner nao configurados");
    }

    let callsite = base.checked_add(rvas.main_tick_callsite).ok_or("overflow")?;
    let expected = base.checked_add(rvas.main_tick_orig_target).ok_or("overflow")?;

    if !is_readable(callsite, 5) {
        return Err("callsite ilegivel");
    }
    let opcode = unsafe { std::ptr::read_unaligned(callsite as *const u8) };
    if opcode != 0xE8 {
        return Err("callsite nao e CALL rel32 (0xE8)");
    }
    let orig_rel32 = unsafe { std::ptr::read_unaligned((callsite + 1) as *const i32) };
    let actual_target = ((callsite + 5) as isize + orig_rel32 as isize) as usize;
    if actual_target != expected {
        return Err("destino do callsite nao bate com sixm-rvas.json");
    }

    let _ = STATE.set(Mutex::new(SpawnerState {
        base,
        rvas: rvas.clone(),
        latest_remotes: Vec::new(),
        spawned: HashMap::new(),
        pending: HashMap::new(),
        ready_ticks: 0,
        diag_logged: 0,
    }));

    let stub = alloc_near(callsite).ok_or("falha ao alocar stub RWX proximo")?;
    write_stub(stub, expected, sixm_main_tick_cb as *const () as usize);

    let new_rel = (stub as isize) - ((callsite + 5) as isize);
    let new_rel32 = i32::try_from(new_rel).map_err(|_| "stub fora do alcance rel32")?;

    unsafe {
        let mut old_prot = 0u32;
        if VirtualProtect(callsite as *mut c_void, 5, PAGE_EXECUTE_READWRITE, &mut old_prot) == 0 {
            VirtualFree(stub.cast(), 0, MEM_RELEASE);
            return Err("VirtualProtect falhou");
        }
        std::ptr::write_unaligned((callsite + 1) as *mut i32, new_rel32);
        FlushInstructionCache(GetCurrentProcess(), callsite as *const c_void, 5);
        let mut _tmp = 0u32;
        VirtualProtect(callsite as *mut c_void, 5, old_prot, &mut _tmp);
    }

    INSTALLED.store(true, Ordering::Release);
    Ok(())
}

extern "system" fn sixm_main_tick_cb() {
    if IN_TICK.swap(true, Ordering::Acquire) {
        return;
    }
    if let Some(lock) = STATE.get() {
        if let Ok(mut st) = lock.try_lock() {
            step_remote_peds(&mut st);
        }
    }
    IN_TICK.store(false, Ordering::Release);
}

fn resolve_model_id(base: usize, rvas: &RvaProfile, hash64: u64) -> u32 {
    if rvas.fn_get_model_id_from_hash64 == 0 || hash64 == 0 {
        return 0x3F_FFFF;
    }
    let get_id: extern "system" fn(u64, *mut u32, u32) =
        unsafe { std::mem::transmute(base + rvas.fn_get_model_id_from_hash64) };
    let mut mid: u32 = 0x3F_FFFF;
    get_id(hash64, &mut mid, 0);
    if (mid & 0x3F_FFFF) == 0x3F_FFFF {
        get_id(hash64, &mut mid, 1);
    }
    mid
}

fn spawn_ped_at(base: usize, rvas: &RvaProfile, model_id: u32, pos: [f32; 3], heading: f32) -> u64 {
    let s = heading.sin();
    let c = heading.cos();
    let mat = Mat44([
        c, s, 0.0, 0.0,
        -s, c, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        pos[0], pos[1], pos[2] + 0.15, 0.0,
    ]);
    let mut params = PedCreationParams::default();
    let ctor: extern "system" fn(*mut PedCreationParams, *const u32, *const Mat44) -> *mut u8 =
        unsafe { std::mem::transmute(base + rvas.fn_ped_params_ctor) };
    let _ = ctor(&mut params, &model_id, &mat);
    params.raw[0x00..0x02].copy_from_slice(&1u16.to_le_bytes());
    params.raw[0x04..0x08].copy_from_slice(&7u32.to_le_bytes());
    params.raw[0x08..0x0a].copy_from_slice(&6u16.to_le_bytes());
    params.raw[0x60] = 0;
    params.raw[0x64] = 1;
    params.raw[0x69] = 1;

    let create: extern "system" fn(*mut PedCreationParams) -> u64 =
        unsafe { std::mem::transmute(base + rvas.fn_create_ped_direct) };
    let new_ped = create(&mut params);
    if new_ped < 0x10000 {
        return 0;
    }

    if rvas.fn_set_ped_random_variation != 0 {
        let rand_var: extern "system" fn(u64, u32, u32) =
            unsafe { std::mem::transmute(base + rvas.fn_set_ped_random_variation) };
        rand_var(new_ped, 0, 0);
    }

    let add_world: extern "system" fn(u64, u32, u32, u32, u64, u8) =
        unsafe { std::mem::transmute(base + rvas.fn_add_ped_to_world) };
    add_world(new_ped, 0, 0, 0, 0, 0);

    // Veste o MetaPed (como cs_mandy!) para garantir que ele nunca spawne invisivel
    if rvas.fn_pick_random_metaped_outfit != 0 && rvas.fn_stream_and_apply_metaped_outfit != 0 {
        let mut oh = MetaPedOutfitHandle::default();
        let pick_fn: extern "system" fn(*mut MetaPedOutfitHandle, u32, *const u8) -> *mut MetaPedOutfitHandle =
            unsafe { std::mem::transmute(base + rvas.fn_pick_random_metaped_outfit) };
        pick_fn(&mut oh, model_id, std::ptr::null());
        if oh.outfit_hash != 0 {
            let mut out_token = [0u32; 4];
            let zero_filter = AlignedZero32::default();
            let stream_apply: extern "system" fn(
                *mut [u32; 4],
                u64,
                u8,
                *const MetaPedOutfitHandle,
                u8,
                *const AlignedZero32,
            ) = unsafe { std::mem::transmute(base + rvas.fn_stream_and_apply_metaped_outfit) };
            stream_apply(&mut out_token, new_ped, 2, &oh, 0, &zero_filter);
        }
    }

    new_ped
}

fn set_ped_velocity(base: usize, rvas: &RvaProfile, ped: u64, vel: [f32; 3]) -> bool {
    if ped < 0x10000
        || rvas.fn_set_entity_velocity == 0
        || rvas.entity_ph_inst == 0
        || rvas.ped_entity_id == 0
    {
        return false;
    }
    let ph_addr = (ped as usize).wrapping_add(rvas.entity_ph_inst);
    let id_addr = (ped as usize).wrapping_add(rvas.ped_entity_id);
    if !is_readable(ph_addr, 8) || !is_readable(id_addr, 4) {
        return false;
    }
    let ph_inst = unsafe { std::ptr::read_unaligned(ph_addr as *const u64) };
    let ent_id = unsafe { std::ptr::read_unaligned(id_addr as *const u32) };
    if ph_inst < 0x10000 {
        return false;
    }
    let v = Vec4A([vel[0], vel[1], vel[2], 0.0]);
    let f: extern "system" fn(u64, u32, *const Vec4A, u8) =
        unsafe { std::mem::transmute(base + rvas.fn_set_entity_velocity) };
    f(ph_inst, ent_id, &v, 1);
    true
}

fn read_ped_pos(rvas: &RvaProfile, ped: u64) -> Option<[f32; 3]> {
    if ped < 0x10000 || rvas.ped_pos_packed == 0 {
        return None;
    }
    let addr = (ped as usize).checked_add(rvas.ped_pos_packed)?;
    if !is_readable(addr, 16) {
        return None;
    }
    let raw = unsafe { std::ptr::read_unaligned(addr as *const [u32; 4]) };
    let pos = unpack_sector_pos(raw);
    if pos[0].is_finite() && pos[1].is_finite() && pos[2].is_finite() {
        Some(pos)
    } else {
        None
    }
}

fn destroy_ped_safe(base: usize, rvas: &RvaProfile, ped: u64) {
    if ped < 0x10000 || rvas.fn_destroy_entity == 0 {
        return;
    }
    let destroy: extern "system" fn(u64, u8) =
        unsafe { std::mem::transmute(base + rvas.fn_destroy_entity) };
    destroy(ped, 0);
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MoveAction {
    Idle,
    Velocity([f32; 3]),
    Warp,
}

/// Controlador de movimento fisico M6:
/// - Distancia curta (0.35m..14m): aplica velocidade fisica (colide com carros e paredes, sem atravessar como fantasma).
/// - Distancia < 0.35m: para suavemente.
/// - Desync grande (> 14m): faz warp corretivo via CPed::TeleportInner.
pub fn compute_remote_move(cur: [f32; 3], target: [f32; 3], in_vehicle: bool) -> MoveAction {
    let dx = target[0] - cur[0];
    let dy = target[1] - cur[1];
    let dz = target[2] - cur[2];
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    let warp_thresh = if in_vehicle { 22.0 } else { 14.0 };
    if dist > warp_thresh {
        return MoveAction::Warp;
    }
    if dist <= 0.35 {
        return MoveAction::Idle;
    }
    let max_speed = if in_vehicle { 28.0 } else { 9.5 };
    let horiz = dx.hypot(dy);
    let speed = (horiz * 3.2).min(max_speed);
    let (vx, vy) = if horiz > 0.01 {
        (dx / horiz * speed, dy / horiz * speed)
    } else {
        (0.0, 0.0)
    };
    let vz = if dz.abs() > 0.4 {
        (dz * 2.5).clamp(-4.0, 4.5)
    } else {
        0.0
    };
    MoveAction::Velocity([vx, vy, vz])
}

fn teleport_ped(base: usize, rvas: &RvaProfile, ped: u64, pos: [f32; 3], heading: f32) {
    if ped < 0x10000 || rvas.fn_ped_teleport == 0 {
        return;
    }
    let wp = Vec4A([pos[0], pos[1], pos[2], 0.0]);
    let ped_tp: extern "system" fn(u64, *const Vec4A, f32, u8, u8, u8, u8) =
        unsafe { std::mem::transmute(base + rvas.fn_ped_teleport) };
    ped_tp(ped, &wp, heading, 1, 1, 1, 1);
}

fn step_remote_peds(st: &mut SpawnerState) {
    let base = st.base;
    let rvas = st.rvas.clone();

    // So spawna depois que o ped do jogador local existir no mundo por ~60 ticks (evita spawn na tela de loading)
    let local_ped_ready = base
        .checked_add(rvas.local_player_ped)
        .filter(|&a| is_readable(a, 8))
        .map(|a| unsafe { std::ptr::read_unaligned(a as *const usize) } > 0x10000)
        .unwrap_or(false);
    if !local_ped_ready {
        st.ready_ticks = 0;
        return;
    }
    if st.ready_ticks < 60 {
        st.ready_ticks += 1;
        return;
    }

    let remotes = st.latest_remotes.clone();
    if st.diag_logged == 0 {
        st.diag_logged = 1;
        log_spawner(&format!(
            "[SixM-M5] main_tick ready! remotes_count={}",
            remotes.len()
        ));
    }
    if st.diag_logged == 1 && !remotes.is_empty() {
        let r0 = &remotes[0];
        if r0.x != 0.0 || r0.y != 0.0 || r0.z != 0.0 {
            st.diag_logged = 2;
            log_spawner(&format!(
                "[SixM-M5] Primeiro remoto recebido id={} pos=({:.1},{:.1},{:.1}) hash=0x{:x}",
                r0.player_id, r0.x, r0.y, r0.z, r0.model_hash
            ));
        }
    }

    let active_ids: HashSet<u32> = remotes.iter().map(|r| r.player_id).collect();
    let removed_peds: Vec<u64> = st
        .spawned
        .iter()
        .filter(|(id, _)| !active_ids.contains(id))
        .map(|(_, &ped)| ped)
        .collect();
    st.spawned.retain(|id, _| active_ids.contains(id));
    st.pending.retain(|id, _| active_ids.contains(id));
    for dead_ped in removed_peds {
        destroy_ped_safe(base, &rvas, dead_ped);
    }

    for rp in &remotes {
        if !(rp.x.is_finite() && rp.y.is_finite() && rp.z.is_finite()) {
            continue;
        }
        if rp.x == 0.0 && rp.y == 0.0 && rp.z == 0.0 {
            continue;
        }

        // Ja spawnado: movimento fisico com colisao (CPhysical::SetVelocity) + fallback TeleportInner > 14m
        if let Some(&ped) = st.spawned.get(&rp.player_id) {
            let in_veh = (rp.flags & FLAG_IN_VEHICLE) != 0;
            let action = match read_ped_pos(&rvas, ped) {
                Some(cur) => compute_remote_move(cur, [rp.x, rp.y, rp.z], in_veh),
                None => MoveAction::Warp,
            };
            match action {
                MoveAction::Warp => teleport_ped(base, &rvas, ped, [rp.x, rp.y, rp.z], rp.heading),
                MoveAction::Idle => {
                    let _ = set_ped_velocity(base, &rvas, ped, [0.0, 0.0, 0.0]);
                }
                MoveAction::Velocity(vel) => {
                    if !set_ped_velocity(base, &rvas, ped, vel) {
                        teleport_ped(base, &rvas, ped, [rp.x, rp.y, rp.z], rp.heading);
                    }
                }
            }
            continue;
        }

        // Em streaming: checa se o modelo terminou de carregar
        if let Some(pend) = st.pending.get_mut(&rp.player_id) {
            let has_loaded: extern "system" fn(*const u32) -> u8 =
                unsafe { std::mem::transmute(base + rvas.fn_has_model_loaded) };
            if has_loaded(&pend.token) != 0 {
                let mid = pend.model_id;
                let ped = spawn_ped_at(base, &rvas, mid, [rp.x, rp.y, rp.z], rp.heading);
                st.pending.remove(&rp.player_id);
                if ped >= 0x10000 {
                    st.spawned.insert(rp.player_id, ped);
                    log_spawner(&format!(
                        "[SixM-M5] Spawned ped id={} ptr=0x{:x} at ({:.1},{:.1},{:.1})",
                        rp.player_id, ped, rp.x, rp.y, rp.z
                    ));
                }
            } else if pend.retries == 0 {
                st.pending.remove(&rp.player_id);
            } else {
                pend.retries -= 1;
            }
            continue;
        }

        // Inicia streaming do modelo do jogador remoto (padrao cs_mandy se 0)
        let hash64 = if rp.model_hash != 0 {
            rp.model_hash
        } else {
            DEFAULT_REMOTE_MODEL_HASH
        };
        let model_id = resolve_model_id(base, &rvas, hash64);
        if (model_id & 0x3F_FFFF) == 0x3F_FFFF {
            continue;
        }

        let mut token: u32 = 0;
        let req: extern "system" fn(*mut u32, u32) -> *mut u32 =
            unsafe { std::mem::transmute(base + rvas.fn_request_model_by_id) };
        req(&mut token, model_id);

        let has_loaded: extern "system" fn(*const u32) -> u8 =
            unsafe { std::mem::transmute(base + rvas.fn_has_model_loaded) };
        if has_loaded(&token) != 0 {
            let ped = spawn_ped_at(base, &rvas, model_id, [rp.x, rp.y, rp.z], rp.heading);
            if ped >= 0x10000 {
                st.spawned.insert(rp.player_id, ped);
                log_spawner(&format!(
                    "[SixM-M5] Spawned ped (cached) id={} ptr=0x{:x} at ({:.1},{:.1},{:.1})",
                    rp.player_id, ped, rp.x, rp.y, rp.z
                ));
            }
        } else {
            st.pending.insert(
                rp.player_id,
                PendingSpawn {
                    model_hash: hash64,
                    model_id,
                    token,
                    retries: 240,
                },
            );
        }
    }

    SPAWNED_COUNT.store(st.spawned.len(), Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physics_move_controller_behaves_correctly() {
        // Muito perto -> Idle (sem tremer)
        assert_eq!(
            compute_remote_move([10.0, 10.0, 5.0], [10.1, 10.1, 5.0], false),
            MoveAction::Idle
        );

        // Distancia media (5m) -> Velocidade fisica limitada a <= 9.5 m/s
        match compute_remote_move([0.0, 0.0, 5.0], [5.0, 0.0, 5.0], false) {
            MoveAction::Velocity(v) => {
                assert!(v[0] > 4.0 && v[0] <= 9.5);
                assert!(v[1].abs() < 0.01);
            }
            other => panic!("expected Velocity, got {:?}", other),
        }

        // Desync grande (30m) -> Warp corretivo
        assert_eq!(
            compute_remote_move([0.0, 0.0, 5.0], [30.0, 0.0, 5.0], false),
            MoveAction::Warp
        );
    }
}
