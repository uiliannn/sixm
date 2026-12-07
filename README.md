<div align="center">

# SixM

**Fork-Agnostic Multiplayer Platform, Dedicated Server & Authoritative Anti-Cheat**

🌐 **Language:** **English** · [Português (Brasil)](README.pt-BR.md)

[![Website](https://img.shields.io/badge/Portal-sixm.uilian.cloud-FF2E97?style=for-the-badge)](https://sixm.uilian.cloud/)
[![Client v0.4.0](https://img.shields.io/badge/Client-v0.4.0%20(278%20KB)-22D3EE?style=for-the-badge)](https://sixm.uilian.cloud/downloads/SixM-Client-v0.4.0.zip)
[![Server v0.4.0](https://img.shields.io/badge/Server-v0.4.0%20(200%20KB)-2BE67A?style=for-the-badge)](https://sixm.uilian.cloud/downloads/SixM-Server-v0.4.0.zip)
[![Protocol](https://img.shields.io/badge/UDP%20Protocol-SXM1%20v3%20(20%20Hz)-FF8C1A?style=for-the-badge)](docs/ARCHITECTURE.md)

</div>

---

## What is SixM?

**SixM** is a lightweight, FiveM-inspired multiplayer platform designed to work across **all compatible forks** derived from the same base (including **VTBR**, **CNF**, **larp**, **larp-amd**, **Gimmzy**, and others) without touching or breaking your single-player setup.

- **Official Portal & Live Server Browser:** [https://sixm.uilian.cloud/](https://sixm.uilian.cloud/)
- **Master Server JSON API:** [https://sixm.uilian.cloud/api.php?action=servers](https://sixm.uilian.cloud/api.php?action=servers)
- **Architecture Document:** [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)

---

## Key Features (v0.4.0 — M1–M4)

| Module | Highlights |
|---|---|
| **Fork-Agnostic Client (`SixM.exe`)** | Auto-detects any fork via `HostAdapter`, manages SHA-256-verified server resources in an isolated cache, and automatically swaps/restores your single-player `dxgi.dll` (`.sp-bak`) on join/exit. |
| **Clean MP Proxy (`dxgi.dll`)** | **Zero cheats / zero trainer code.** Transparent DXGI forwarding to `System32\dxgi.dll`, cleanroom RVA reader (`sixm-rvas.json`) with `VirtualQuery` safety, and automatic `title_image_base` (`0x140000000`) detection. |
| **Authoritative Anti-Cheat v1** | Pure-Rust FIPS 180-4 SHA-256 challenge-response handshake, `dxgi.dll` hash whitelist, loaded-module & debugger integrity scan, server-side teleport/speedhack/NaN/godmode rejection, UDP rate limiting, and temporary IP bans. |
| **3D World Sync & In-Game HUD (M3+M4)** | 20 Hz UDP sync (`SXM1` v3), 50 ms linear interpolation, remote ped avatar positioning via `ped_pool`, 3D world-to-screen floating **Nametags + HP bars + distance**, interactive **Chat (`T`)**, **Player List (`Tab`)**, and **HUD toggle (`F9`)**. |

---

## Official Downloads (v0.4.0)

| Package | Link | Size | SHA-256 |
|---|---|---|---|
| **SixM Client v0.4.0** (`SixM.exe` + clean `dxgi.dll`) | [Download SixM-Client-v0.4.0.zip](https://sixm.uilian.cloud/downloads/SixM-Client-v0.4.0.zip) | 289 KB | `9136fe063f49b909ebf5609a79f2cd5dbf800201784753f0c01c9b3a2ecfac75` |
| **SixM Dedicated Server v0.4.0** (`sixm-server.exe` + `server.cfg`) | [Download SixM-Server-v0.4.0.zip](https://sixm.uilian.cloud/downloads/SixM-Server-v0.4.0.zip) | 201 KB | `cb8eb7c04be1c4fcd22f312db790db257a7974cb2ae8eeb2d303971ad7df98b3` |
| **Official Clean `dxgi.dll` v0.4.0** (for `allowed_proxy_sha256`) | Included in Client ZIP | 380 KB | `32526c25be75f87c658a34c36803a124432e3303697fb8843d2357f1edab6e1b` |

---

## Quick Start

### Players
1. Download and extract **[SixM-Client-v0.4.0.zip](https://sixm.uilian.cloud/downloads/SixM-Client-v0.4.0.zip)**.
2. Run `SixM.exe`, open **Forks**, and point it to your fork folder (VTBR, CNF, larp, larp-amd, etc.).
3. Pick a server from **Servidores** (or enter an IP in **Conexão Direta**) and click **Conectar**.
4. In-game hotkeys:
   - **`T`** — Open chat input (`Enter` to send, `Esc` to cancel)
   - **`Tab`** (hold) — Player list with distance, coordinates, HP, and ping
   - **`F9`** — Toggle HUD overlay

### Server Owners
1. Download and extract **[SixM-Server-v0.4.0.zip](https://sixm.uilian.cloud/downloads/SixM-Server-v0.4.0.zip)**.
2. Edit `server.cfg` (set `server_name`, `bind_addr`, and optionally `server_key` from `SixM.exe → Criar Servidor` to list on [sixm.uilian.cloud](https://sixm.uilian.cloud/)).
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
