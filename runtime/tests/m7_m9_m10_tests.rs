use std::time::Duration;
use sixm_client::SixMClient;
use sixm_protocol::PlayerMotion;
use sixm_server::{start_server, ServerConfig};

fn wait_connected(a: &SixMClient, b: &SixMClient) {
    for _ in 0..50 {
        if a.is_connected() && b.is_connected() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("clients failed to connect");
}

#[test]
fn m7_authoritative_pvp_damage_kill_respawn_and_anticheat_range() {
    let mut cfg = ServerConfig::default();
    cfg.bind_addr = "127.0.0.1:0".into();
    cfg.max_combat_range_m = 100.0;
    cfg.max_damage_per_hit = 60;

    let server = start_server(cfg).expect("start server");
    let ep = server.local_addr.to_string();

    let att = SixMClient::connect(&ep, "Atacante", "vtbr 0.3.0", "1.0.2.1").expect("att");
    let vic = SixMClient::connect(&ep, "Vitima", "larp-amd 1.1", "1.0.2.1").expect("vic");
    wait_connected(&att, &vic);

    // Coloca ambos a 10m de distancia
    att.set_local_motion(PlayerMotion { x: 100.0, y: 100.0, z: 10.0, ..Default::default() });
    vic.set_local_motion(PlayerMotion { x: 110.0, y: 100.0, z: 10.0, ..Default::default() });
    std::thread::sleep(Duration::from_millis(120));

    // 1. Dano acima de max_damage_per_hit (999) deve ser ignorado pelo Anti-Cheat
    att.send_damage(vic.local_player_id(), 999, 0x1B06D571);
    std::thread::sleep(Duration::from_millis(100));
    assert!(vic.poll_health_event().is_none(), "cheat damage 999 should be rejected");

    // 2. Dois hits validos de 55 -> 45 HP -> 0 HP (morte + kill feed)
    att.send_damage(vic.local_player_id(), 55, 0x1B06D571);
    att.send_damage(vic.local_player_id(), 55, 0x1B06D571);

    let mut saw_death = false;
    let mut saw_kill_feed = false;
    for _ in 0..40 {
        while let Some(ev) = vic.poll_health_event() {
            if ev.player_id == vic.local_player_id() && ev.new_health == 0 && ev.is_dead == 1 {
                saw_death = true;
            }
        }
        while let Some((_, sender, txt)) = att.poll_chat() {
            if sender == "Combate" && txt.contains("Atacante eliminou Vitima") {
                saw_kill_feed = true;
            }
        }
        if saw_death && saw_kill_feed { break; }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(saw_death, "victim should receive authoritative death HealthUpdate");
    assert!(saw_kill_feed, "attacker should receive kill feed message");

    // 3. Respawn restaura HP para 100
    vic.request_respawn();
    let mut saw_respawn = false;
    for _ in 0..40 {
        while let Some(ev) = vic.poll_health_event() {
            if ev.player_id == vic.local_player_id() && ev.new_health == 100 && ev.is_dead == 0 {
                saw_respawn = true;
            }
        }
        if saw_respawn { break; }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(saw_respawn, "respawn should restore HP to 100");

    att.shutdown();
    vic.shutdown();
    server.shutdown();
}

#[test]
fn m9_rp_commands_economy_pay_and_admin_time_weather() {
    let mut cfg = ServerConfig::default();
    cfg.bind_addr = "127.0.0.1:0".into();
    cfg.admin_password = "secret-admin".into();
    cfg.starting_cash = 500;

    let server = start_server(cfg).expect("start server");
    let ep = server.local_addr.to_string();

    let alice = SixMClient::connect(&ep, "Alice", "vtbr 0.3.0", "1.0.2.1").expect("alice");
    let bob = SixMClient::connect(&ep, "Bob", "cnf 1.0", "1.0.2.1").expect("bob");
    wait_connected(&alice, &bob);

    // Transferencia autoritativa /pay de $200
    alice.send_chat(&format!("/pay {} 200", bob.local_player_id()));
    std::thread::sleep(Duration::from_millis(120));
    bob.send_chat("/cash");

    // Admin autentica e muda horario + clima
    alice.send_chat("/admin secret-admin");
    std::thread::sleep(Duration::from_millis(120));
    alice.send_chat("/time 22 15");
    alice.send_chat("/weather 7");

    let mut bob_got_700 = false;
    let mut world_updated = false;
    for _ in 0..50 {
        while let Some((_, _, txt)) = bob.poll_chat() {
            if txt.contains("$700") {
                bob_got_700 = true;
            }
        }
        let (h, m, w) = bob.world_state();
        if h == 22 && m >= 15 && w == 7 {
            world_updated = true;
        }
        if bob_got_700 && world_updated { break; }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(bob_got_700, "Bob should have $700 after receiving $200 from Alice");
    assert!(world_updated, "Admin /time 22 15 and /weather 7 should sync to all players");

    alice.shutdown();
    bob.shutdown();
    server.shutdown();
}

#[test]
fn m10_aoi_filters_distant_players() {
    let mut cfg = ServerConfig::default();
    cfg.bind_addr = "127.0.0.1:0".into();
    cfg.aoi_radius_m = 200.0;

    let server = start_server(cfg).expect("start server");
    let ep = server.local_addr.to_string();

    let p1 = SixMClient::connect(&ep, "Perto1", "vtbr 0.3.0", "1.0.2.1").expect("p1");
    let p2 = SixMClient::connect(&ep, "Perto2", "larp 1.0", "1.0.2.1").expect("p2");
    let p3 = SixMClient::connect(&ep, "Longe3", "cnf 1.0", "1.0.2.1").expect("p3");

    for _ in 0..50 {
        if p1.is_connected() && p2.is_connected() && p3.is_connected() { break; }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(p1.is_connected() && p2.is_connected() && p3.is_connected());

    // p1 em (100, 100), p2 a 40m (dentro do AOI de 200m), p3 a 600m (fora do AOI)
    p1.set_local_motion(PlayerMotion { x: 100.0, y: 100.0, z: 10.0, ..Default::default() });
    p2.set_local_motion(PlayerMotion { x: 140.0, y: 100.0, z: 10.0, ..Default::default() });
    p3.set_local_motion(PlayerMotion { x: 700.0, y: 100.0, z: 10.0, ..Default::default() });

    let mut verified = false;
    for _ in 0..40 {
        let remotes = p1.remote_players();
        let has_p2 = remotes.iter().any(|r| r.player_id == p2.local_player_id());
        let has_p3 = remotes.iter().any(|r| r.player_id == p3.local_player_id());
        if has_p2 && !has_p3 {
            verified = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(verified, "AOI 200m should include p2 (40m) and filter out p3 (600m)");

    p1.shutdown();
    p2.shutdown();
    p3.shutdown();
    server.shutdown();
}
