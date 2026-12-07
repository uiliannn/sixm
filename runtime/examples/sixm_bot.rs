//! SixM Simulated 2nd Player Bot (para testar Tab, Chat, Nametags 3D e Avatar Remoto em 1 PC)
//!
//! Uso: cargo run --release -p sixm-client --example sixm_bot -- 127.0.0.1:30120 ViceBot <proxy_sha256>

use std::time::{Duration, Instant};
use sixm_client::SixMClient;
use sixm_protocol::PlayerMotion;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let endpoint = args.get(1).map(|s| s.as_str()).unwrap_or("127.0.0.1:30120");
    let bot_name = args.get(2).map(|s| s.as_str()).unwrap_or("ViceBot");
    let proxy_sha = args
        .get(3)
        .map(|s| s.as_str())
        .unwrap_or("f94b5ec8c57db23b79fc3b926935fae4993a47429277c7b3bbf766e92f3047af");

    println!("[ViceBot] Conectando em {} como '{}' (fork=larp-amd 1.1)...", endpoint, bot_name);
    let client = SixMClient::connect_with_integrity(
        endpoint,
        bot_name,
        "larp-amd 1.1",
        "1.0.2.1",
        proxy_sha,
        0,
    )
    .expect("falha ao criar socket UDP");

    for _ in 0..80 {
        if client.is_connected() {
            break;
        }
        if let Some((code, reason)) = client.kick_info() {
            eprintln!("[ViceBot] Rejeitado pelo Anti-Cheat ({}): {}", code, reason);
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    if !client.is_connected() {
        eprintln!("[ViceBot] Timeout aguardando Welcome do servidor.");
        return;
    }

    println!("[{}] Conectado! player_id={}", bot_name, client.local_player_id());
    client.send_chat(&format!("Salve! Sou a {} (cs_mandy) testando o SixM M5 ao vivo!", bot_name));

    let start = Instant::now();
    let mut cur_x = 0.0f32;
    let mut cur_y = 0.0f32;
    let mut cur_z = 0.0f32;
    let mut initialized = false;
    let mut last_target_at = Instant::now();

    loop {
        if let Some((code, reason)) = client.kick_info() {
            eprintln!("[ViceBot] Desconectado ({}): {}", code, reason);
            break;
        }

        let t = start.elapsed().as_secs_f32();
        let remotes = client.remote_players();
        if let Some(target) = remotes.iter().find(|r| r.x != 0.0 || r.y != 0.0) {
            last_target_at = Instant::now();
            let angle = t * 0.6;
            let goal_x = target.x + angle.cos() * 3.5;
            let goal_y = target.y + angle.sin() * 3.5;
            let goal_z = target.z;

            if !initialized {
                cur_x = goal_x;
                cur_y = goal_y;
                cur_z = goal_z;
                initialized = true;
                println!(
                    "[{}] Alvo detectado (#{} em {:.1}, {:.1}, {:.1}) -> orbitando a 3.5m!",
                    bot_name, target.player_id, target.x, target.y, target.z
                );
            } else {
                // Move suavemente (max 1.5m por tick de 50ms = 30 m/s, 100% dentro do Anti-Cheat)
                let dx = goal_x - cur_x;
                let dy = goal_y - cur_y;
                let dz = goal_z - cur_z;
                let d = (dx * dx + dy * dy + dz * dz).sqrt();
                let step = d.min(1.5);
                if d > 0.01 {
                    cur_x += dx / d * step;
                    cur_y += dy / d * step;
                    cur_z += dz / d * step;
                }
            }

            client.set_local_motion(PlayerMotion {
                x: cur_x,
                y: cur_y,
                z: cur_z,
                heading: angle + std::f32::consts::FRAC_PI_2,
                vx: 0.0,
                vy: 0.0,
                vz: 0.0,
                health: 100,
                flags: 0,
                model_hash: 0x9546_0bfd_b390_7738, // cs_mandy
                veh_model_hash: 0,
            });
        } else if initialized && last_target_at.elapsed() >= Duration::from_secs(2) {
            // Jogador saiu do raio AOI (ex: saiu do menu p/ mapa) -> volta para origem (0,0,0) p/ readquirir alvo
            initialized = false;
            cur_x = 0.0;
            cur_y = 0.0;
            cur_z = 0.0;
            client.set_local_motion(PlayerMotion::default());
            println!("[{}] Alvo saiu do AOI; aguardando nova posicao do jogador...", bot_name);
        }

        while let Some((_, sender, txt)) = client.poll_chat() {
            println!("[ViceBot Chat] {}: {}", sender, txt);
        }

        std::thread::sleep(Duration::from_millis(50));
    }
}
