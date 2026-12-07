//! SixM Dedicated Server Core Engine (UDP 20 Hz, Anti-Cheat v1, M7 PvP, M9 RP Commands, M10 AOI)

pub mod anticheat;
pub mod commands;
pub use anticheat::{AntiCheatConfig, AntiCheatEngine, PlayerAcState};

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sixm_protocol::{
    Packet, PlayerMotion, RemotePlayerSnapshot, FLAG_DEAD, KICK_TEMP_BANNED, MAX_PACKET_SIZE,
};

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub bind_addr: String,
    pub server_name: String,
    pub max_players: usize,
    pub tick_rate: u8,
    pub start_hour: u8,
    pub start_minute: u8,
    pub weather_id: u8,
    pub master_url: String,
    pub server_key: String,
    pub public_udp: String,
    pub manifest_url: String,
    pub aoi_radius_m: f32,
    pub admin_password: String,
    pub starting_cash: i64,
    pub pvp_enabled: bool,
    pub max_damage_per_hit: u16,
    pub max_combat_range_m: f32,
    pub anticheat: AntiCheatConfig,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind_addr: "0.0.0.0:30120".into(),
            server_name: "SixM Dedicated Server".into(),
            max_players: 64,
            tick_rate: 20,
            start_hour: 16,
            start_minute: 30,
            weather_id: 0,
            master_url: "https://sixm.uilian.cloud/api.php?action=heartbeat".into(),
            server_key: String::new(),
            public_udp: String::new(),
            manifest_url: String::new(),
            aoi_radius_m: 300.0,
            admin_password: String::new(),
            starting_cash: 500,
            pvp_enabled: true,
            max_damage_per_hit: 100,
            max_combat_range_m: 150.0,
            anticheat: AntiCheatConfig::default(),
        }
    }
}

impl ServerConfig {
    pub fn load_or_create(path: &std::path::Path) -> Self {
        let mut cfg = Self::default();
        if !path.exists() {
            let template = "\
# SixM Dedicated Server Configuration
bind_addr = 0.0.0.0:30120
server_name = SixM Brasil FreeRoam
max_players = 32
tick_rate = 20
start_hour = 16
start_minute = 30
weather_id = 0
master_url = https://sixm.uilian.cloud/api.php?action=heartbeat
server_key =
public_udp =
manifest_url =

# Escala & Gameplay (M7 PvP + M9 RP + M10 AOI)
aoi_radius_m = 300.0
admin_password =
starting_cash = 500
pvp_enabled = true
max_damage_per_hit = 100
max_combat_range_m = 150.0

# Anti-Cheat v1 (autoridade do servidor)
anticheat_enabled = true
# Lista separada por virgula dos SHA-256 oficiais do dxgi.dll limpo (vazio = modo aberto/dev)
allowed_proxy_sha256 =
require_clean_modules = true
max_speed_mps = 120.0
max_teleport_dist = 80.0
max_health = 200
max_violations = 5
max_packets_per_sec = 60
ban_seconds = 300
";
            let _ = std::fs::write(path, template);
            return cfg;
        }

        if let Ok(content) = std::fs::read_to_string(path) {
            for line in content.lines() {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') || t.starts_with(';') { continue; }
                if let Some((k, v)) = t.split_once('=') {
                    let k = k.trim();
                    let v = v.trim();
                    match k {
                        "bind_addr" => cfg.bind_addr = v.into(),
                        "server_name" => cfg.server_name = v.into(),
                        "max_players" => if let Ok(n) = v.parse() { cfg.max_players = n; },
                        "tick_rate" => if let Ok(n) = v.parse() { cfg.tick_rate = n; },
                        "start_hour" => if let Ok(n) = v.parse::<u8>() { cfg.start_hour = n % 24; },
                        "start_minute" => if let Ok(n) = v.parse::<u8>() { cfg.start_minute = n % 60; },
                        "weather_id" => if let Ok(n) = v.parse() { cfg.weather_id = n; },
                        "master_url" => cfg.master_url = v.into(),
                        "server_key" => cfg.server_key = v.into(),
                        "public_udp" => cfg.public_udp = v.into(),
                        "manifest_url" => cfg.manifest_url = v.into(),
                        "aoi_radius_m" => if let Ok(n) = v.parse::<f32>() { cfg.aoi_radius_m = n.max(0.0); },
                        "admin_password" => cfg.admin_password = v.into(),
                        "starting_cash" => if let Ok(n) = v.parse::<i64>() { cfg.starting_cash = n.max(0); },
                        "pvp_enabled" => cfg.pvp_enabled = v.eq_ignore_ascii_case("true") || v == "1",
                        "max_damage_per_hit" => if let Ok(n) = v.parse::<u16>() { cfg.max_damage_per_hit = n.max(1); },
                        "max_combat_range_m" => if let Ok(n) = v.parse::<f32>() { cfg.max_combat_range_m = n.max(5.0); },
                        "anticheat_enabled" => cfg.anticheat.enabled = v.eq_ignore_ascii_case("true") || v == "1",
                        "allowed_proxy_sha256" => {
                            cfg.anticheat.allowed_proxy_sha256 = v
                                .split(',')
                                .map(|s| s.trim().to_ascii_lowercase())
                                .filter(|s| !s.is_empty())
                                .collect();
                        }
                        "require_clean_modules" => cfg.anticheat.require_clean_modules = v.eq_ignore_ascii_case("true") || v == "1",
                        "max_speed_mps" => if let Ok(n) = v.parse::<f32>() { cfg.anticheat.max_speed_mps = n; },
                        "max_teleport_dist" => if let Ok(n) = v.parse::<f32>() { cfg.anticheat.max_teleport_dist = n; },
                        "max_health" => if let Ok(n) = v.parse::<u16>() { cfg.anticheat.max_health = n; },
                        "max_violations" => if let Ok(n) = v.parse::<u32>() { cfg.anticheat.max_violations = n.max(1); },
                        "max_packets_per_sec" => if let Ok(n) = v.parse::<u32>() { cfg.anticheat.max_packets_per_sec = n; },
                        "ban_seconds" => if let Ok(n) = v.parse::<u64>() { cfg.anticheat.ban_seconds = n; },
                        _ => {}
                    }
                }
            }
        }
        cfg
    }
}

pub struct ConnectedPlayer {
    pub id: u32,
    pub name: String,
    pub host_name: String,
    pub motion: PlayerMotion,
    pub last_seq: u32,
    pub last_seen: Instant,
    pub hp: u16,
    pub is_dead: bool,
    pub cash: i64,
    pub is_admin: bool,
    pub ac: PlayerAcState,
}

pub struct RunningServer {
    pub local_addr: SocketAddr,
    pub stop: Arc<AtomicBool>,
    pub online_count: Arc<AtomicUsize>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl RunningServer {
    pub fn shutdown(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

pub fn start_server(cfg: ServerConfig) -> std::io::Result<RunningServer> {
    let socket = UdpSocket::bind(&cfg.bind_addr)?;
    socket.set_nonblocking(true)?;
    let local_addr = socket.local_addr()?;

    let stop = Arc::new(AtomicBool::new(false));
    let online_count = Arc::new(AtomicUsize::new(0));

    let stop_loop = Arc::clone(&stop);
    let count_loop = Arc::clone(&online_count);
    let cfg_loop = cfg.clone();

    // Optional Master Server heartbeat thread (usa curl.exe / curl se server_key configurada)
    if !cfg.server_key.is_empty() && !cfg.master_url.is_empty() {
        let stop_hb = Arc::clone(&stop);
        let count_hb = Arc::clone(&online_count);
        let cfg_hb = cfg.clone();
        std::thread::spawn(move || {
            heartbeat_loop(cfg_hb, count_hb, stop_hb);
        });
    }

    let handle = std::thread::spawn(move || {
        server_loop(socket, cfg_loop, count_loop, stop_loop);
    });

    Ok(RunningServer {
        local_addr,
        stop,
        online_count,
        handle: Some(handle),
    })
}

fn server_loop(
    socket: UdpSocket,
    cfg: ServerConfig,
    online_count: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
) {
    let mut players: HashMap<SocketAddr, ConnectedPlayer> = HashMap::new();
    let mut ac = AntiCheatEngine::new(cfg.anticheat.clone());
    let mut next_id: u32 = 1;
    let mut tick: u32 = 0;
    let mut world_hour = cfg.start_hour;
    let mut world_minute = cfg.start_minute;
    let mut weather_id = cfg.weather_id;

    let tick_ms = (1000u64 / (cfg.tick_rate.max(1) as u64)).max(10);
    let tick_dur = Duration::from_millis(tick_ms);
    let mut last_tick = Instant::now();
    let mut last_clock = Instant::now();
    let mut buf = [0u8; MAX_PACKET_SIZE];

    while !stop.load(Ordering::Relaxed) {
        // 1. Drain incoming UDP packets
        loop {
            match socket.recv_from(&mut buf) {
                Ok((n, src)) => {
                    if let Some(pkt) = Packet::decode(&buf[..n]) {
                        handle_packet(
                            &socket,
                            src,
                            pkt,
                            &mut players,
                            &mut ac,
                            &mut next_id,
                            &cfg,
                            &mut world_hour,
                            &mut world_minute,
                            &mut weather_id,
                        );
                        online_count.store(players.len(), Ordering::Relaxed);
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }

        // 2. Fixed-rate tick (default 20 Hz)
        if last_tick.elapsed() >= tick_dur {
            last_tick = Instant::now();
            tick = tick.wrapping_add(1);
            if tick % 100 == 0 {
                ac.cleanup_expired();
            }

            // Avanca relogio do mundo: +1 minuto in-game a cada 2 segundos reais
            if last_clock.elapsed() >= Duration::from_secs(2) {
                last_clock = Instant::now();
                world_minute += 1;
                if world_minute >= 60 {
                    world_minute = 0;
                    world_hour = (world_hour + 1) % 24;
                }
            }

            // Timeout de jogadores inativos (15s)
            let now = Instant::now();
            let timed_out: Vec<(SocketAddr, u32, String)> = players
                .iter()
                .filter(|(_, p)| now.duration_since(p.last_seen) > Duration::from_secs(15))
                .map(|(addr, p)| (*addr, p.id, p.name.clone()))
                .collect();

            for (addr, pid, pname) in timed_out {
                players.remove(&addr);
                println!("[SixM] Timeout: {} (id={})", pname, pid);
                let leave = Packet::PlayerLeave { player_id: pid }.encode();
                for other_addr in players.keys() {
                    let _ = socket.send_to(&leave, other_addr);
                }
            }
            online_count.store(players.len(), Ordering::Relaxed);

            // Broadcast WorldSnapshot com AOI (Area of Interest — M10: escala para 128+ jogadores)
            if !players.is_empty() {
                let aoi_sq = if cfg.aoi_radius_m > 0.0 {
                    Some(cfg.aoi_radius_m * cfg.aoi_radius_m)
                } else {
                    None
                };

                let all_snaps: Vec<RemotePlayerSnapshot> = players
                    .values()
                    .map(|p| {
                        let mut m = p.motion;
                        m.health = p.hp.min(m.health);
                        if p.is_dead {
                            m.flags |= FLAG_DEAD;
                        }
                        RemotePlayerSnapshot {
                            player_id: p.id,
                            motion: m,
                        }
                    })
                    .collect();

                for (addr, me) in &players {
                    let me_at_origin =
                        me.motion.x == 0.0 && me.motion.y == 0.0 && me.motion.z == 0.0;

                    let mut nearby: Vec<(f32, RemotePlayerSnapshot)> = all_snaps
                        .iter()
                        .filter(|s| s.player_id != me.id)
                        .filter_map(|s| {
                            let dx = s.motion.x - me.motion.x;
                            let dy = s.motion.y - me.motion.y;
                            let dz = s.motion.z - me.motion.z;
                            let d2 = dx * dx + dy * dy + dz * dz;
                            if let Some(limit_sq) = aoi_sq {
                                let other_at_origin =
                                    s.motion.x == 0.0 && s.motion.y == 0.0 && s.motion.z == 0.0;
                                if !me_at_origin && !other_at_origin && d2 > limit_sq {
                                    return None;
                                }
                            }
                            Some((d2, s.clone()))
                        })
                        .collect();

                    nearby.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                    let others: Vec<RemotePlayerSnapshot> =
                        nearby.into_iter().take(32).map(|(_, s)| s).collect();

                    let snap = Packet::WorldSnapshot {
                        server_tick: tick,
                        world_hour,
                        world_minute,
                        weather_id,
                        players: others,
                    }
                    .encode();
                    let _ = socket.send_to(&snap, addr);
                }
            }
        } else {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn admit_player(
    socket: &UdpSocket,
    src: SocketAddr,
    player_name: String,
    host_name: String,
    proxy_sha256: String,
    players: &mut HashMap<SocketAddr, ConnectedPlayer>,
    next_id: &mut u32,
    cfg: &ServerConfig,
    world_hour: u8,
    world_minute: u8,
    weather_id: u8,
) {
    if players.len() >= cfg.max_players {
        return;
    }

    let id = *next_id;
    *next_id += 1;
    let clean_name = if player_name.trim().is_empty() {
        format!("Player{}", id)
    } else {
        player_name.trim().to_string()
    };

    println!(
        "[SixM] Join: {} (id={}, host={}, addr={}, ac=OK)",
        clean_name, id, host_name, src
    );

    let welcome = Packet::Welcome {
        player_id: id,
        tick_rate: cfg.tick_rate,
        world_hour,
        world_minute,
        weather_id,
        server_name: cfg.server_name.clone(),
    }
    .encode();
    let _ = socket.send_to(&welcome, src);

    for other in players.values() {
        let join_existing = Packet::PlayerJoin {
            player_id: other.id,
            player_name: other.name.clone(),
        }
        .encode();
        let _ = socket.send_to(&join_existing, src);
    }

    let join_new = Packet::PlayerJoin {
        player_id: id,
        player_name: clean_name.clone(),
    }
    .encode();
    for other_addr in players.keys() {
        let _ = socket.send_to(&join_new, other_addr);
    }

    players.insert(
        src,
        ConnectedPlayer {
            id,
            name: clean_name,
            host_name,
            motion: PlayerMotion::default(),
            last_seq: 0,
            last_seen: Instant::now(),
            hp: 100,
            is_dead: false,
            cash: cfg.starting_cash,
            is_admin: false,
            ac: PlayerAcState::new(proxy_sha256),
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn handle_packet(
    socket: &UdpSocket,
    src: SocketAddr,
    pkt: Packet,
    players: &mut HashMap<SocketAddr, ConnectedPlayer>,
    ac: &mut AntiCheatEngine,
    next_id: &mut u32,
    cfg: &ServerConfig,
    world_hour: &mut u8,
    world_minute: &mut u8,
    weather_id: &mut u8,
) {
    if ac.cfg.enabled && ac.is_banned(src.ip()) {
        let kick = Packet::Kick {
            code: KICK_TEMP_BANNED,
            reason: "IP temporariamente banido pelo Anti-Cheat SixM".into(),
        }
        .encode();
        let _ = socket.send_to(&kick, src);
        return;
    }

    if !ac.check_rate_limit(src) {
        return;
    }

    match pkt {
        Packet::Hello {
            player_name,
            host_name,
            proxy_sha256,
            module_flags,
            ..
        } => {
            if let Some(existing) = players.get_mut(&src) {
                existing.last_seen = Instant::now();
                let welcome = Packet::Welcome {
                    player_id: existing.id,
                    tick_rate: cfg.tick_rate,
                    world_hour: *world_hour,
                    world_minute: *world_minute,
                    weather_id: *weather_id,
                    server_name: cfg.server_name.clone(),
                }
                .encode();
                let _ = socket.send_to(&welcome, src);
                return;
            }

            if players.len() >= cfg.max_players {
                return;
            }

            if ac.cfg.enabled {
                match ac.start_challenge(src, player_name, host_name, &proxy_sha256, module_flags) {
                    Ok(nonce) => {
                        let ch = Packet::Challenge { nonce }.encode();
                        let _ = socket.send_to(&ch, src);
                    }
                    Err((code, reason)) => {
                        println!("[SixM-AC] Rejeitado {} (code={}): {}", src, code, reason);
                        let kick = Packet::Kick { code, reason }.encode();
                        let _ = socket.send_to(&kick, src);
                    }
                }
            } else {
                admit_player(
                    socket,
                    src,
                    player_name,
                    host_name,
                    proxy_sha256,
                    players,
                    next_id,
                    cfg,
                    *world_hour,
                    *world_minute,
                    *weather_id,
                );
            }
        }
        Packet::ChallengeResponse {
            proof,
            proxy_sha256,
            module_flags,
        } => {
            if players.contains_key(&src) {
                return;
            }
            match ac.verify_challenge(src, &proof, &proxy_sha256, module_flags) {
                Ok((player_name, host_name, clean_hash)) => {
                    admit_player(
                        socket,
                        src,
                        player_name,
                        host_name,
                        clean_hash,
                        players,
                        next_id,
                        cfg,
                        *world_hour,
                        *world_minute,
                        *weather_id,
                    );
                }
                Err((code, reason)) => {
                    println!("[SixM-AC] Challenge falhou {} (code={}): {}", src, code, reason);
                    let kick = Packet::Kick { code, reason }.encode();
                    let _ = socket.send_to(&kick, src);
                }
            }
        }
        Packet::PlayerState { seq, motion } => {
            let mut kick_info: Option<(u16, String)> = None;
            if let Some(p) = players.get_mut(&src) {
                p.last_seen = Instant::now();
                if seq >= p.last_seq || p.last_seq.wrapping_sub(seq) > 1000 {
                    match ac.validate_motion(&mut p.ac, &motion) {
                        Ok(()) => {
                            p.last_seq = seq;
                            p.motion = motion;
                        }
                        Err((code, reason, should_kick)) => {
                            println!(
                                "[SixM-AC] Alerta {} (id={}, strikes={}): {}",
                                p.name, p.id, p.ac.violations, reason
                            );
                            if should_kick {
                                kick_info = Some((code, reason));
                            }
                        }
                    }
                }
            }

            if let Some((code, reason)) = kick_info {
                if let Some(removed) = players.remove(&src) {
                    println!(
                        "[SixM-AC] KICK {} (id={}, code={}): {}",
                        removed.name, removed.id, code, reason
                    );
                    let kick = Packet::Kick { code, reason }.encode();
                    let _ = socket.send_to(&kick, src);
                    ac.ban_ip(src.ip());
                    let leave = Packet::PlayerLeave {
                        player_id: removed.id,
                    }
                    .encode();
                    for other_addr in players.keys() {
                        let _ = socket.send_to(&leave, other_addr);
                    }
                }
            }
        }
        Packet::ChatMessage { text, .. } => {
            let clean = text.trim().to_string();
            if clean.is_empty() { return; }
            if let Some(p) = players.get_mut(&src) {
                p.last_seen = Instant::now();
            } else {
                return;
            }

            if clean.starts_with('/') {
                commands::handle_command(
                    socket,
                    src,
                    &clean,
                    players,
                    ac,
                    cfg,
                    world_hour,
                    world_minute,
                    weather_id,
                );
                return;
            }

            if let Some(p) = players.get(&src) {
                let msg = Packet::ChatMessage {
                    sender_id: p.id,
                    sender_name: p.name.clone(),
                    text: clean.clone(),
                };
                println!("[Chat] {}: {}", p.name, clean);
                let bytes = msg.encode();
                for addr in players.keys() {
                    let _ = socket.send_to(&bytes, addr);
                }
            }
        }
        Packet::DamageEvent { target_id, damage, .. } => {
            if !cfg.pvp_enabled || damage == 0 || damage > cfg.max_damage_per_hit {
                return;
            }
            let Some((att_id, att_name, att_pos, att_dead)) = players
                .get(&src)
                .map(|p| (p.id, p.name.clone(), (p.motion.x, p.motion.y, p.motion.z), p.is_dead))
            else {
                return;
            };
            if att_dead || att_id == target_id {
                return;
            }

            let target_info = players
                .iter()
                .find(|(_, p)| p.id == target_id)
                .map(|(a, p)| (*a, p.name.clone(), (p.motion.x, p.motion.y, p.motion.z), p.is_dead));
            let Some((t_addr, t_name, t_pos, t_dead)) = target_info else {
                return;
            };
            if t_dead {
                return;
            }

            // Anti-Cheat de combate: bloqueia kill-all fora de alcance (> max_combat_range_m)
            let dx = t_pos.0 - att_pos.0;
            let dy = t_pos.1 - att_pos.1;
            let dz = t_pos.2 - att_pos.2;
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist > cfg.max_combat_range_m {
                println!(
                    "[SixM-AC] Dano rejeitado de {} para {} (distancia {:.1}m > {:.1}m)",
                    att_name, t_name, dist, cfg.max_combat_range_m
                );
                return;
            }

            let (new_hp, died) = if let Some(tp) = players.get_mut(&t_addr) {
                tp.hp = tp.hp.saturating_sub(damage);
                tp.motion.health = tp.hp;
                if tp.hp == 0 {
                    tp.is_dead = true;
                    tp.motion.flags |= FLAG_DEAD;
                }
                (tp.hp, tp.is_dead)
            } else {
                return;
            };

            let upd = Packet::HealthUpdate {
                player_id: target_id,
                new_health: new_hp,
                attacker_id: att_id,
                is_dead: died,
            }
            .encode();
            for addr in players.keys() {
                let _ = socket.send_to(&upd, addr);
            }

            if died {
                let feed = Packet::ChatMessage {
                    sender_id: 0,
                    sender_name: "Combate".into(),
                    text: format!("{} eliminou {}!", att_name, t_name),
                }
                .encode();
                for addr in players.keys() {
                    let _ = socket.send_to(&feed, addr);
                }
            }
        }
        Packet::RespawnRequest => {
            if let Some(p) = players.get_mut(&src) {
                p.last_seen = Instant::now();
                p.hp = 100;
                p.is_dead = false;
                p.motion.health = 100;
                p.motion.flags &= !FLAG_DEAD;
                let pid = p.id;
                let upd = Packet::HealthUpdate {
                    player_id: pid,
                    new_health: 100,
                    attacker_id: 0,
                    is_dead: false,
                }
                .encode();
                for addr in players.keys() {
                    let _ = socket.send_to(&upd, addr);
                }
            }
        }
        Packet::Ping { timestamp_ms } => {
            if let Some(p) = players.get_mut(&src) {
                p.last_seen = Instant::now();
            }
            let pong = Packet::Pong { timestamp_ms }.encode();
            let _ = socket.send_to(&pong, src);
        }
        Packet::Disconnect => {
            if let Some(removed) = players.remove(&src) {
                println!("[SixM] Leave: {} (id={})", removed.name, removed.id);
                let leave = Packet::PlayerLeave { player_id: removed.id }.encode();
                for other_addr in players.keys() {
                    let _ = socket.send_to(&leave, other_addr);
                }
            }
        }
        _ => {}
    }
}

fn heartbeat_loop(cfg: ServerConfig, online_count: Arc<AtomicUsize>, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::Relaxed) {
        let players = online_count.load(Ordering::Relaxed);
        let payload = format!(
            "{{\"server_key\":\"{}\",\"players_online\":{},\"max_players\":{},\"udp_endpoint\":\"{}\",\"manifest_url\":\"{}\"}}",
            cfg.server_key.replace('"', ""),
            players,
            cfg.max_players,
            cfg.public_udp.replace('"', ""),
            cfg.manifest_url.replace('"', "")
        );

        let _ = std::process::Command::new("curl")
            .args([
                "-sS",
                "-m", "8",
                "-X", "POST",
                "-H", "Content-Type: application/json",
                "-d", &payload,
                &cfg.master_url,
            ])
            .output();

        for _ in 0..300 {
            if stop.load(Ordering::Relaxed) { break; }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
