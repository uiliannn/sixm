<div align="center">

# SixM

**Fork-Agnostic Multiplayer Platform, Dedicated Server & Authoritative Anti-Cheat**

🌐 **Language:** **English** · [Português (Brasil)](README.pt-BR.md)

[![Website](https://img.shields.io/badge/Portal-sixm.uilian.cloud-FF2E97?style=for-the-badge)](https://sixm.uilian.cloud/)
[![Client v0.5.0](https://img.shields.io/badge/Client-v0.5.0%20(54.3%20MB)-22D3EE?style=for-the-badge)](https://sixm.uilian.cloud/downloads/SixM-Client-v0.5.0.zip)
[![Server v0.5.0](https://img.shields.io/badge/Server-v0.5.0%20(218%20KB)-2BE67A?style=for-the-badge)](https://sixm.uilian.cloud/downloads/SixM-Server-v0.5.0.zip)
[![Protocol](https://img.shields.io/badge/UDP%20Protocol-SXM1%20v4%20(20%20Hz)-FF8C1A?style=for-the-badge)](docs/ARCHITECTURE.md)

</div>

---

## What is SixM?

**SixM** is a lightweight, FiveM-inspired multiplayer platform designed to work across **all compatible forks** derived from the same base (including **VTBR**, **CNF**, **larp**, **larp-amd**, **Gimmzy**, and others) without touching or breaking your single-player setup.

- **Official Portal & Live Server Browser:** [https://sixm.uilian.cloud/](https://sixm.uilian.cloud/)
- **Master Server JSON API:** [https://sixm.uilian.cloud/api.php?action=servers](https://sixm.uilian.cloud/api.php?action=servers)
- **Architecture Document:** [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)

---

## Key Features (v0.5.0 — M1–M10)

| Module | Highlights |
|---|---|
| **Fork-Agnostic Client (`SixM.exe`)** | Self-contained Windows x64 WPF app with auto-updater (strict SemVer + TLS + SHA-256 + atomic replace), `HostAdapter` fork auto-detection, isolated resource cache, and automatic `.sp-bak` swap/restore on join/exit. |
| **Clean MP Proxy (`dxgi.dll`)** | **Zero cheats / zero trainer code.** Transparent DXGI forwarding to `System32\dxgi.dll`, cleanroom RVA reader (`sixm-rvas.json`) with `VirtualQuery` safety, and main-thread remote MetaPed spawner with physics collision (`CPhysical::SetVelocity`). |
| **Authoritative Anti-Cheat v1 & PvP (M7)** | Pure-Rust FIPS 180-4 SHA-256 challenge-response handshake, `dxgi.dll` hash whitelist, loaded-module & debugger scan, server-side teleport/speedhack/NaN/godmode rejection, authoritative PvP damage/range validation (anti-kill-all & anti-insta-kill), UDP rate limiting, and temporary IP bans. |
| **RP Commands, Economy, AOI & Compact HUD (M8–M10)** | `SXM1` v4 protocol at 20 Hz with posture flags, 300 m Area-of-Interest (128+ players), RP/Admin/Economy commands (`/help`, `/players`, `/cash`, `/pay`, `/me`, `/ooc`, `/respawn`, `/admin`, `/time`, `/weather`, `/kick`, `/ban`), Docker/CasaOS Debian 24/7 server support, and conflict-free compact HUD (**`Y`** Chat, **`F3`** Players, **`F4`** HUD). |

---

## Official Downloads (v0.5.0)

| Package | Link | Size | SHA-256 |
|---|---|---|---|
| **SixM Client v0.5.0** (`SixM.exe` self-contained + clean `dxgi.dll`) | [Download SixM-Client-v0.5.0.zip](https://sixm.uilian.cloud/downloads/SixM-Client-v0.5.0.zip) | 54.3 MB | `6227b4d27e69c9eed65d34311468b39945f3cf8e0522b358e7716a9a83385a6c` |
| **SixM Dedicated Server v0.5.0** (`sixm-server.exe` + `server.cfg`) | [Download SixM-Server-v0.5.0.zip](https://sixm.uilian.cloud/downloads/SixM-Server-v0.5.0.zip) | 218 KB | `fccfc22d32a789eaab4f842b3860d94d8061f7367ba195dba9ef88ef80684cde` |
| **Official Clean `dxgi.dll` v0.5.0** (for `allowed_proxy_sha256`) | Included in Client ZIP | 396 KB | `36373f5c87527383f6a08f236d8c87e732ff494d2bf99c5728b964e47cef30ec` |

---

## Quick Start

### Players
1. Download and extract **[SixM-Client-v0.5.0.zip](https://sixm.uilian.cloud/downloads/SixM-Client-v0.5.0.zip)**.
2. Run `SixM.exe`, open **Forks**, and point it to your fork folder (VTBR, CNF, larp, larp-amd, etc.).
3. Pick a server from **Servidores** (or enter an IP in **Conexão Direta**) and click **Conectar**.
4. In-game hotkeys (100% conflict-free with game/VTBR controls):
   - **`Y`** — Open chat input (`Enter` to send, `Esc` to cancel; supports `/help`, `/cash`, `/pay`, `/me`, `/admin`, `/time`)
   - **`F3`** — Toggle player list with distance, coordinates, HP, and ping
   - **`F4`** — Toggle HUD overlay

### Server Owners (Windows or Docker/CasaOS Linux)
1. Download and extract **[SixM-Server-v0.5.0.zip](https://sixm.uilian.cloud/downloads/SixM-Server-v0.5.0.zip)** (or deploy 24/7 on Debian/CasaOS using [`docker-compose.yml`](docker-compose.yml) — see [`docker/README.md`](docker/README.md)).
2. Edit `server.cfg` (set `server_name`, `admin_password`, `bind_addr`, and optionally `server_key` from `SixM.exe → Criar Servidor` to list on [sixm.uilian.cloud](https://sixm.uilian.cloud/)).
3. Run `sixm-server.exe` and open UDP port `30120`.

---

## Building from Source

The Rust workspace has **zero external crate dependencies** (only Rust `std` + Win32 FFI).

```powershell
# Run all unit & integration tests (protocol, NIST SHA-256, 2-player UDP sync, Anti-Cheat v1, 3D projection)
cargo test --workspace

# Build release server, C-ABI runtime, and clean dxgi.dll proxy
cargo build --release --workspace

# Publish SixM Client (WPF .NET 9)
dotnet publish client\SixM.csproj -c Release -r win-x64 --self-contained false -p:PublishSingleFile=true -o client\dist
```

## Repository Layout

- [`protocol/`](protocol/) — Zero-dep binary UDP protocol (`SXM1` v3) & pure-Rust FIPS 180-4 SHA-256
- [`server/`](server/) — Dedicated 20 Hz UDP server + authoritative Anti-Cheat v1 engine
- [`runtime/`](runtime/) — Client networking runtime (`sixm_client.dll`) + C-ABI header ([`sixm_client.h`](runtime/include/sixm_client.h)) + integration tests
- [`proxy/`](proxy/) — Clean, cheat-free `dxgi.dll` proxy + safe RVA memory bridge + Win32 HUD overlay
- [`client/`](client/) — WPF Server Browser, Fork Auto-Detector (`HostAdapter`), SHA-256 Resource Manager & automatic `.sp-bak` swap/restore
- [`master/`](master/) — PHP/MySQL Master Server API + landing page ([sixm.uilian.cloud](https://sixm.uilian.cloud/))
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — Full technical architecture & roadmap
