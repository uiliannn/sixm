//! SixM M9 — Built-in RP Commands, Authoritative Economy & Admin Moderation
//!
//! Todos os comandos começam com `/` no chat:
//! - Jogadores: /help, /players, /me <acao>, /ooc <msg>, /cash, /pay <id> <valor>, /respawn
//! - Admin:     /admin <senha>, /time <h> <m>, /weather <id>, /say <msg>, /kick <id> [motivo], /ban <id> [motivo]

use std::collections::HashMap;
use std::net::{SocketAddr, UdpSocket};

use sixm_protocol::{Packet, FLAG_DEAD};

use crate::{AntiCheatEngine, ConnectedPlayer, ServerConfig};

fn send_sys(socket: &UdpSocket, dst: SocketAddr, text: &str) {
    let pkt = Packet::ChatMessage {
        sender_id: 0,
        sender_name: "Servidor".into(),
        text: text.to_string(),
    }
    .encode();
    let _ = socket.send_to(&pkt, dst);
}

fn broadcast_sys(socket: &UdpSocket, players: &HashMap<SocketAddr, ConnectedPlayer>, sender: &str, text: &str) {
    let pkt = Packet::ChatMessage {
        sender_id: 0,
        sender_name: sender.into(),
        text: text.to_string(),
    }
    .encode();
    for addr in players.keys() {
        let _ = socket.send_to(&pkt, addr);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn handle_command(
    socket: &UdpSocket,
    src: SocketAddr,
    raw_cmd: &str,
    players: &mut HashMap<SocketAddr, ConnectedPlayer>,
    ac: &mut AntiCheatEngine,
    cfg: &ServerConfig,
    world_hour: &mut u8,
    world_minute: &mut u8,
    weather_id: &mut u8,
) {
    let mut parts = raw_cmd.trim().splitn(2, ' ');
    let cmd = parts.next().unwrap_or("").to_ascii_lowercase();
    let arg = parts.next().unwrap_or("").trim();

    let Some((sender_id, sender_name, is_admin, sender_cash)) = players
        .get(&src)
        .map(|p| (p.id, p.name.clone(), p.is_admin, p.cash))
    else {
        return;
    };

    match cmd.as_str() {
        "/help" => {
            send_sys(
                socket,
                src,
                "Comandos: /players, /me <acao>, /ooc <msg>, /cash, /pay <id> <valor>, /respawn",
            );
            if is_admin {
                send_sys(
                    socket,
                    src,
                    "Admin: /time <h> <m>, /weather <id>, /say <msg>, /kick <id> [motivo], /ban <id> [motivo]",
                );
            }
        }
        "/players" => {
            let list: Vec<String> = players
                .values()
                .map(|p| format!("#{} {}", p.id, p.name))
                .collect();
            send_sys(
                socket,
                src,
                &format!("Online ({}/{}): {}", players.len(), cfg.max_players, list.join(", ")),
            );
        }
        "/me" => {
            if arg.is_empty() {
                send_sys(socket, src, "Uso: /me <acao>");
                return;
            }
            broadcast_sys(socket, players, "RP", &format!("* {} {}", sender_name, arg));
        }
        "/ooc" => {
            if arg.is_empty() {
                send_sys(socket, src, "Uso: /ooc <mensagem>");
                return;
            }
            broadcast_sys(
                socket,
                players,
                "OOC",
                &format!("{}: {}", sender_name, arg),
            );
        }
        "/cash" | "/dinheiro" => {
            send_sys(socket, src, &format!("Saldo atual: ${}", sender_cash));
        }
        "/pay" | "/pagar" => {
            let mut toks = arg.split_whitespace();
            let target_id = toks.next().and_then(|s| s.parse::<u32>().ok());
            let amount = toks.next().and_then(|s| s.parse::<i64>().ok());
            let (Some(tid), Some(amt)) = (target_id, amount) else {
                send_sys(socket, src, "Uso: /pay <id> <valor>");
                return;
            };
            if amt <= 0 {
                send_sys(socket, src, "Valor deve ser maior que zero.");
                return;
            }
            if tid == sender_id {
                send_sys(socket, src, "Voce nao pode transferir para si mesmo.");
                return;
            }
            if sender_cash < amt {
                send_sys(socket, src, &format!("Saldo insuficiente (voce tem ${}).", sender_cash));
                return;
            }
            let target_addr = players
                .iter()
                .find(|(_, p)| p.id == tid)
                .map(|(a, p)| (*a, p.name.clone()));
            let Some((t_addr, t_name)) = target_addr else {
                send_sys(socket, src, &format!("Jogador #{} nao encontrado.", tid));
                return;
            };

            if let Some(me) = players.get_mut(&src) {
                me.cash -= amt;
            }
            if let Some(them) = players.get_mut(&t_addr) {
                them.cash = them.cash.saturating_add(amt);
            }
            send_sys(socket, src, &format!("Voce enviou ${} para {} (#{}).", amt, t_name, tid));
            send_sys(socket, t_addr, &format!("Voce recebeu ${} de {} (#{}).", amt, sender_name, sender_id));
        }
        "/respawn" => {
            if let Some(me) = players.get_mut(&src) {
                me.hp = 100;
                me.is_dead = false;
                me.motion.health = 100;
                me.motion.flags &= !FLAG_DEAD;
            }
            let upd = Packet::HealthUpdate {
                player_id: sender_id,
                new_health: 100,
                attacker_id: 0,
                is_dead: false,
            }
            .encode();
            for addr in players.keys() {
                let _ = socket.send_to(&upd, addr);
            }
            send_sys(socket, src, "Respawn concluido (HP: 100).");
        }
        "/admin" => {
            if cfg.admin_password.is_empty() {
                send_sys(socket, src, "Admin remoto desabilitado em server.cfg.");
                return;
            }
            if arg == cfg.admin_password {
                if let Some(me) = players.get_mut(&src) {
                    me.is_admin = true;
                }
                send_sys(socket, src, "Autenticado como Admin! Use /help para ver comandos.");
            } else {
                send_sys(socket, src, "Senha de admin incorreta.");
            }
        }
        "/time" => {
            if !is_admin {
                send_sys(socket, src, "Apenas admins podem usar /time.");
                return;
            }
            let mut toks = arg.split_whitespace();
            let h = toks.next().and_then(|s| s.parse::<u8>().ok());
            let m = toks.next().and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
            if let Some(hour) = h {
                *world_hour = hour % 24;
                *world_minute = m % 60;
                broadcast_sys(
                    socket,
                    players,
                    "Servidor",
                    &format!("Horario alterado para {:02}:{:02} por {}.", *world_hour, *world_minute, sender_name),
                );
            } else {
                send_sys(socket, src, "Uso: /time <hora 0-23> [min 0-59]");
            }
        }
        "/weather" => {
            if !is_admin {
                send_sys(socket, src, "Apenas admins podem usar /weather.");
                return;
            }
            if let Ok(w) = arg.parse::<u8>() {
                *weather_id = w;
                broadcast_sys(
                    socket,
                    players,
                    "Servidor",
                    &format!("Clima alterado para ID {} por {}.", w, sender_name),
                );
            } else {
                send_sys(socket, src, "Uso: /weather <id 0-15>");
            }
        }
        "/say" => {
            if !is_admin {
                send_sys(socket, src, "Apenas admins podem usar /say.");
                return;
            }
            if !arg.is_empty() {
                broadcast_sys(socket, players, "Anuncio", arg);
            }
        }
        "/kick" | "/ban" => {
            if !is_admin {
                send_sys(socket, src, "Apenas admins podem moderar jogadores.");
                return;
            }
            let mut toks = arg.splitn(2, ' ');
            let Some(tid) = toks.next().and_then(|s| s.parse::<u32>().ok()) else {
                send_sys(socket, src, "Uso: /kick <id> [motivo] ou /ban <id> [motivo]");
                return;
            };
            let reason = toks.next().map(|s| s.trim()).filter(|s| !s.is_empty()).unwrap_or("Removido por admin");
            let found = players.iter().find(|(_, p)| p.id == tid).map(|(a, _)| *a);
            if let Some(t_addr) = found {
                if let Some(removed) = players.remove(&t_addr) {
                    let kick = Packet::Kick {
                        code: 1099,
                        reason: reason.to_string(),
                    }
                    .encode();
                    let _ = socket.send_to(&kick, t_addr);
                    if cmd == "/ban" {
                        ac.ban_ip(t_addr.ip());
                    }
                    let leave = Packet::PlayerLeave { player_id: removed.id }.encode();
                    for other in players.keys() {
                        let _ = socket.send_to(&leave, other);
                    }
                    broadcast_sys(
                        socket,
                        players,
                        "Moderacao",
                        &format!("{} foi {} por {}: {}", removed.name, if cmd == "/ban" { "banido" } else { "expulso" }, sender_name, reason),
                    );
                }
            } else {
                send_sys(socket, src, &format!("Jogador #{} nao encontrado.", tid));
            }
        }
        _ => {
            send_sys(socket, src, &format!("Comando desconhecido '{}'. Digite /help.", cmd));
        }
    }
}
