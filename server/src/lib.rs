//! SixM Dedicated Server Core Engine (UDP 20 Hz, Anti-Cheat v1, zero external deps)

pub mod anticheat;
pub use anticheat::{AntiCheatConfig, AntiCheatEngine, PlayerAcState};

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sixm_protocol::{
    Packet, PlayerMotion, RemotePlayerSnapshot, KICK_TEMP_BANNED, MAX_PACKET_SIZE,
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
    pub anticheat: AntiCheatConfig,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind_addr: "0.0.0.0:30120".into(),
            server_name: "SixM Dedicated Server".into(),
            max_players: 32,
            tick_rate: 20,
            start_hour: 16,
            start_minute: 30,
            weather_id: 0,
            master_url: "https://sixm.uilian.cloud/api.php?action=heartbeat".into(),
            server_key: String::new(),
            public_udp: String::new(),
            manifest_url: String::new(),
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

struct ConnectedPlayer {
    id: u32,
    name: String,
    host_name: String,
    motion: PlayerMotion,
    last_seq: u32,
    last_seen: Instant,
    ac: PlayerAcState,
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
    let weather_id = cfg.weather_id;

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
                            world_hour,
                            world_minute,
                            weather_id,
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

            // Broadcast WorldSnapshot para cada jogador (excluindo o proprio id)
            if !players.is_empty() {
                let all_snaps: Vec<RemotePlayerSnapshot> = players
                    .values()
                    .map(|p| RemotePlayerSnapshot {
                        player_id: p.id,
                        motion: p.motion,
                    })
                    .collect();

                for (addr, me) in &players {
                    let others: Vec<RemotePlayerSnapshot> = all_snaps
                        .iter()
                        .filter(|s| s.player_id != me.id)
                        .cloned()
                        .collect();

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
    world_hour: u8,
    world_minute: u8,
    weather_id: u8,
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
                    world_hour,
                    world_minute,
                    weather_id,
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
                    world_hour,
                    world_minute,
                    weather_id,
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
                        world_hour,
                        world_minute,
                        weather_id,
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
            if let Some(p) = players.get_mut(&src) {
                p.last_seen = Instant::now();
                let clean = text.trim();
                if clean.is_empty() { return; }
                let msg = Packet::ChatMessage {
                    sender_id: p.id,
                    sender_name: p.name.clone(),
                    text: clean.to_string(),
                };
                println!("[Chat] {}: {}", p.name, clean);
                let bytes = msg.encode();
                for addr in players.keys() {
                    let _ = socket.send_to(&bytes, addr);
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
