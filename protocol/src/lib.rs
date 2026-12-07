//! SixM Binary UDP Wire Protocol (v1)
//! Zero-dependency, little-endian, fork-agnostic multiplayer protocol.

pub mod crypto;
pub use crypto::{compute_challenge_proof, sha256, sha256_hex};

pub const MAGIC: [u8; 4] = *b"SXM1";
pub const PROTOCOL_VERSION: u8 = 4;
pub const MAX_PACKET_SIZE: usize = 1400;

// PlayerMotion flags (M6 + M8 posturas)
pub const FLAG_IN_VEHICLE: u16 = 1 << 0;
pub const FLAG_SPRINTING: u16 = 1 << 1;
pub const FLAG_AIMING: u16 = 1 << 2;
pub const FLAG_SHOOTING: u16 = 1 << 3;
pub const FLAG_DEAD: u16 = 1 << 4;

// Anti-Cheat module integrity flags reported by client proxy
pub const AC_FLAG_SUSPICIOUS_DLL: u32 = 1 << 0;
pub const AC_FLAG_DEBUGGER: u32 = 1 << 1;
pub const AC_FLAG_MOD_FILE_PRESENT: u32 = 1 << 2;

// Structured Anti-Cheat Kick codes
pub const KICK_INVALID_PROXY: u16 = 1001;
pub const KICK_CHEAT_MODULE: u16 = 1002;
pub const KICK_SPEED_TELEPORT: u16 = 1003;
pub const KICK_INVALID_HEALTH: u16 = 1004;
pub const KICK_PACKET_FLOOD: u16 = 1005;
pub const KICK_CHALLENGE_FAILED: u16 = 1006;
pub const KICK_TEMP_BANNED: u16 = 1007;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PacketType {
    Hello = 0x01,
    Welcome = 0x02,
    PlayerJoin = 0x03,
    PlayerLeave = 0x04,
    PlayerState = 0x05,
    WorldSnapshot = 0x06,
    ChatMessage = 0x07,
    Ping = 0x08,
    Pong = 0x09,
    Disconnect = 0x0A,
    Challenge = 0x0B,
    ChallengeResponse = 0x0C,
    Kick = 0x0D,
    DamageEvent = 0x0E,
    HealthUpdate = 0x0F,
    RespawnRequest = 0x10,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerMotion {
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
}

impl Default for PlayerMotion {
    fn default() -> Self {
        Self {
            x: 0.0, y: 0.0, z: 0.0, heading: 0.0,
            vx: 0.0, vy: 0.0, vz: 0.0,
            health: 100, flags: 0,
            model_hash: 0,
            veh_model_hash: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemotePlayerSnapshot {
    pub player_id: u32,
    pub motion: PlayerMotion,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Packet {
    Hello {
        player_name: String,
        host_name: String,
        game_build: String,
        proxy_sha256: String,
        module_flags: u32,
    },
    Welcome {
        player_id: u32,
        tick_rate: u8,
        world_hour: u8,
        world_minute: u8,
        weather_id: u8,
        server_name: String,
    },
    PlayerJoin {
        player_id: u32,
        player_name: String,
    },
    PlayerLeave {
        player_id: u32,
    },
    PlayerState {
        seq: u32,
        motion: PlayerMotion,
    },
    WorldSnapshot {
        server_tick: u32,
        world_hour: u8,
        world_minute: u8,
        weather_id: u8,
        players: Vec<RemotePlayerSnapshot>,
    },
    ChatMessage {
        sender_id: u32,
        sender_name: String,
        text: String,
    },
    Ping {
        timestamp_ms: u64,
    },
    Pong {
        timestamp_ms: u64,
    },
    Disconnect,
    Challenge {
        nonce: [u8; 16],
    },
    ChallengeResponse {
        proof: [u8; 32],
        proxy_sha256: String,
        module_flags: u32,
    },
    Kick {
        code: u16,
        reason: String,
    },
    DamageEvent {
        target_id: u32,
        damage: u16,
        weapon_hash: u32,
    },
    HealthUpdate {
        player_id: u32,
        new_health: u16,
        attacker_id: u32,
        is_dead: bool,
    },
    RespawnRequest,
}

fn write_str(buf: &mut Vec<u8>, s: &str, max_len: usize) {
    let bytes = s.as_bytes();
    let len = bytes.len().min(max_len).min(u16::MAX as usize);
    buf.extend_from_slice(&(len as u16).to_le_bytes());
    buf.extend_from_slice(&bytes[..len]);
}

fn read_str(data: &[u8], pos: &mut usize) -> Option<String> {
    if *pos + 2 > data.len() { return None; }
    let len = u16::from_le_bytes([data[*pos], data[*pos + 1]]) as usize;
    *pos += 2;
    if *pos + len > data.len() { return None; }
    let s = String::from_utf8_lossy(&data[*pos..*pos + len]).into_owned();
    *pos += len;
    Some(s)
}

fn write_u32(buf: &mut Vec<u8>, v: u32) { buf.extend_from_slice(&v.to_le_bytes()); }
fn write_u64(buf: &mut Vec<u8>, v: u64) { buf.extend_from_slice(&v.to_le_bytes()); }
fn write_u16(buf: &mut Vec<u8>, v: u16) { buf.extend_from_slice(&v.to_le_bytes()); }
fn write_f32(buf: &mut Vec<u8>, v: f32) { buf.extend_from_slice(&v.to_le_bytes()); }

fn read_u8(data: &[u8], pos: &mut usize) -> Option<u8> {
    if *pos + 1 > data.len() { return None; }
    let v = data[*pos];
    *pos += 1;
    Some(v)
}

fn read_u16(data: &[u8], pos: &mut usize) -> Option<u16> {
    if *pos + 2 > data.len() { return None; }
    let v = u16::from_le_bytes([data[*pos], data[*pos + 1]]);
    *pos += 2;
    Some(v)
}

fn read_u32(data: &[u8], pos: &mut usize) -> Option<u32> {
    if *pos + 4 > data.len() { return None; }
    let v = u32::from_le_bytes([data[*pos], data[*pos + 1], data[*pos + 2], data[*pos + 3]]);
    *pos += 4;
    Some(v)
}

fn read_u64(data: &[u8], pos: &mut usize) -> Option<u64> {
    if *pos + 8 > data.len() { return None; }
    let mut arr = [0u8; 8];
    arr.copy_from_slice(&data[*pos..*pos + 8]);
    *pos += 8;
    Some(u64::from_le_bytes(arr))
}

fn read_f32(data: &[u8], pos: &mut usize) -> Option<f32> {
    if *pos + 4 > data.len() { return None; }
    let v = f32::from_le_bytes([data[*pos], data[*pos + 1], data[*pos + 2], data[*pos + 3]]);
    *pos += 4;
    Some(v)
}

fn write_motion(buf: &mut Vec<u8>, m: &PlayerMotion) {
    write_f32(buf, m.x);
    write_f32(buf, m.y);
    write_f32(buf, m.z);
    write_f32(buf, m.heading);
    write_f32(buf, m.vx);
    write_f32(buf, m.vy);
    write_f32(buf, m.vz);
    write_u16(buf, m.health);
    write_u16(buf, m.flags);
    write_u64(buf, m.model_hash);
    write_u64(buf, m.veh_model_hash);
}

fn read_motion(data: &[u8], pos: &mut usize) -> Option<PlayerMotion> {
    Some(PlayerMotion {
        x: read_f32(data, pos)?,
        y: read_f32(data, pos)?,
        z: read_f32(data, pos)?,
        heading: read_f32(data, pos)?,
        vx: read_f32(data, pos)?,
        vy: read_f32(data, pos)?,
        vz: read_f32(data, pos)?,
        health: read_u16(data, pos)?,
        flags: read_u16(data, pos)?,
        model_hash: read_u64(data, pos)?,
        veh_model_hash: read_u64(data, pos)?,
    })
}

impl Packet {
    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(64);
        buf.extend_from_slice(&MAGIC);
        buf.push(PROTOCOL_VERSION);

        match self {
            Packet::Hello { player_name, host_name, game_build, proxy_sha256, module_flags } => {
                buf.push(PacketType::Hello as u8);
                write_str(&mut buf, player_name, 32);
                write_str(&mut buf, host_name, 64);
                write_str(&mut buf, game_build, 64);
                write_str(&mut buf, proxy_sha256, 64);
                write_u32(&mut buf, *module_flags);
            }
            Packet::Welcome { player_id, tick_rate, world_hour, world_minute, weather_id, server_name } => {
                buf.push(PacketType::Welcome as u8);
                write_u32(&mut buf, *player_id);
                buf.push(*tick_rate);
                buf.push(*world_hour);
                buf.push(*world_minute);
                buf.push(*weather_id);
                write_str(&mut buf, server_name, 128);
            }
            Packet::PlayerJoin { player_id, player_name } => {
                buf.push(PacketType::PlayerJoin as u8);
                write_u32(&mut buf, *player_id);
                write_str(&mut buf, player_name, 32);
            }
            Packet::PlayerLeave { player_id } => {
                buf.push(PacketType::PlayerLeave as u8);
                write_u32(&mut buf, *player_id);
            }
            Packet::PlayerState { seq, motion } => {
                buf.push(PacketType::PlayerState as u8);
                write_u32(&mut buf, *seq);
                write_motion(&mut buf, motion);
            }
            Packet::WorldSnapshot { server_tick, world_hour, world_minute, weather_id, players } => {
                buf.push(PacketType::WorldSnapshot as u8);
                write_u32(&mut buf, *server_tick);
                buf.push(*world_hour);
                buf.push(*world_minute);
                buf.push(*weather_id);
                let count = players.len().min(32) as u16;
                write_u16(&mut buf, count);
                for p in players.iter().take(count as usize) {
                    write_u32(&mut buf, p.player_id);
                    write_motion(&mut buf, &p.motion);
                }
            }
            Packet::ChatMessage { sender_id, sender_name, text } => {
                buf.push(PacketType::ChatMessage as u8);
                write_u32(&mut buf, *sender_id);
                write_str(&mut buf, sender_name, 32);
                write_str(&mut buf, text, 240);
            }
            Packet::Ping { timestamp_ms } => {
                buf.push(PacketType::Ping as u8);
                write_u64(&mut buf, *timestamp_ms);
            }
            Packet::Pong { timestamp_ms } => {
                buf.push(PacketType::Pong as u8);
                write_u64(&mut buf, *timestamp_ms);
            }
            Packet::Disconnect => {
                buf.push(PacketType::Disconnect as u8);
            }
            Packet::Challenge { nonce } => {
                buf.push(PacketType::Challenge as u8);
                buf.extend_from_slice(nonce);
            }
            Packet::ChallengeResponse { proof, proxy_sha256, module_flags } => {
                buf.push(PacketType::ChallengeResponse as u8);
                buf.extend_from_slice(proof);
                write_str(&mut buf, proxy_sha256, 64);
                write_u32(&mut buf, *module_flags);
            }
            Packet::Kick { code, reason } => {
                buf.push(PacketType::Kick as u8);
                write_u16(&mut buf, *code);
                write_str(&mut buf, reason, 160);
            }
            Packet::DamageEvent { target_id, damage, weapon_hash } => {
                buf.push(PacketType::DamageEvent as u8);
                write_u32(&mut buf, *target_id);
                write_u16(&mut buf, *damage);
                write_u32(&mut buf, *weapon_hash);
            }
            Packet::HealthUpdate { player_id, new_health, attacker_id, is_dead } => {
                buf.push(PacketType::HealthUpdate as u8);
                write_u32(&mut buf, *player_id);
                write_u16(&mut buf, *new_health);
                write_u32(&mut buf, *attacker_id);
                buf.push(if *is_dead { 1 } else { 0 });
            }
            Packet::RespawnRequest => {
                buf.push(PacketType::RespawnRequest as u8);
            }
        }
        buf
    }

    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() < 6 || data[0..4] != MAGIC || data[4] != PROTOCOL_VERSION {
            return None;
        }
        let kind = data[5];
        let mut pos = 6;

        match kind {
            0x01 => Some(Packet::Hello {
                player_name: read_str(data, &mut pos)?,
                host_name: read_str(data, &mut pos)?,
                game_build: read_str(data, &mut pos)?,
                proxy_sha256: read_str(data, &mut pos)?,
                module_flags: read_u32(data, &mut pos)?,
            }),
            0x02 => Some(Packet::Welcome {
                player_id: read_u32(data, &mut pos)?,
                tick_rate: read_u8(data, &mut pos)?,
                world_hour: read_u8(data, &mut pos)?,
                world_minute: read_u8(data, &mut pos)?,
                weather_id: read_u8(data, &mut pos)?,
                server_name: read_str(data, &mut pos)?,
            }),
            0x03 => Some(Packet::PlayerJoin {
                player_id: read_u32(data, &mut pos)?,
                player_name: read_str(data, &mut pos)?,
            }),
            0x04 => Some(Packet::PlayerLeave {
                player_id: read_u32(data, &mut pos)?,
            }),
            0x05 => Some(Packet::PlayerState {
                seq: read_u32(data, &mut pos)?,
                motion: read_motion(data, &mut pos)?,
            }),
            0x06 => {
                let server_tick = read_u32(data, &mut pos)?;
                let world_hour = read_u8(data, &mut pos)?;
                let world_minute = read_u8(data, &mut pos)?;
                let weather_id = read_u8(data, &mut pos)?;
                let count = read_u16(data, &mut pos)? as usize;
                let mut players = Vec::with_capacity(count.min(64));
                for _ in 0..count {
                    let player_id = read_u32(data, &mut pos)?;
                    let motion = read_motion(data, &mut pos)?;
                    players.push(RemotePlayerSnapshot { player_id, motion });
                }
                Some(Packet::WorldSnapshot {
                    server_tick, world_hour, world_minute, weather_id, players,
                })
            }
            0x07 => Some(Packet::ChatMessage {
                sender_id: read_u32(data, &mut pos)?,
                sender_name: read_str(data, &mut pos)?,
                text: read_str(data, &mut pos)?,
            }),
            0x08 => Some(Packet::Ping { timestamp_ms: read_u64(data, &mut pos)? }),
            0x09 => Some(Packet::Pong { timestamp_ms: read_u64(data, &mut pos)? }),
            0x0A => Some(Packet::Disconnect),
            0x0B => {
                if pos + 16 > data.len() { return None; }
                let mut nonce = [0u8; 16];
                nonce.copy_from_slice(&data[pos..pos + 16]);
                Some(Packet::Challenge { nonce })
            }
            0x0C => {
                if pos + 32 > data.len() { return None; }
                let mut proof = [0u8; 32];
                proof.copy_from_slice(&data[pos..pos + 32]);
                pos += 32;
                Some(Packet::ChallengeResponse {
                    proof,
                    proxy_sha256: read_str(data, &mut pos)?,
                    module_flags: read_u32(data, &mut pos)?,
                })
            }
            0x0D => Some(Packet::Kick {
                code: read_u16(data, &mut pos)?,
                reason: read_str(data, &mut pos)?,
            }),
            0x0E => Some(Packet::DamageEvent {
                target_id: read_u32(data, &mut pos)?,
                damage: read_u16(data, &mut pos)?,
                weapon_hash: read_u32(data, &mut pos)?,
            }),
            0x0F => Some(Packet::HealthUpdate {
                player_id: read_u32(data, &mut pos)?,
                new_health: read_u16(data, &mut pos)?,
                attacker_id: read_u32(data, &mut pos)?,
                is_dead: read_u8(data, &mut pos)? != 0,
            }),
            0x10 => Some(Packet::RespawnRequest),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_all_packets() {
        let cases = vec![
            Packet::Hello {
                player_name: "Uilian".into(),
                host_name: "vtbr 0.3.0".into(),
                game_build: "1.0.2.1".into(),
                proxy_sha256: "e38d9870fca9c3ae6dfa8418de24e922be5fbd3e55542a3bd6531377b526dc32".into(),
                module_flags: 0,
            },
            Packet::Welcome { player_id: 7, tick_rate: 20, world_hour: 18, world_minute: 45, weather_id: 2, server_name: "SixM BR".into() },
            Packet::PlayerJoin { player_id: 8, player_name: "Amigo".into() },
            Packet::PlayerLeave { player_id: 8 },
            Packet::PlayerState { seq: 42, motion: PlayerMotion { x: 100.5, y: -200.25, z: 12.0, heading: 1.57, vx: 1.0, vy: 2.0, vz: 0.0, health: 100, flags: FLAG_IN_VEHICLE, model_hash: 0x95460bfdb3907738, veh_model_hash: 0x1122334455667788 } },
            Packet::WorldSnapshot {
                server_tick: 999, world_hour: 12, world_minute: 30, weather_id: 1,
                players: vec![RemotePlayerSnapshot { player_id: 7, motion: PlayerMotion { x: 1.0, y: 2.0, z: 3.0, heading: 0.5, vx: 0.0, vy: 0.0, vz: 0.0, health: 95, flags: 1, model_hash: 0x95460bfdb3907738, veh_model_hash: 0 } }],
            },
            Packet::ChatMessage { sender_id: 7, sender_name: "Uilian".into(), text: "salve vice city!".into() },
            Packet::Ping { timestamp_ms: 123456789 },
            Packet::Pong { timestamp_ms: 123456789 },
            Packet::Disconnect,
            Packet::Challenge { nonce: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16] },
            Packet::ChallengeResponse {
                proof: [0xAB; 32],
                proxy_sha256: "e38d9870fca9c3ae6dfa8418de24e922be5fbd3e55542a3bd6531377b526dc32".into(),
                module_flags: 0,
            },
            Packet::Kick { code: KICK_INVALID_PROXY, reason: "Proxy DLL modificado".into() },
            Packet::DamageEvent { target_id: 2, damage: 35, weapon_hash: 0x1B06D571 },
            Packet::HealthUpdate { player_id: 2, new_health: 65, attacker_id: 1, is_dead: false },
            Packet::RespawnRequest,
        ];

        for pkt in cases {
            let bytes = pkt.encode();
            let dec = Packet::decode(&bytes).expect("decode failed");
            assert_eq!(pkt, dec);
        }
    }
}
