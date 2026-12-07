<div align="center">

# SixM

**Plataforma Multiplayer Agnóstica a Fork, Servidor Dedicado & Anti-Cheat Autoritativo**

🌐 **Idioma:** [English](README.md) · **Português (Brasil)**

[![Portal Oficial](https://img.shields.io/badge/Portal-sixm.uilian.cloud-FF2E97?style=for-the-badge)](https://sixm.uilian.cloud/)
[![Client v0.5.0](https://img.shields.io/badge/Client-v0.5.0%20(54.3%20MB)-22D3EE?style=for-the-badge)](https://sixm.uilian.cloud/downloads/SixM-Client-v0.5.0.zip)
[![Server v0.5.0](https://img.shields.io/badge/Server-v0.5.0%20(218%20KB)-2BE67A?style=for-the-badge)](https://sixm.uilian.cloud/downloads/SixM-Server-v0.5.0.zip)
[![Protocolo](https://img.shields.io/badge/Protocolo%20UDP-SXM1%20v4%20(20%20Hz)-FF8C1A?style=for-the-badge)](docs/ARCHITECTURE.md)

</div>

---

## O que é o SixM?

O **SixM** é uma plataforma multiplayer leve inspirada no FiveM, construída para funcionar com **todos os forks compatíveis** derivados da mesma base (incluindo **VTBR**, **CNF**, **larp**, **larp-amd**, **Gimmzy** e outros) sem alterar nem bagunçar o seu single-player.

- **Portal Oficial & Lista de Servidores ao Vivo:** [https://sixm.uilian.cloud/](https://sixm.uilian.cloud/)
- **API JSON do Master Server:** [https://sixm.uilian.cloud/api.php?action=servers](https://sixm.uilian.cloud/api.php?action=servers)
- **Documento de Arquitetura:** [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)

---

## Principais Recursos (v0.5.0 — M1–M10)

| Módulo | Destaques |
|---|---|
| **Cliente Agnóstico a Fork (`SixM.exe`)** | App WPF Windows x64 self-contained (não precisa instalar .NET) com Auto-Updater seguro (SemVer + TLS + SHA-256 + troca atômica), detector `HostAdapter`, cache isolado de resources e **swap/restore automático** do `dxgi.dll` single-player (`.sp-bak`). |
| **Proxy MP Limpo (`dxgi.dll`)** | **Zero cheats / zero mod menu.** Encaminhamento DXGI transparente para `System32\dxgi.dll`, leitor RVA cleanroom (`sixm-rvas.json`) com `VirtualQuery` e spawner de MetaPeds na main thread com colisão física (`CPhysical::SetVelocity`). |
| **Anti-Cheat v1 & PvP Autoritativo (M7)** | Handshake Challenge-Response em SHA-256 FIPS 180-4 puro em Rust, whitelist de hash do `dxgi.dll`, detector de módulos suspeitos e debugger, bloqueio autoritativo de teleporte/speedhack/NaN/godmode, validação de alcance/dano PvP (anti-kill-all e anti-insta-kill), rate-limit UDP e ban temporário por IP. |
| **Comandos RP, Economia, AOI & HUD Compacto (M8–M10)** | Protocolo UDP `SXM1` v4 a 20 Hz com posturas, AOI de 300 m (128+ jogadores), comandos RP/Admin/Economia (`/help`, `/players`, `/cash`, `/pay`, `/me`, `/ooc`, `/respawn`, `/admin`, `/time`, `/weather`, `/kick`, `/ban`), Docker/CasaOS para servidor Debian 24/7 e HUD compacto sem conflitos (**`Y`** Chat, **`F3`** Jogadores, **`F4`** HUD). |

---

## Downloads Oficiais (v0.5.0)

| Pacote | Link | Tamanho | SHA-256 |
|---|---|---|---|
| **SixM Client v0.5.0** (`SixM.exe` self-contained + `dxgi.dll` limpo) | [Baixar SixM-Client-v0.5.0.zip](https://sixm.uilian.cloud/downloads/SixM-Client-v0.5.0.zip) | 54.3 MB | `6227b4d27e69c9eed65d34311468b39945f3cf8e0522b358e7716a9a83385a6c` |
| **SixM Dedicated Server v0.5.0** (`sixm-server.exe` + `server.cfg`) | [Baixar SixM-Server-v0.5.0.zip](https://sixm.uilian.cloud/downloads/SixM-Server-v0.5.0.zip) | 218 KB | `fccfc22d32a789eaab4f842b3860d94d8061f7367ba195dba9ef88ef80684cde` |
| **`dxgi.dll` Oficial v0.5.0** (para `allowed_proxy_sha256`) | Incluso no ZIP do Client | 396 KB | `36373f5c87527383f6a08f236d8c87e732ff494d2bf99c5728b964e47cef30ec` |

---

## Como Usar

### Para Jogadores
1. Baixe e extraia **[SixM-Client-v0.5.0.zip](https://sixm.uilian.cloud/downloads/SixM-Client-v0.5.0.zip)**.
2. Abra o `SixM.exe`, vá em **Forks** e aponte a pasta do seu fork (VTBR, CNF, larp, larp-amd, etc.).
3. Escolha um servidor em **Servidores** (ou informe o IP em **Conexão Direta**) e clique em **Conectar**.
4. Atalhos dentro do jogo (100% livres de conflito com o jogo e VTBR):
   - **`Y`** — Abrir caixa de chat (`Enter` envia, `Esc` cancela; suporta `/help`, `/cash`, `/pay`, `/me`, `/admin`, `/time`)
   - **`F3`** — Abrir/fechar lista de jogadores com distância, coordenadas, HP e ping
   - **`F4`** — Mostrar/ocultar o HUD

### Para Donos de Servidor (Windows ou Docker/CasaOS Linux)
1. Baixe e extraia **[SixM-Server-v0.5.0.zip](https://sixm.uilian.cloud/downloads/SixM-Server-v0.5.0.zip)** (ou rode 24/7 no Debian/CasaOS usando [`docker-compose.yml`](docker-compose.yml) — veja [`docker/README.md`](docker/README.md)).
2. Edite o `server.cfg` (`server_name`, `admin_password`, `bind_addr`, e opcionalmente a `server_key` gerada em `SixM.exe → Criar Servidor` para aparecer em [sixm.uilian.cloud](https://sixm.uilian.cloud/)).
3. Execute `sixm-server.exe` e libere a porta UDP `30120`.

---

## Compilando do Código-Fonte

O workspace Rust tem **zero dependências externas** (apenas `std` + Win32 FFI).

```powershell
# Rodar todos os testes (protocolo, NIST SHA-256, sync 2 jogadores, Anti-Cheat v1, projecao 3D)
cargo test --workspace

# Compilar servidor dedicado, runtime C-ABI e proxy dxgi.dll limpo
cargo build --release --workspace

# Publicar o SixM Client (WPF .NET 9)
dotnet publish client\SixM.csproj -c Release -r win-x64 --self-contained false -p:PublishSingleFile=true -o client\dist
```

## Estrutura do Repositório

- [`protocol/`](protocol/) — Protocolo binário UDP (`SXM1` v3) sem dependências + SHA-256 FIPS 180-4 puro em Rust
- [`server/`](server/) — Servidor dedicado UDP 20 Hz + motor Anti-Cheat v1 autoritativo
- [`runtime/`](runtime/) — Runtime de rede (`sixm_client.dll`) + header C-ABI ([`sixm_client.h`](runtime/include/sixm_client.h)) + testes de integração
- [`proxy/`](proxy/) — Proxy `dxgi.dll` limpo (zero cheats) + ponte de memória RVA segura + overlay HUD Win32
- [`client/`](client/) — App WPF Server Browser, detector de forks (`HostAdapter`), gerenciador de resources SHA-256 e swap/restore automático `.sp-bak`
- [`master/`](master/) — Master Server PHP/MySQL + landing page ([sixm.uilian.cloud](https://sixm.uilian.cloud/))
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — Arquitetura técnica completa e roadmap
