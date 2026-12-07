//! SixM Server-Side Authoritative Anti-Cheat Engine (v1)
//!
//! Camadas de protecao:
//! 1. Handshake Challenge-Response (nonce de 16 bytes + prova SHA-256)
//! 2. Whitelist de SHA-256 do proxy `dxgi.dll` + bloqueio de modulos suspeitos/debuggers
//! 3. Validacao autoritativa de movimento (NaN/Inf, teleporte, speedhack) e vida (godmode)
//! 4. Rate limit por socket (anti-flood UDP) + sistema de strikes e ban temporario por IP

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sixm_protocol::{
    compute_challenge_proof, sha256, PlayerMotion, AC_FLAG_DEBUGGER, AC_FLAG_MOD_FILE_PRESENT,
    AC_FLAG_SUSPICIOUS_DLL, KICK_CHALLENGE_FAILED, KICK_CHEAT_MODULE, KICK_INVALID_HEALTH,
    KICK_INVALID_PROXY, KICK_SPEED_TELEPORT,
};

#[derive(Debug, Clone)]
pub struct AntiCheatConfig {
    pub enabled: bool,
    /// Lista de hashes SHA-256 (64 hex) permitidos para o `dxgi.dll` do SixM.
    /// Se vazia, aceita qualquer hash valido de 64 hex (modo aberto/dev).
    pub allowed_proxy_sha256: Vec<String>,
    pub require_clean_modules: bool,
    pub max_speed_mps: f32,
    pub max_teleport_dist: f32,
    pub max_health: u16,
    pub max_violations: u32,
    pub max_packets_per_sec: u32,
    pub ban_seconds: u64,
    pub spawn_grace_secs: u64,
}

impl Default for AntiCheatConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            allowed_proxy_sha256: Vec::new(),
            require_clean_modules: true,
            max_speed_mps: 120.0,
            max_teleport_dist: 80.0,
            max_health: 200,
            max_violations: 5,
            max_packets_per_sec: 60,
            ban_seconds: 300,
            spawn_grace_secs: 25,
        }
    }
}

pub struct PendingChallenge {
    pub nonce: [u8; 16],
    pub player_name: String,
    pub host_name: String,
    pub created_at: Instant,
}

pub struct PlayerAcState {
    pub proxy_sha256: String,
    pub first_motion_at: Option<Instant>,
    pub violations: u32,
    pub has_motion: bool,
    pub last_motion: PlayerMotion,
    pub last_motion_at: Instant,
    pub window_pos: [f32; 3],
    pub window_at: Instant,
    pub last_strike_at: Option<Instant>,
}

impl PlayerAcState {
    pub fn new(proxy_sha256: String) -> Self {
        let now = Instant::now();
        Self {
            proxy_sha256,
            first_motion_at: None,
            violations: 0,
            has_motion: false,
            last_motion: PlayerMotion::default(),
            last_motion_at: now,
            window_pos: [0.0; 3],
            window_at: now,
            last_strike_at: None,
        }
    }
}

pub struct AntiCheatEngine {
    pub cfg: AntiCheatConfig,
    pending: HashMap<SocketAddr, PendingChallenge>,
    bans: HashMap<IpAddr, Instant>,
    rate: HashMap<SocketAddr, (Instant, u32)>,
    nonce_seq: u64,
}

impl AntiCheatEngine {
    pub fn new(cfg: AntiCheatConfig) -> Self {
        Self {
            cfg,
            pending: HashMap::new(),
            bans: HashMap::new(),
            rate: HashMap::new(),
            nonce_seq: 1,
        }
    }

    pub fn is_banned(&mut self, ip: IpAddr) -> bool {
        if let Some(&until) = self.bans.get(&ip) {
            if Instant::now() < until {
                return true;
            }
            self.bans.remove(&ip);
        }
        false
    }

    pub fn ban_ip(&mut self, ip: IpAddr) {
        if self.cfg.ban_seconds > 0 && !ip.is_loopback() {
            self.bans
                .insert(ip, Instant::now() + Duration::from_secs(self.cfg.ban_seconds));
        }
    }

    /// Retorna `true` se o pacote esta dentro do limite, `false` se e flood.
    pub fn check_rate_limit(&mut self, addr: SocketAddr) -> bool {
        if !self.cfg.enabled || self.cfg.max_packets_per_sec == 0 {
            return true;
        }
        let now = Instant::now();
        let entry = self.rate.entry(addr).or_insert((now, 0));
        if now.duration_since(entry.0) >= Duration::from_secs(1) {
            entry.0 = now;
            entry.1 = 1;
            true
        } else {
            entry.1 = entry.1.saturating_add(1);
            entry.1 <= self.cfg.max_packets_per_sec
        }
    }

    pub fn is_valid_sha256_hex(s: &str) -> bool {
        s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
    }

    fn check_proxy_and_modules(&self, proxy_sha256: &str, module_flags: u32) -> Result<(), (u16, String)> {
        if self.cfg.require_clean_modules && module_flags != 0 {
            let mut reasons = Vec::new();
            if (module_flags & AC_FLAG_SUSPICIOUS_DLL) != 0 {
                reasons.push("DLL suspeita carregada");
            }
            if (module_flags & AC_FLAG_DEBUGGER) != 0 {
                reasons.push("Debugger detectado");
            }
            if (module_flags & AC_FLAG_MOD_FILE_PRESENT) != 0 {
                reasons.push("Mod menu detectado na pasta do jogo");
            }
            let msg = if reasons.is_empty() {
                format!("Integridade violada (flags=0x{:x})", module_flags)
            } else {
                reasons.join(", ")
            };
            return Err((KICK_CHEAT_MODULE, msg));
        }

        let norm = proxy_sha256.trim().to_ascii_lowercase();
        if !self.cfg.allowed_proxy_sha256.is_empty() {
            if !Self::is_valid_sha256_hex(&norm)
                || !self
                    .cfg
                    .allowed_proxy_sha256
                    .iter()
                    .any(|h| h.eq_ignore_ascii_case(&norm))
            {
                return Err((
                    KICK_INVALID_PROXY,
                    "Proxy dxgi.dll nao autorizado ou modificado".into(),
                ));
            }
        }
        Ok(())
    }

    fn next_nonce(&mut self, addr: SocketAddr) -> [u8; 16] {
        self.nonce_seq = self.nonce_seq.wrapping_add(1);
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seed = format!("sixm|{}|{}|{}", addr, ts, self.nonce_seq);
        let digest = sha256(seed.as_bytes());
        let mut nonce = [0u8; 16];
        nonce.copy_from_slice(&digest[..16]);
        nonce
    }

    /// Valida Hello inicial e emite um nonce de desafio de 16 bytes.
    pub fn start_challenge(
        &mut self,
        addr: SocketAddr,
        player_name: String,
        host_name: String,
        proxy_sha256: &str,
        module_flags: u32,
    ) -> Result<[u8; 16], (u16, String)> {
        self.check_proxy_and_modules(proxy_sha256, module_flags)?;

        // Se ja existe challenge recente (<8s), reenvia o mesmo nonce (evita race em retry UDP)
        if let Some(p) = self.pending.get(&addr) {
            if p.created_at.elapsed() < Duration::from_secs(8) {
                return Ok(p.nonce);
            }
        }

        let nonce = self.next_nonce(addr);
        self.pending.insert(
            addr,
            PendingChallenge {
                nonce,
                player_name,
                host_name,
                created_at: Instant::now(),
            },
        );
        Ok(nonce)
    }

    /// Verifica o ChallengeResponse. Se valido, remove do pending e retorna (player_name, host_name, proxy_sha256).
    pub fn verify_challenge(
        &mut self,
        addr: SocketAddr,
        proof: &[u8; 32],
        proxy_sha256: &str,
        module_flags: u32,
    ) -> Result<(String, String, String), (u16, String)> {
        let Some(pending) = self.pending.remove(&addr) else {
            return Err((KICK_CHALLENGE_FAILED, "Desafio expirado ou inexistente".into()));
        };

        if pending.created_at.elapsed() > Duration::from_secs(12) {
            return Err((KICK_CHALLENGE_FAILED, "Tempo limite do desafio anti-cheat".into()));
        }

        self.check_proxy_and_modules(proxy_sha256, module_flags)?;

        let expected = compute_challenge_proof(
            &pending.nonce,
            proxy_sha256,
            &pending.host_name,
            module_flags,
        );
        if proof != &expected {
            return Err((
                KICK_CHALLENGE_FAILED,
                "Prova criptografica anti-cheat invalida".into(),
            ));
        }

        Ok((
            pending.player_name,
            pending.host_name,
            proxy_sha256.trim().to_ascii_lowercase(),
        ))
    }

    /// Valida um pacote `PlayerState` contra NaN/Inf, godmode (health), teleporte e speedhack.
    /// Retorna `Err((kick_code, reason, should_kick))` se o pacote deve ser descartado.
    pub fn validate_motion(
        &self,
        st: &mut PlayerAcState,
        m: &PlayerMotion,
    ) -> Result<(), (u16, String, bool)> {
        if !self.cfg.enabled {
            st.last_motion = *m;
            st.last_motion_at = Instant::now();
            st.has_motion = true;
            return Ok(());
        }

        // 1. NaN / Infinite coordinates (crash exploit)
        if !(m.x.is_finite()
            && m.y.is_finite()
            && m.z.is_finite()
            && m.heading.is_finite()
            && m.vx.is_finite()
            && m.vy.is_finite()
            && m.vz.is_finite())
        {
            st.violations = st.violations.saturating_add(2);
            let kick = st.violations >= self.cfg.max_violations;
            return Err((KICK_SPEED_TELEPORT, "Coordenadas invalidas (NaN/Inf)".into(), kick));
        }

        // 2. Godmode / Health acima do limite
        if m.health > self.cfg.max_health {
            st.violations = st.violations.saturating_add(self.cfg.max_violations);
            return Err((
                KICK_INVALID_HEALTH,
                format!("Vida invalida detectada ({} > {})", m.health, self.cfg.max_health),
                true,
            ));
        }

        // 3. Teleporte instantaneo + Speedhack em janela de 1s (carencia inicia no 1o movimento nao-zero,
        //    apos terminar o loading de pipelines/savegame)
        let now = Instant::now();
        let is_origin = m.x == 0.0 && m.y == 0.0 && m.z == 0.0;
        if !is_origin && st.first_motion_at.is_none() {
            st.first_motion_at = Some(now);
        }
        let in_spawn_grace = match st.first_motion_at {
            None => true,
            Some(t0) => now.duration_since(t0) < Duration::from_secs(self.cfg.spawn_grace_secs),
        };
        let was_origin =
            st.last_motion.x == 0.0 && st.last_motion.y == 0.0 && st.last_motion.z == 0.0;
        if st.has_motion && !was_origin && !in_spawn_grace {
            let dx = m.x - st.last_motion.x;
            let dy = m.y - st.last_motion.y;
            let dz = m.z - st.last_motion.z;
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            let dt = now.duration_since(st.last_motion_at).as_secs_f32().max(0.05);

            if dist > self.cfg.max_teleport_dist {
                st.violations = st.violations.saturating_add(2);
                st.last_strike_at = Some(now);
                let kick = st.violations >= self.cfg.max_violations;
                return Err((
                    KICK_SPEED_TELEPORT,
                    format!("Teleporte detectado ({:.1}m em {:.2}s)", dist, dt),
                    kick,
                ));
            }

            let win_dt = now.duration_since(st.window_at).as_secs_f32();
            if win_dt >= 1.0 {
                let wdx = m.x - st.window_pos[0];
                let wdy = m.y - st.window_pos[1];
                let wdz = m.z - st.window_pos[2];
                let win_speed = (wdx * wdx + wdy * wdy + wdz * wdz).sqrt() / win_dt;
                st.window_pos = [m.x, m.y, m.z];
                st.window_at = now;

                if win_speed > self.cfg.max_speed_mps {
                    st.violations = st.violations.saturating_add(1);
                    st.last_strike_at = Some(now);
                    let kick = st.violations >= self.cfg.max_violations;
                    return Err((
                        KICK_SPEED_TELEPORT,
                        format!("Velocidade media acima do limite ({:.1} m/s)", win_speed),
                        kick,
                    ));
                } else if st.violations > 0 {
                    // Decaimento gradual de strikes quando o jogador volta ao comportamento normal
                    st.violations -= 1;
                }
            }
        } else {
            st.window_pos = [m.x, m.y, m.z];
            st.window_at = now;
        }

        st.last_motion = *m;
        st.last_motion_at = now;
        st.has_motion = true;
        Ok(())
    }

    pub fn cleanup_expired(&mut self) {
        let now = Instant::now();
        self.pending
            .retain(|_, p| now.duration_since(p.created_at) < Duration::from_secs(15));
        self.bans.retain(|_, &mut until| now < until);
        self.rate
            .retain(|_, (t, _)| now.duration_since(*t) < Duration::from_secs(10));
    }
}
