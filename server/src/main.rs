use std::path::Path;
use sixm_server::{start_server, ServerConfig};

fn main() {
    let cfg = ServerConfig::load_or_create(Path::new("server.ini"));
    println!("============================================");
    println!("  SixM Dedicated Server v0.1.0 (M2 PoC)");
    println!("  Nome: {} | Max: {} | Tick: {} Hz", cfg.server_name, cfg.max_players, cfg.tick_rate);
    println!("============================================");

    match start_server(cfg) {
        Ok(srv) => {
            println!("[SixM] Escutando UDP em {}", srv.local_addr);
            println!("[SixM] Pressione Ctrl+C para encerrar.");
            loop {
                std::thread::sleep(std::time::Duration::from_secs(60));
            }
        }
        Err(e) => {
            eprintln!("[SixM] Falha ao iniciar servidor UDP: {}", e);
            std::process::exit(1);
        }
    }
}
