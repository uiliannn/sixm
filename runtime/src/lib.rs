//! SixM Client Runtime (C-ABI DLL + Rust API)
//! Carregado pelo proxy dxgi.dll em <HostDir>\bin\ (agnóstico a fork).

use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, CStr};
use std::io::ErrorKind;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sixm_protocol::{compute_challenge_proof, Packet, PlayerMotion, MAX_PACKET_SIZE};

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct SixMRemotePlayer {
    pub player_id: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub heading: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub health: u16,
    pub flags: u16,
    pub model_hash: u64,
    pub veh_model_hash: u64,
    pub name: [u8; 32],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct SixMChatEvent {
    pub sender_id: u32,
    pub sender_name: [u8; 32],
    pub text: [u8; 240],
}

struct InterpPlayer {
    name: String,
    prev: PlayerMotion,
    curr: PlayerMotion,
    last_snap: Instant,
}

impl InterpPlayer {
    fn sample(&self) -> PlayerMotion {
        let dt = self.last_snap.elapsed().as_secs_f32();
        let t = (dt / 0.05).clamp(0.0, 1.0); // 50ms (20 Hz) linear interpolation
        let lerp = |a: f32, b: f32| a + (b - a) * t;
        PlayerMotion {
            x: lerp(self.prev.x, self.curr.x),
            y: lerp(self.prev.y, self.curr.y),
            z: lerp(self.prev.z, self.curr.z),
            heading: self.curr.heading,
            vx: self.curr.vx,
            vy: self.curr.vy,
            vz: self.curr.vz,
            health: self.curr.health,
            flags: self.curr.flags,
            model_hash: self.curr.model_hash,
            veh_model_hash: self.curr.veh_model_hash,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct SixMHealthEvent {
    pub player_id: u32,
    pub new_health: u16,
    pub is_dead: u8,
    pub _pad: u8,
    pub attacker_id: u32,
}

struct SharedState {
    local_motion: PlayerMotion,
    player_names: HashMap<u32, String>,
    remotes: HashMap<u32, InterpPlayer>,
    outgoing_chat: VecDeque<String>,
    incoming_chat: VecDeque<(u32, String, String)>,
    outgoing_damage: VecDeque<(u32, u16, u32)>,
    pending_respawn: bool,
    incoming_health: VecDeque<SixMHealthEvent>,
    world_hour: u8,
    world_minute: u8,
    weather_id: u8,
    kick_info: Option<(u16, String)>,
}

pub struct SixMClient {
    connected: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    local_id: Arc<AtomicU32>,
    rtt_ms: Arc<AtomicU32>,
    state: Arc<Mutex<SharedState>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl SixMClient {
    pub fn connect(endpoint: &str, player_name: &str, host_name: &str, game_build: &str) -> std::io::Result<Self> {
        Self::connect_with_integrity(
            endpoint,
            player_name,
            host_name,
            game_build,
            "0000000000000000000000000000000000000000000000000000000000000000",
            0,
        )
    }

    pub fn connect_with_integrity(
        endpoint: &str,
        player_name: &str,
        host_name: &str,
        game_build: &str,
        proxy_sha256: &str,
        module_flags: u32,
    ) -> std::io::Result<Self> {
        let socket = UdpSocket::bind("0.0.0.0:0")?;
        socket.connect(endpoint)?;
        socket.set_nonblocking(true)?;

        let connected = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let local_id = Arc::new(AtomicU32::new(0));
        let rtt_ms = Arc::new(AtomicU32::new(0));
        let state = Arc::new(Mutex::new(SharedState {
            local_motion: PlayerMotion::default(),
            player_names: HashMap::new(),
            remotes: HashMap::new(),
            outgoing_chat: VecDeque::new(),
            incoming_chat: VecDeque::new(),
            outgoing_damage: VecDeque::new(),
            pending_respawn: false,
            incoming_health: VecDeque::new(),
            world_hour: 12,
            world_minute: 0,
            weather_id: 0,
            kick_info: None,
        }));

        let c_conn = Arc::clone(&connected);
        let c_stop = Arc::clone(&stop);
        let c_id = Arc::clone(&local_id);
        let c_rtt = Arc::clone(&rtt_ms);
        let c_state = Arc::clone(&state);

        let p_name = player_name.to_string();
        let h_name = host_name.to_string();
        let g_build = game_build.to_string();
        let p_hash = proxy_sha256.trim().to_ascii_lowercase();

        let handle = std::thread::spawn(move || {
            net_loop(
                socket, p_name, h_name, g_build, p_hash, module_flags,
                c_conn, c_stop, c_id, c_rtt, c_state,
            );
        });

        Ok(Self {
            connected,
            stop,
            local_id,
            rtt_ms,
            state,
            handle: Some(handle),
        })
    }

    pub fn is_connected(&self) -> bool { self.connected.load(Ordering::Relaxed) }
    pub fn local_player_id(&self) -> u32 { self.local_id.load(Ordering::Relaxed) }
    pub fn rtt_ms(&self) -> u32 { self.rtt_ms.load(Ordering::Relaxed) }
    pub fn kick_info(&self) -> Option<(u16, String)> {
        self.state.lock().ok()?.kick_info.clone()
    }

    pub fn set_local_motion(&self, motion: PlayerMotion) {
        if let Ok(mut st) = self.state.lock() {
            st.local_motion = motion;
        }
    }

    pub fn send_chat(&self, text: &str) {
        if let Ok(mut st) = self.state.lock() {
            st.outgoing_chat.push_back(text.to_string());
        }
    }

    pub fn poll_chat(&self) -> Option<(u32, String, String)> {
        self.state.lock().ok()?.incoming_chat.pop_front()
    }

    pub fn send_damage(&self, target_id: u32, damage: u16, weapon_hash: u32) {
        if let Ok(mut st) = self.state.lock() {
            st.outgoing_damage.push_back((target_id, damage, weapon_hash));
        }
    }

    pub fn request_respawn(&self) {
        if let Ok(mut st) = self.state.lock() {
            st.pending_respawn = true;
        }
    }

    pub fn poll_health_event(&self) -> Option<SixMHealthEvent> {
        self.state.lock().ok()?.incoming_health.pop_front()
    }

    pub fn world_state(&self) -> (u8, u8, u8) {
        if let Ok(st) = self.state.lock() {
            (st.world_hour, st.world_minute, st.weather_id)
        } else {
            (12, 0, 0)
        }
    }

    pub fn remote_players(&self) -> Vec<SixMRemotePlayer> {
        let Ok(st) = self.state.lock() else { return Vec::new(); };
        st.remotes
            .iter()
            .map(|(id, rp)| {
                let m = rp.sample();
                let mut name_buf = [0u8; 32];
                copy_cstr(&rp.name, &mut name_buf);
                SixMRemotePlayer {
                    player_id: *id,
                    x: m.x, y: m.y, z: m.z, heading: m.heading,
                    vx: m.vx, vy: m.vy, vz: m.vz,
                    health: m.health, flags: m.flags,
                    model_hash: m.model_hash,
                    veh_model_hash: m.veh_model_hash,
                    name: name_buf,
                }
            })
            .collect()
    }

    pub fn shutdown(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for SixMClient {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[allow(clippy::too_many_arguments)]
fn net_loop(
    socket: UdpSocket,
    player_name: String,
    host_name: String,
    game_build: String,
    proxy_sha256: String,
    module_flags: u32,
    connected: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    local_id: Arc<AtomicU32>,
    rtt_ms: Arc<AtomicU32>,
    state: Arc<Mutex<SharedState>>,
) {
    let hello_bytes = Packet::Hello {
        player_name: player_name.clone(),
        host_name: host_name.clone(),
        game_build,
        proxy_sha256: proxy_sha256.clone(),
        module_flags,
    }
    .encode();

    let _ = socket.send(&hello_bytes);
    let mut last_hello = Instant::now();
    let mut last_state_send = Instant::now();
    let mut last_ping = Instant::now();
    let mut seq: u32 = 0;
    let mut buf = [0u8; MAX_PACKET_SIZE];
    let mut was_kicked = false;

    while !stop.load(Ordering::Relaxed) {
        // 1. Drain incoming packets
        loop {
            match socket.recv(&mut buf) {
                Ok(n) => {
                    if let Some(pkt) = Packet::decode(&buf[..n]) {
                        match pkt {
                            Packet::Challenge { nonce } => {
                                let proof = compute_challenge_proof(
                                    &nonce,
                                    &proxy_sha256,
                                    &host_name,
                                    module_flags,
                                );
                                let resp = Packet::ChallengeResponse {
                                    proof,
                                    proxy_sha256: proxy_sha256.clone(),
                                    module_flags,
                                }
                                .encode();
                                let _ = socket.send(&resp);
                            }
                            Packet::Kick { code, reason } => {
                                connected.store(false, Ordering::Relaxed);
                                was_kicked = true;
                                if let Ok(mut st) = state.lock() {
                                    st.kick_info = Some((code, reason));
                                }
                                stop.store(true, Ordering::Relaxed);
                            }
                            Packet::Welcome { player_id, world_hour, world_minute, weather_id, .. } => {
                                local_id.store(player_id, Ordering::Relaxed);
                                connected.store(true, Ordering::Relaxed);
                                if let Ok(mut st) = state.lock() {
                                    st.world_hour = world_hour;
                                    st.world_minute = world_minute;
                                    st.weather_id = weather_id;
                                }
                            }
                            Packet::PlayerJoin { player_id, player_name } => {
                                if let Ok(mut st) = state.lock() {
                                    st.player_names.insert(player_id, player_name.clone());
                                    if let Some(r) = st.remotes.get_mut(&player_id) {
                                        r.name = player_name;
                                    }
                                }
                            }
                            Packet::PlayerLeave { player_id } => {
                                if let Ok(mut st) = state.lock() {
                                    st.player_names.remove(&player_id);
                                    st.remotes.remove(&player_id);
                                }
                            }
                            Packet::WorldSnapshot { world_hour, world_minute, weather_id, players, .. } => {
                                if let Ok(mut st) = state.lock() {
                                    st.world_hour = world_hour;
                                    st.world_minute = world_minute;
                                    st.weather_id = weather_id;
                                    let visible: std::collections::HashSet<u32> =
                                        players.iter().map(|p| p.player_id).collect();
                                    st.remotes.retain(|id, _| visible.contains(id));
                                    for p in players {
                                        let known_name = st
                                            .player_names
                                            .get(&p.player_id)
                                            .cloned()
                                            .unwrap_or_else(|| format!("Player{}", p.player_id));
                                        st.remotes
                                            .entry(p.player_id)
                                            .and_modify(|r| {
                                                r.name = known_name.clone();
                                                r.prev = r.sample();
                                                r.curr = p.motion;
                                                r.last_snap = Instant::now();
                                            })
                                            .or_insert_with(|| InterpPlayer {
                                                name: known_name,
                                                prev: p.motion,
                                                curr: p.motion,
                                                last_snap: Instant::now(),
                                            });
                                    }
                                }
                            }
                            Packet::HealthUpdate { player_id, new_health, attacker_id, is_dead } => {
                                if let Ok(mut st) = state.lock() {
                                    if st.incoming_health.len() >= 64 {
                                        st.incoming_health.pop_front();
                                    }
                                    st.incoming_health.push_back(SixMHealthEvent {
                                        player_id,
                                        new_health,
                                        is_dead: if is_dead { 1 } else { 0 },
                                        _pad: 0,
                                        attacker_id,
                                    });
                                    if let Some(r) = st.remotes.get_mut(&player_id) {
                                        r.curr.health = new_health;
                                    }
                                }
                            }
                            Packet::ChatMessage { sender_id, sender_name, text } => {
                                if let Ok(mut st) = state.lock() {
                                    if st.incoming_chat.len() >= 64 {
                                        st.incoming_chat.pop_front();
                                    }
                                    st.incoming_chat.push_back((sender_id, sender_name, text));
                                }
                            }
                            Packet::Pong { timestamp_ms } => {
                                let rtt = now_ms().saturating_sub(timestamp_ms) as u32;
                                rtt_ms.store(rtt, Ordering::Relaxed);
                            }
                            _ => {}
                        }
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }

        // 2. Retry Hello every 500ms until Welcome arrives
        if !connected.load(Ordering::Relaxed) {
            if last_hello.elapsed() >= Duration::from_millis(500) {
                last_hello = Instant::now();
                let _ = socket.send(&hello_bytes);
            }
        } else {
            // 3. Send local PlayerState at 20 Hz
            if last_state_send.elapsed() >= Duration::from_millis(50) {
                last_state_send = Instant::now();
                seq = seq.wrapping_add(1);
                let (motion, chats, damages, do_respawn) = if let Ok(mut st) = state.lock() {
                    let m = st.local_motion;
                    let c: Vec<String> = st.outgoing_chat.drain(..).collect();
                    let d: Vec<(u32, u16, u32)> = st.outgoing_damage.drain(..).collect();
                    let r = st.pending_respawn;
                    st.pending_respawn = false;
                    (m, c, d, r)
                } else {
                    (PlayerMotion::default(), Vec::new(), Vec::new(), false)
                };

                let pkt = Packet::PlayerState { seq, motion }.encode();
                let _ = socket.send(&pkt);

                for (target_id, damage, weapon_hash) in damages {
                    let dmg_pkt = Packet::DamageEvent { target_id, damage, weapon_hash }.encode();
                    let _ = socket.send(&dmg_pkt);
                }
                if do_respawn {
                    let _ = socket.send(&Packet::RespawnRequest.encode());
                }

                for text in chats {
                    let chat_pkt = Packet::ChatMessage {
                        sender_id: local_id.load(Ordering::Relaxed),
                        sender_name: player_name.clone(),
                        text,
                    }
                    .encode();
                    let _ = socket.send(&chat_pkt);
                }
            }

            // 4. Ping every 2s for RTT
            if last_ping.elapsed() >= Duration::from_secs(2) {
                last_ping = Instant::now();
                let ping = Packet::Ping { timestamp_ms: now_ms() }.encode();
                let _ = socket.send(&ping);
            }
        }

        std::thread::sleep(Duration::from_millis(2));
    }

    if !was_kicked {
        let _ = socket.send(&Packet::Disconnect.encode());
    }
}

fn copy_cstr(s: &str, out: &mut [u8]) {
    if out.is_empty() { return; }
    let bytes = s.as_bytes();
    let n = bytes.len().min(out.len() - 1);
    out[..n].copy_from_slice(&bytes[..n]);
    out[n] = 0;
}

fn extract_json_str(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\"", key);
    let idx = json.find(&needle)?;
    let rest = &json[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('"') { return None; }
    let mut out = String::new();
    let mut chars = after[1..].chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(esc) = chars.next() { out.push(esc); }
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

// ─── Global C-ABI Bridge (for dxgi.dll / C++ plugins) ───────────────────────

static GLOBAL_CLIENT: OnceLock<Mutex<Option<SixMClient>>> = OnceLock::new();

fn global_slot() -> &'static Mutex<Option<SixMClient>> {
    GLOBAL_CLIENT.get_or_init(|| Mutex::new(None))
}

#[no_mangle]
pub unsafe extern "C" fn sixm_init(session_json_path: *const c_char) -> i32 {
    sixm_init_with_integrity(session_json_path, std::ptr::null(), 0)
}

#[no_mangle]
pub unsafe extern "C" fn sixm_init_with_integrity(
    session_json_path: *const c_char,
    proxy_sha256: *const c_char,
    module_flags: u32,
) -> i32 {
    if session_json_path.is_null() { return -1; }
    let Ok(path_str) = CStr::from_ptr(session_json_path).to_str() else { return -2; };
    let Ok(raw) = std::fs::read_to_string(path_str) else { return -3; };

    let endpoint = match extract_json_str(&raw, "udp_endpoint") {
        Some(e) if !e.trim().is_empty() => e,
        _ => return -4,
    };
    let player_name = extract_json_str(&raw, "player_name").unwrap_or_else(|| "JogadorSixM".into());
    let host_display = extract_json_str(&raw, "host_display").unwrap_or_else(|| "unknown-fork".into());
    let hash_str = if !proxy_sha256.is_null() {
        CStr::from_ptr(proxy_sha256).to_str().unwrap_or("")
    } else {
        "0000000000000000000000000000000000000000000000000000000000000000"
    };

    match SixMClient::connect_with_integrity(&endpoint, &player_name, &host_display, "1.0.2.1", hash_str, module_flags) {
        Ok(client) => {
            if let Ok(mut slot) = global_slot().lock() {
                *slot = Some(client);
                0
            } else {
                -5
            }
        }
        Err(_) => -6,
    }
}

#[no_mangle]
pub unsafe extern "C" fn sixm_get_kick_reason(out_code: *mut u16, out_buf: *mut u8, buf_len: u32) -> i32 {
    if let Ok(slot) = global_slot().lock() {
        if let Some(c) = slot.as_ref() {
            if let Some((code, reason)) = c.kick_info() {
                if !out_code.is_null() { *out_code = code; }
                if !out_buf.is_null() && buf_len > 0 {
                    let slice = std::slice::from_raw_parts_mut(out_buf, buf_len as usize);
                    copy_cstr(&reason, slice);
                }
                return 1;
            }
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn sixm_shutdown() {
    if let Ok(mut slot) = global_slot().lock() {
        if let Some(client) = slot.take() {
            client.shutdown();
        }
    }
}

#[no_mangle]
pub extern "C" fn sixm_is_connected() -> i32 {
    if let Ok(slot) = global_slot().lock() {
        if let Some(c) = slot.as_ref() {
            return if c.is_connected() { 1 } else { 0 };
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn sixm_get_local_player_id() -> u32 {
    if let Ok(slot) = global_slot().lock() {
        if let Some(c) = slot.as_ref() {
            return c.local_player_id();
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn sixm_get_rtt_ms() -> u32 {
    if let Ok(slot) = global_slot().lock() {
        if let Some(c) = slot.as_ref() {
            return c.rtt_ms();
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn sixm_set_local_state(
    x: f32, y: f32, z: f32, heading: f32,
    vx: f32, vy: f32, vz: f32, health: u16, flags: u16,
) {
    sixm_set_local_state_ex(x, y, z, heading, vx, vy, vz, health, flags, 0, 0);
}

#[no_mangle]
pub extern "C" fn sixm_set_local_state_ex(
    x: f32, y: f32, z: f32, heading: f32,
    vx: f32, vy: f32, vz: f32, health: u16, flags: u16, model_hash: u64, veh_model_hash: u64,
) {
    if let Ok(slot) = global_slot().lock() {
        if let Some(c) = slot.as_ref() {
            c.set_local_motion(PlayerMotion {
                x, y, z, heading, vx, vy, vz, health, flags, model_hash, veh_model_hash,
            });
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn sixm_get_remote_players(out_buf: *mut SixMRemotePlayer, max_count: u32) -> u32 {
    if out_buf.is_null() || max_count == 0 { return 0; }
    if let Ok(slot) = global_slot().lock() {
        if let Some(c) = slot.as_ref() {
            let list = c.remote_players();
            let count = list.len().min(max_count as usize);
            for (i, item) in list.into_iter().take(count).enumerate() {
                *out_buf.add(i) = item;
            }
            return count as u32;
        }
    }
    0
}

#[no_mangle]
pub unsafe extern "C" fn sixm_send_chat(text: *const c_char) -> i32 {
    if text.is_null() { return -1; }
    let Ok(s) = CStr::from_ptr(text).to_str() else { return -2; };
    if let Ok(slot) = global_slot().lock() {
        if let Some(c) = slot.as_ref() {
            c.send_chat(s);
            return 0;
        }
    }
    -3
}

#[no_mangle]
pub unsafe extern "C" fn sixm_poll_chat(out_evt: *mut SixMChatEvent) -> i32 {
    if out_evt.is_null() { return 0; }
    if let Ok(slot) = global_slot().lock() {
        if let Some(c) = slot.as_ref() {
            if let Some((sid, sname, txt)) = c.poll_chat() {
                let mut ev = SixMChatEvent {
                    sender_id: sid,
                    sender_name: [0u8; 32],
                    text: [0u8; 240],
                };
                copy_cstr(&sname, &mut ev.sender_name);
                copy_cstr(&txt, &mut ev.text);
                *out_evt = ev;
                return 1;
            }
        }
    }
    0
}

#[no_mangle]
pub unsafe extern "C" fn sixm_get_world_state(hour: *mut u8, minute: *mut u8, weather: *mut u8) {
    if let Ok(slot) = global_slot().lock() {
        if let Some(c) = slot.as_ref() {
            let (h, m, w) = c.world_state();
            if !hour.is_null() { *hour = h; }
            if !minute.is_null() { *minute = m; }
            if !weather.is_null() { *weather = w; }
        }
    }
}

#[no_mangle]
pub extern "C" fn sixm_send_damage(target_id: u32, damage: u16, weapon_hash: u32) {
    if let Ok(slot) = global_slot().lock() {
        if let Some(c) = slot.as_ref() {
            c.send_damage(target_id, damage, weapon_hash);
        }
    }
}

#[no_mangle]
pub extern "C" fn sixm_request_respawn() {
    if let Ok(slot) = global_slot().lock() {
        if let Some(c) = slot.as_ref() {
            c.request_respawn();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn sixm_poll_health_event(out_evt: *mut SixMHealthEvent) -> i32 {
    if out_evt.is_null() { return 0; }
    if let Ok(slot) = global_slot().lock() {
        if let Some(c) = slot.as_ref() {
            if let Some(ev) = c.poll_health_event() {
                *out_evt = ev;
                return 1;
            }
        }
    }
    0
}
