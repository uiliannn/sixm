use std::time::Duration;
use sixm_client::SixMClient;
use sixm_protocol::{
    PlayerMotion, AC_FLAG_SUSPICIOUS_DLL, KICK_CHEAT_MODULE, KICK_INVALID_HEALTH,
    KICK_INVALID_PROXY, KICK_SPEED_TELEPORT,
};
use sixm_server::{start_server, ServerConfig};

const GOOD_HASH: &str = "e38d9870fca9c3ae6dfa8418de24e922be5fbd3e55542a3bd6531377b526dc32";
const BAD_HASH: &str  = "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef";

#[test]
fn anticheat_rejects_unauthorized_proxy_hash() {
    let mut cfg = ServerConfig::default();
    cfg.bind_addr = "127.0.0.1:0".into();
    cfg.anticheat.allowed_proxy_sha256 = vec![GOOD_HASH.into()];

    let server = start_server(cfg).expect("start server");
    let ep = server.local_addr.to_string();

    // Cliente com dxgi.dll modificado deve receber Kick(1001)
    let bad = SixMClient::connect_with_integrity(&ep, "Cheater", "vtbr 0.3.0", "1.0.2.1", BAD_HASH, 0)
        .expect("connect bad");
    for _ in 0..40 {
        if bad.kick_info().is_some() { break; }
        std::thread::sleep(Duration::from_millis(20));
    }
    let kick = bad.kick_info().expect("expected kick for modified proxy DLL");
    assert_eq!(kick.0, KICK_INVALID_PROXY);
    assert!(!bad.is_connected());

    // Cliente com dxgi.dll oficial deve passar o Challenge-Response e conectar
    let good = SixMClient::connect_with_integrity(&ep, "Legit", "vtbr 0.3.0", "1.0.2.1", GOOD_HASH, 0)
        .expect("connect good");
    for _ in 0..40 {
        if good.is_connected() { break; }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(good.is_connected(), "Legit client should pass AC challenge");
    assert!(good.kick_info().is_none());

    bad.shutdown();
    good.shutdown();
    server.shutdown();
}

#[test]
fn anticheat_rejects_suspicious_module_flag() {
    let mut cfg = ServerConfig::default();
    cfg.bind_addr = "127.0.0.1:0".into();
    cfg.anticheat.allowed_proxy_sha256 = vec![GOOD_HASH.into()];

    let server = start_server(cfg).expect("start server");
    let ep = server.local_addr.to_string();

    let cheater = SixMClient::connect_with_integrity(
        &ep,
        "InjectorUser",
        "larp-amd 1.1",
        "1.0.2.1",
        GOOD_HASH,
        AC_FLAG_SUSPICIOUS_DLL,
    )
    .expect("connect cheater");

    for _ in 0..40 {
        if cheater.kick_info().is_some() { break; }
        std::thread::sleep(Duration::from_millis(20));
    }
    let kick = cheater.kick_info().expect("expected kick for suspicious DLL flag");
    assert_eq!(kick.0, KICK_CHEAT_MODULE);
    assert!(!cheater.is_connected());

    cheater.shutdown();
    server.shutdown();
}

#[test]
fn anticheat_kicks_teleport_and_protects_clean_player() {
    let mut cfg = ServerConfig::default();
    cfg.bind_addr = "127.0.0.1:0".into();
    cfg.anticheat.max_violations = 4;
    cfg.anticheat.ban_seconds = 0; // nao banir 127.0.0.1 neste teste para o jogador limpo continuar
    cfg.anticheat.spawn_grace_secs = 0; // testa deteccao imediata de teleporte

    let server = start_server(cfg).expect("start server");
    let ep = server.local_addr.to_string();

    let legit = SixMClient::connect(&ep, "Legit", "vtbr 0.3.0", "1.0.2.1").expect("connect legit");
    let hacker = SixMClient::connect(&ep, "Teleporter", "cnf 1.0", "1.0.2.1").expect("connect hacker");

    for _ in 0..40 {
        if legit.is_connected() && hacker.is_connected() { break; }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(legit.is_connected() && hacker.is_connected());

    // Spawn inicial valido em (100, 100, 10)
    hacker.set_local_motion(PlayerMotion {
        x: 100.0, y: 100.0, z: 10.0, heading: 0.0,
        vx: 0.0, vy: 0.0, vz: 0.0, health: 100, flags: 0, model_hash: 0, veh_model_hash: 0,
    });
    std::thread::sleep(Duration::from_millis(120));

    // Teleporte abusivo para (5000, 5000, 10)
    hacker.set_local_motion(PlayerMotion {
        x: 5000.0, y: 5000.0, z: 10.0, heading: 0.0,
        vx: 0.0, vy: 0.0, vz: 0.0, health: 100, flags: 0, model_hash: 0, veh_model_hash: 0,
    });

    for _ in 0..50 {
        if hacker.kick_info().is_some() { break; }
        std::thread::sleep(Duration::from_millis(25));
    }

    let kick = hacker.kick_info().expect("expected teleport kick");
    assert_eq!(kick.0, KICK_SPEED_TELEPORT);

    // Jogador legitimo nunca deve ter recebido a coordenada teleportada (5000, 5000)
    for rp in legit.remote_players() {
        assert!(rp.x < 1000.0, "Leaked cheated teleport coordinates to legit player!");
    }

    hacker.shutdown();
    legit.shutdown();
    server.shutdown();
}

#[test]
fn anticheat_kicks_godmode_health() {
    let mut cfg = ServerConfig::default();
    cfg.bind_addr = "127.0.0.1:0".into();
    cfg.anticheat.max_health = 200;

    let server = start_server(cfg).expect("start server");
    let ep = server.local_addr.to_string();

    let god = SixMClient::connect(&ep, "GodModeUser", "vtbr 0.3.0", "1.0.2.1").expect("connect god");
    for _ in 0..40 {
        if god.is_connected() { break; }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(god.is_connected());

    god.set_local_motion(PlayerMotion {
        x: 10.0, y: 20.0, z: 5.0, heading: 0.0,
        vx: 0.0, vy: 0.0, vz: 0.0, health: 9999, flags: 0, model_hash: 0, veh_model_hash: 0,
    });

    for _ in 0..40 {
        if god.kick_info().is_some() { break; }
        std::thread::sleep(Duration::from_millis(25));
    }

    let kick = god.kick_info().expect("expected godmode health kick");
    assert_eq!(kick.0, KICK_INVALID_HEALTH);

    god.shutdown();
    server.shutdown();
}
