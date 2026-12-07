<?php
/**
 * SixM — Landing Page Oficial + Live Master Server Browser
 */
require_once __DIR__ . '/lib/db.php';

$pdo = sixmDb();
$stmt = $pdo->prepare(
    'SELECT s.id, s.name, s.description, s.region, s.tags, s.udp_endpoint, s.manifest_url,
            s.players_online, s.max_players, s.last_heartbeat, u.username AS owner_username,
            (TIMESTAMPDIFF(SECOND, s.last_heartbeat, NOW()) <= :ttl) AS is_online
     FROM sixm_servers s
     JOIN sixm_users u ON u.id = s.owner_user_id
     WHERE s.is_listed = 1
     ORDER BY is_online DESC, s.players_online DESC, s.last_heartbeat DESC
     LIMIT 100'
);
$stmt->execute([':ttl' => SIXM_HEARTBEAT_TTL_SEC]);
$servers = $stmt->fetchAll();

$onlineCount = 0;
$totalPlayers = 0;
foreach ($servers as $s) {
    if ($s['is_online']) $onlineCount++;
    $totalPlayers += (int)$s['players_online'];
}

function h(string $v): string { return htmlspecialchars($v, ENT_QUOTES | ENT_HTML5, 'UTF-8'); }
?>
<!DOCTYPE html>
<html lang="pt-BR">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>SixM — Plataforma Multiplayer &amp; Server Browser Agnóstica a Fork</title>
    <meta name="description" content="SixM: conecte-se a servidores, baixe resources validados por SHA-256 e jogue usando VTBR ou qualquer fork compatível.">
    <style>
        @import url('https://fonts.googleapis.com/css2?family=Bebas+Neue&family=Bungee&family=Pacifico&family=Rajdhani:wght@500;600;700&display=swap');
        :root {
            --bg: #070310;
            --surface: #120B22;
            --card: rgba(22, 15, 42, 0.78);
            --border: rgba(255, 46, 151, 0.22);
            --border-soft: rgba(255, 255, 255, 0.09);
            --pink: #FF2E97;
            --orange: #FF8C1A;
            --gold: #FFD166;
            --cyan: #22D3EE;
            --ok: #2BE67A;
            --txt: #F5F3FF;
            --dim: #A79FC0;
        }
        * { box-sizing: border-box; margin: 0; padding: 0; }
        html { scroll-behavior: smooth; }
        body {
            background: var(--bg);
            color: var(--txt);
            font-family: 'Rajdhani', 'Segoe UI', system-ui, sans-serif;
            line-height: 1.55;
            min-height: 100vh;
            background-image:
                radial-gradient(ellipse 80% 50% at 15% 0%, rgba(255, 46, 151, 0.18), transparent 60%),
                radial-gradient(ellipse 70% 45% at 88% 8%, rgba(34, 211, 238, 0.16), transparent 58%),
                radial-gradient(ellipse 60% 35% at 50% 100%, rgba(255, 140, 26, 0.12), transparent 65%);
        }
        a { color: var(--cyan); text-decoration: none; transition: color .2s; }
        a:hover { color: var(--pink); }
        .container { max-width: 1180px; margin: 0 auto; padding: 0 24px; }

        /* Navbar */
        .nav {
            position: sticky; top: 0; z-index: 40;
            background: rgba(7, 3, 16, 0.8);
            backdrop-filter: blur(14px);
            border-bottom: 1px solid var(--border);
        }
        .nav__inner { display: flex; align-items: center; justify-content: space-between; height: 70px; gap: 16px; }
        .brand { display: flex; align-items: baseline; gap: 10px; }
        .brand__logo {
            font-family: 'Bungee', sans-serif; font-size: 1.65rem; color: #fff;
            text-shadow: 0 0 18px rgba(255, 46, 151, 0.65);
        }
        .brand__tag {
            font-family: 'Pacifico', cursive; font-size: 1rem;
            background: linear-gradient(90deg, var(--pink), var(--orange), var(--gold));
            -webkit-background-clip: text; color: transparent;
        }
        .nav__links { display: flex; align-items: center; gap: 22px; flex-wrap: wrap; }
        .nav__links a {
            font-family: 'Bebas Neue', sans-serif; font-size: 1.05rem; letter-spacing: .08em; color: var(--dim);
        }
        .nav__links a:hover { color: #fff; text-shadow: 0 0 12px var(--cyan); }
        .nav__cta {
            padding: 7px 18px; border-radius: 999px;
            background: linear-gradient(135deg, var(--pink), var(--orange));
            color: #fff !important; box-shadow: 0 0 18px rgba(255, 46, 151, 0.45);
        }

        /* Hero */
        .hero { position: relative; padding: 84px 0 76px; overflow: hidden; border-bottom: 1px solid var(--border); }
        .hero__grid {
            position: absolute; inset: auto 0 0 0; height: 150px; pointer-events: none;
            background-image:
                linear-gradient(to right, rgba(34, 211, 238, 0.11) 1px, transparent 1px),
                linear-gradient(to bottom, rgba(255, 46, 151, 0.13) 1px, transparent 1px);
            background-size: 46px 28px;
            mask-image: linear-gradient(to top, rgba(0,0,0,.85), transparent);
            -webkit-mask-image: linear-gradient(to top, rgba(0,0,0,.85), transparent);
        }
        .hero__wrap { position: relative; z-index: 2; display: grid; grid-template-columns: 1.15fr 0.85fr; gap: 40px; align-items: center; }
        .pill {
            display: inline-flex; align-items: center; gap: 8px; padding: 6px 16px; border-radius: 999px;
            background: rgba(34, 211, 238, 0.12); border: 1px solid rgba(34, 211, 238, 0.42);
            color: var(--cyan); font-family: 'Bebas Neue', sans-serif; letter-spacing: .12em; font-size: .95rem;
            margin-bottom: 16px;
        }
        .hero h1 {
            font-family: 'Bungee', 'Bebas Neue', sans-serif;
            font-size: clamp(2.8rem, 6vw, 4.8rem); line-height: 1;
            color: #fff; -webkit-text-stroke: 2px #070310;
            text-shadow: 0 6px 0 #070310, 0 10px 32px rgba(255, 46, 151, 0.48);
        }
        .hero__script {
            font-family: 'Pacifico', cursive; font-size: clamp(1.4rem, 2.8vw, 2.1rem);
            background: linear-gradient(90deg, var(--pink), var(--orange), var(--gold));
            -webkit-background-clip: text; color: transparent; margin-top: 6px;
        }
        .hero__lead { margin-top: 18px; font-size: 1.15rem; color: #D7D0EC; max-width: 560px; }
        .hero__actions { margin-top: 28px; display: flex; flex-wrap: wrap; gap: 14px; }
        .btn-neon {
            display: inline-flex; align-items: center; gap: 10px; padding: 14px 30px; border-radius: 999px;
            font-family: 'Bebas Neue', sans-serif; font-size: 1.2rem; letter-spacing: .08em; color: #fff;
            background: linear-gradient(135deg, var(--pink), var(--orange));
            box-shadow: 0 0 28px rgba(255, 46, 151, 0.5); transition: transform .2s, box-shadow .2s;
        }
        .btn-neon:hover { transform: translateY(-2px); box-shadow: 0 0 40px rgba(255, 46, 151, 0.75); color: #fff; }
        .btn-cyan {
            display: inline-flex; align-items: center; gap: 8px; padding: 13px 26px; border-radius: 999px;
            font-family: 'Bebas Neue', sans-serif; font-size: 1.15rem; letter-spacing: .08em;
            color: var(--cyan); border: 1.5px solid rgba(34, 211, 238, 0.55); background: rgba(34, 211, 238, 0.08);
            transition: all .2s;
        }
        .btn-cyan:hover { background: rgba(34, 211, 238, 0.2); color: #fff; transform: translateY(-2px); }

        /* Hero Terminal/Status Panel */
        .hero-panel {
            background: var(--card); backdrop-filter: blur(12px);
            border: 1px solid var(--border); border-radius: 16px; padding: 24px;
            box-shadow: 0 20px 50px rgba(0, 0, 0, 0.55), 0 0 36px rgba(34, 211, 238, 0.14);
        }
        .hero-panel__title { font-family: 'Bebas Neue', sans-serif; font-size: 1.25rem; letter-spacing: .08em; color: var(--cyan); margin-bottom: 14px; }
        .stat-row { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; margin-bottom: 18px; }
        .stat-box { background: rgba(7, 3, 16, 0.7); border: 1px solid var(--border-soft); border-radius: 10px; padding: 12px; text-align: center; }
        .stat-box__val { font-family: 'Bebas Neue', sans-serif; font-size: 1.9rem; line-height: 1.1; }
        .stat-box__lbl { font-size: .78rem; color: var(--dim); text-transform: uppercase; letter-spacing: .08em; }
        .fork-chips { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 10px; }
        .chip {
            padding: 4px 11px; border-radius: 999px; font-size: .82rem; font-weight: 700;
            background: rgba(255, 255, 255, 0.06); border: 1px solid var(--border-soft); color: #E2DCF5;
        }
        .chip.ok { background: rgba(43, 230, 122, 0.14); border-color: rgba(43, 230, 122, 0.35); color: var(--ok); }

        /* Sections */
        .section { padding: 72px 0; }
        .section + .section { border-top: 1px solid rgba(255, 46, 151, 0.15); }
        .sec-title { font-family: 'Bebas Neue', sans-serif; font-size: clamp(2rem, 3.6vw, 2.7rem); letter-spacing: .06em; margin-bottom: 6px; }
        .sec-sub { color: var(--dim); font-size: 1.05rem; margin-bottom: 30px; max-width: 680px; }

        .grid-3 { display: grid; grid-template-columns: repeat(auto-fit, minmax(280px, 1fr)); gap: 20px; }
        .card {
            background: var(--card); border: 1px solid var(--border-soft); border-top: 2px solid var(--cyan);
            border-radius: 14px; padding: 22px; display: flex; flex-direction: column; gap: 10px;
            transition: transform .2s, border-color .2s;
        }
        .card.pink { border-top-color: var(--pink); }
        .card.orange { border-top-color: var(--orange); }
        .card:hover { transform: translateY(-3px); border-color: rgba(34, 211, 238, 0.5); }
        .card h3 { font-family: 'Bebas Neue', sans-serif; font-size: 1.4rem; letter-spacing: .05em; }
        .card p { color: #D2CAE8; font-size: .96rem; flex: 1; }

        /* Server Browser */
        .srv-top { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
        .badge { padding: 3px 10px; border-radius: 999px; font-size: .78rem; font-weight: 700; }
        .badge.on { background: rgba(43, 230, 122, 0.16); color: var(--ok); border: 1px solid rgba(43, 230, 122, 0.35); }
        .badge.off { background: rgba(167, 159, 192, 0.12); color: var(--dim); border: 1px solid var(--border-soft); }
        .srv-meta { font-size: .86rem; color: var(--dim); display: flex; justify-content: space-between; flex-wrap: wrap; gap: 8px; padding-top: 10px; border-top: 1px solid rgba(255,255,255,.06); }
        .empty { border: 1px dashed var(--border); border-radius: 14px; padding: 40px 24px; text-align: center; color: var(--dim); font-size: 1.05rem; background: var(--card); }

        .code-box {
            background: #0B0617; border: 1px solid var(--border-soft); border-radius: 12px; padding: 18px;
            font-family: Consolas, monospace; font-size: .86rem; color: #C9F5FF; overflow-x: auto; line-height: 1.6;
        }

        /* Tutorial Gallery */
        .tut-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(320px, 1fr)); gap: 22px; }
        .tut-card {
            background: var(--card); border: 1px solid var(--border-soft); border-radius: 14px;
            overflow: hidden; display: flex; flex-direction: column; transition: transform .2s, border-color .2s;
        }
        .tut-card:hover { transform: translateY(-3px); border-color: rgba(255, 46, 151, 0.45); }
        .tut-card img { width: 100%; height: 210px; object-fit: cover; object-position: top; border-bottom: 1px solid var(--border-soft); background: #0B0617; }
        .tut-card__body { padding: 18px 20px; display: flex; flex-direction: column; gap: 8px; }
        .tut-step {
            display: inline-flex; align-items: center; gap: 8px; font-family: 'Bebas Neue', sans-serif;
            font-size: 1.25rem; letter-spacing: .05em; color: #fff;
        }
        .tut-num {
            display: inline-flex; align-items: center; justify-content: center; width: 26px; height: 26px;
            border-radius: 999px; background: linear-gradient(135deg, var(--pink), var(--orange));
            font-size: .95rem; color: #fff;
        }

        footer { padding: 40px 0; border-top: 1px solid var(--border); text-align: center; color: var(--dim); font-size: .92rem; }
        @media (max-width: 900px) { .hero__wrap { grid-template-columns: 1fr; } }
    </style>
</head>
<body>
    <header class="nav">
        <div class="container nav__inner">
            <a href="#" class="brand">
                <span class="brand__logo">SIXM</span>
                <span class="brand__tag">Universal MP</span>
            </a>
            <nav class="nav__links">
                <a href="#downloads">Download</a>
                <a href="#tutorial">Tutorial</a>
                <a href="#recursos">Recursos</a>
                <a href="#servidores">Servidores</a>
                <a href="#hospedar">Hospedar</a>
                <a href="AI-INSTALL.md" target="_blank">Guia para IAs</a>
                <a href="api.php?action=servers" target="_blank">API JSON</a>
                <a href="#downloads" class="nav__cta">Baixar SixM</a>
            </nav>
        </div>
    </header>

    <section class="hero">
        <div class="hero__grid"></div>
        <div class="container hero__wrap">
            <div>
                <span class="pill">★ AGNÓSTICO A FORK · ESTILO FIVEM</span>
                <h1>SIXM</h1>
                <div class="hero__script">Todos os forks. Uma rede.</div>
                <p class="hero__lead">
                    Browser de servidores, download automático de <strong>resources validados por SHA-256</strong>
                    e plataforma multiplayer projetada para funcionar com o <strong>VTBR</strong> e qualquer outro
                    fork derivado da mesma base — sem bagunçar seu single-player.
                </p>
                <div class="hero__actions">
                    <a href="downloads/SixM-Client-v0.5.0.zip" class="btn-neon">⬇ BAIXAR SIXM CLIENT v0.5.0</a>
                    <a href="downloads/SixM-Server-v0.5.0.zip" class="btn-cyan">⚙ BAIXAR SERVIDOR DEDICADO</a>
                </div>
            </div>

            <div class="hero-panel">
                <div class="hero-panel__title">● MASTER SERVER AO VIVO</div>
                <div class="stat-row">
                    <div class="stat-box">
                        <div class="stat-box__val" style="color:var(--ok);"><?= $onlineCount ?></div>
                        <div class="stat-box__lbl">Online</div>
                    </div>
                    <div class="stat-box">
                        <div class="stat-box__val" style="color:var(--pink);"><?= count($servers) ?></div>
                        <div class="stat-box__lbl">Listados</div>
                    </div>
                    <div class="stat-box">
                        <div class="stat-box__val" style="color:var(--cyan);"><?= $totalPlayers ?></div>
                        <div class="stat-box__lbl">Jogadores</div>
                    </div>
                </div>
                <div style="font-size:.88rem;color:var(--dim);">Detecção automática via <strong style="color:#fff;">HostAdapter</strong>:</div>
                <div class="fork-chips">
                    <span class="chip ok">✔ VTBR / CNF / larp</span>
                    <span class="chip ok">✔ Anti-Cheat v1</span>
                    <span class="chip">dxgi.dll Limpo (Zero Cheats)</span>
                    <span class="chip">HUD Chat (Y) + Players (F3)</span>
                    <span class="chip">SHA-256 Obrigatório</span>
                </div>
            </div>
        </div>
    </section>

    <section class="section" id="downloads">
        <div class="container">
            <h2 class="sec-title">Downloads Oficiais — v0.5.0</h2>
            <p class="sec-sub">Binários em Rust + WPF (self-contained), proxy <code>dxgi.dll</code> limpo (zero cheats), PvP autoritativo, comandos RP/Economia/Admin, AOI 300m (128+ jogadores), Docker/CasaOS, Auto-Updater seguro e HUD compacto (<code>Y</code> Chat / <code>F3</code> Jogadores / <code>F4</code> HUD).</p>
            <div class="grid-3">
                <div class="card pink">
                    <div class="srv-top">
                        <h3>SixM Client v0.5.0</h3>
                        <span class="badge on">54.3 MB · Windows x64</span>
                    </div>
                    <p>Inclui <code>SixM.exe</code> (self-contained + Auto-Updater SHA-256), proxy limpo <code>runtime\dxgi.dll</code> com swap/restore automático (<code>.sp-bak</code>) e <code>sixm-rvas.json</code>.</p>
                    <div style="font-family:Consolas,monospace;font-size:.74rem;color:var(--dim);word-break:break-all;">
                        SHA-256: 6227b4d27e69c9eed65d34311468b39945f3cf8e0522b358e7716a9a83385a6c
                    </div>
                    <div style="margin-top:8px;">
                        <a href="downloads/SixM-Client-v0.5.0.zip" class="btn-neon" style="padding:10px 20px;font-size:1rem;">⬇ Baixar SixM-Client-v0.5.0.zip</a>
                    </div>
                </div>
                <div class="card">
                    <div class="srv-top">
                        <h3>SixM Server v0.5.0</h3>
                        <span class="badge on">218 KB · UDP 20 Hz</span>
                    </div>
                    <p>Servidor dedicado em Rust (<code>sixm-server.exe</code>) com PvP autoritativo, comandos RP/Admin/Economia, AOI 300m, Anti-Cheat v1 e suporte Docker/CasaOS.</p>
                    <div style="font-family:Consolas,monospace;font-size:.74rem;color:var(--dim);word-break:break-all;">
                        SHA-256: fccfc22d32a789eaab4f842b3860d94d8061f7367ba195dba9ef88ef80684cde
                    </div>
                    <div style="margin-top:8px;">
                        <a href="downloads/SixM-Server-v0.5.0.zip" class="btn-cyan" style="padding:9px 18px;font-size:1rem;">⬇ Baixar SixM-Server-v0.5.0.zip</a>
                    </div>
                </div>
                <div class="card orange">
                    <div class="srv-top">
                        <h3>Anti-Cheat v1 Oficial</h3>
                        <span class="badge on">Challenge SHA-256</span>
                    </div>
                    <p>Verificação criptográfica de <code>dxgi.dll</code> no handshake, detecção de módulos suspeitos, anti-teleporte/speedhack, anti-godmode, anti-kill-all e rate-limit UDP.</p>
                    <div style="font-family:Consolas,monospace;font-size:.74rem;color:var(--dim);word-break:break-all;">
                        dxgi.dll: 36373f5c87527383f6a08f236d8c87e732ff494d2bf99c5728b964e47cef30ec
                    </div>
                </div>
            </div>
        </div>
    </section>

    <section class="section" id="tutorial">
        <div class="container">
            <h2 class="sec-title">Tutorial Passo a Passo</h2>
            <p class="sec-sub">
                Em menos de 2 minutos você conecta no multiplayer sem mexer no seu single-player.
                Para agentes de IA e automação, leia também o <a href="AI-INSTALL.md" target="_blank"><strong>AI-INSTALL.md</strong></a>.
            </p>
            <div class="tut-grid">
                <div class="tut-card">
                    <img src="assets/sixm-forks.png" alt="Aba Forks do SixM Client" loading="lazy">
                    <div class="tut-card__body">
                        <div class="tut-step"><span class="tut-num">1</span> Aponte a pasta do seu Fork</div>
                        <p style="color:#D2CAE8;font-size:.94rem;">
                            Extraia o <code>SixM-Client-v0.5.0.zip</code>, abra o <strong>SixM.exe</strong> e vá na aba <strong>Forks</strong>.
                            Selecione a pasta do seu fork (VTBR, CNF, larp, larp-amd, Gimmzy) — o <code>HostAdapter</code> detecta tudo automaticamente.
                        </p>
                    </div>
                </div>
                <div class="tut-card">
                    <img src="assets/sixm-servidores.png" alt="Lista de Servidores do SixM Client" loading="lazy">
                    <div class="tut-card__body">
                        <div class="tut-step"><span class="tut-num">2</span> Escolha um Servidor ou IP Direto</div>
                        <p style="color:#D2CAE8;font-size:.94rem;">
                            Na aba <strong>Servidores</strong> (ou <strong>Conexão Direta</strong>, ex.: <code>127.0.0.1:30120</code>), clique em <strong>Conectar</strong>.
                            O SixM faz backup do seu <code>dxgi.dll</code> single-player em <code>.sp-bak</code> e ativa o proxy limpo (zero cheats).
                        </p>
                    </div>
                </div>
                <div class="tut-card">
                    <img src="assets/sixm-direta.png" alt="Conexão Direta do SixM Client" loading="lazy">
                    <div class="tut-card__body">
                        <div class="tut-step"><span class="tut-num">3</span> Hospede seu Próprio Servidor</div>
                        <p style="color:#D2CAE8;font-size:.94rem;">
                            Extraia o <code>SixM-Server-v0.5.0.zip</code>, edite o <code>server.cfg</code> (ou suba via Docker/CasaOS no Debian 24/7)
                            e execute <code>sixm-server.exe</code> liberando a porta UDP <code>30120</code>.
                        </p>
                    </div>
                </div>
                <div class="tut-card">
                    <img src="assets/sixm-hud-ingame.jpg" alt="HUD In-Game do SixM v0.5.0 com Placar F3 e Anti-Cheat OK" loading="lazy">
                    <div class="tut-card__body">
                        <div class="tut-step"><span class="tut-num">4</span> Controles Dentro do Jogo</div>
                        <p style="color:#D2CAE8;font-size:.94rem;">
                            No topo-centro aparece o status <code>AC OK | Sync ON</code>. Pressione <strong><code>Y</code></strong> para Chat e comandos RP (<code>/help</code>, <code>/cash</code>, <code>/pay</code>, <code>/me</code>, <code>/admin</code>, <code>/time</code>),
                            <strong><code>F3</code></strong> para Lista de Jogadores e <strong><code>F4</code></strong> para ocultar/mostrar o HUD — zero conflito com os atalhos do jogo/VTBR.
                        </p>
                    </div>
                </div>
            </div>
        </div>
    </section>

    <section class="section" id="recursos">
        <div class="container">
            <h2 class="sec-title">Feito para toda a comunidade de forks</h2>
            <p class="sec-sub">Uma única plataforma de conexão, gerenciamento de mods por servidor e sincronização multiplayer.</p>
            <div class="grid-3">
                <div class="card">
                    <h3>HostAdapter Agnóstico</h3>
                    <p>Detecta automaticamente o executável do motor, prefixo de variáveis de ambiente, pasta <code>bin\</code> e cache de pipelines de qualquer fork compatível.</p>
                </div>
                <div class="card pink">
                    <h3>Resources com SHA-256</h3>
                    <p>Ao clicar em Conectar, o SixM baixa apenas os pacotes necessários do servidor em cache isolado, valida o hash SHA-256 e preserva seu single-player intacto.</p>
                </div>
                <div class="card orange">
                    <h3>Pronto para Multiplayer (M2+)</h3>
                    <p>Arquitetura preparada para servidor dedicado em Rust (UDP/QUIC 20–30 Hz), sincronização de peds/veículos via <code>rvas.json</code>, chat e scripts RP.</p>
                </div>
            </div>
        </div>
    </section>

    <section class="section" id="servidores">
        <div class="container">
            <h2 class="sec-title">Servidores Públicos</h2>
            <p class="sec-sub">Lista em tempo real alimentada pela API do Master Server (<code>sixm.uilian.cloud/api.php?action=servers</code>).</p>

            <?php if (empty($servers)): ?>
                <div class="empty">
                    Nenhum servidor listado ainda.<br>
                    Abra o <strong>SixM Client</strong>, faça login e cadastre o primeiro servidor na aba <em>Criar Servidor</em>.
                </div>
            <?php else: ?>
                <div class="grid-3">
                    <?php foreach ($servers as $s): ?>
                        <div class="card pink">
                            <div class="srv-top">
                                <h3><?= h($s['name']) ?></h3>
                                <span class="badge <?= $s['is_online'] ? 'on' : 'off' ?>"><?= $s['is_online'] ? '● ONLINE' : '○ OFFLINE' ?></span>
                            </div>
                            <p><?= h($s['description'] ?: 'Servidor SixM compatível com qualquer fork.') ?></p>
                            <div class="srv-meta">
                                <span><?= h($s['region']) ?> · <?= (int)$s['players_online'] ?>/<?= (int)$s['max_players'] ?> players</span>
                                <span>@<?= h($s['owner_username']) ?></span>
                            </div>
                        </div>
                    <?php endforeach; ?>
                </div>
            <?php endif; ?>
        </div>
    </section>

    <section class="section" id="hospedar">
        <div class="container">
            <h2 class="sec-title">Hospede seu Servidor no SixM</h2>
            <p class="sec-sub">Registre seu servidor pelo SixM Client ou via API e envie heartbeats a cada 30 segundos para ficar online na lista pública.</p>
            <div class="code-box">POST https://sixm.uilian.cloud/api.php?action=heartbeat
Content-Type: application/json

{
  "server_key": "sxm_sua_chave_secreta",
  "players_online": 12,
  "max_players": 32,
  "udp_endpoint": "play.seuservidor.com:30120",
  "manifest_url": "https://seuservidor.com/sixm/manifest.json"
}</div>
        </div>
    </section>

    <footer>
        <div class="container">
            <strong style="color:#fff;">SIXM</strong> · Plataforma Multiplayer &amp; Server Browser Agnóstica a Fork ·
            <a href="#tutorial">Tutorial</a> ·
            <a href="AI-INSTALL.md" target="_blank">AI-INSTALL.md</a> ·
            <a href="api.php?action=servers" target="_blank">Master API</a> ·
            <a href="https://github.com/uiliannn/sixm" target="_blank">GitHub</a>
        </div>
    </footer>
</body>
</html>
