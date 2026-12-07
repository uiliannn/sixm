use std::time::Duration;
use sixm_client::SixMClient;
use sixm_protocol::PlayerMotion;
use sixm_server::{start_server, ServerConfig};

#[test]
fn two_players_sync_position_world_and_chat_over_udp() {
    let mut cfg = ServerConfig::default();
    cfg.bind_addr = "127.0.0.1:0".into();
    cfg.server_name = "SixM Test Server".into();
    cfg.start_hour = 17;
    cfg.start_minute = 45;
    cfg.weather_id = 3;

    let server = start_server(cfg).expect("start sixm-server");
    let endpoint = server.local_addr.to_string();

    // Dois jogadores usando forks diferentes no mesmo servidor!
    let client_a = SixMClient::connect(&endpoint, "Uilian", "vtbr 0.3.0", "1.0.2.1").expect("connect A");
    let client_b = SixMClient::connect(&endpoint, "Parceiro", "larp-amd 1.1", "1.0.2.1").expect("connect B");

    // Aguarda handshake Welcome em ambos
    for _ in 0..40 {
        if client_a.is_connected() && client_b.is_connected() { break; }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(client_a.is_connected(), "Client A failed to connect");
    assert!(client_b.is_connected(), "Client B failed to connect");
    assert_ne!(client_a.local_player_id(), client_b.local_player_id());

    // Player A se move e envia chat
    client_a.set_local_motion(PlayerMotion {
        x: 150.0, y: -320.5, z: 14.25, heading: 1.5,
        vx: 2.0, vy: 0.5, vz: 0.0, health: 98, flags: 1,
        model_hash: 0x95460bfdb3907738,
        veh_model_hash: 0,
    });
    client_a.send_chat("salve de Vice City!");

    // Aguarda snapshots (20 Hz) chegarem no Client B
    let mut saw_pos = false;
    let mut saw_chat = false;

    for _ in 0..40 {
        let remotes = client_b.remote_players();
        if let Some(ra) = remotes.iter().find(|r| r.player_id == client_a.local_player_id()) {
            if (ra.x - 150.0).abs() < 1.0 && (ra.y - (-320.5)).abs() < 1.0 && ra.health == 98 {
                saw_pos = true;
            }
        }
        while let Some((sid, sname, txt)) = client_b.poll_chat() {
            if sid == client_a.local_player_id() && sname == "Uilian" && txt == "salve de Vice City!" {
                saw_chat = true;
            }
        }
        if saw_pos && saw_chat { break; }
        std::thread::sleep(Duration::from_millis(30));
    }

    let (hour, _min, weather) = client_b.world_state();
    assert!(saw_pos, "Client B did not receive Player A position snapshot");
    assert!(saw_chat, "Client B did not receive Player A chat message");
    assert_eq!(hour, 17);
    assert_eq!(weather, 3);

    client_a.shutdown();
    client_b.shutdown();
    server.shutdown();
}
