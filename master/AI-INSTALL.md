# SixM — AI Agent & Automation Installation Guide (`AI-INSTALL.md`)

> **Canonical URL:** https://sixm.uilian.cloud/AI-INSTALL.md  
> **GitHub Repository:** https://github.com/uiliannn/sixm  
> **Latest Version:** `v0.5.0` (Protocol `SXM1` v4 · UDP 20 Hz · Authoritative Anti-Cheat v1 · PvP · RP Commands · AOI 300 m · Docker/CasaOS)

This document is written for **AI coding agents, CI pipelines, and automated installers** that need to download, verify, install, configure, or build **SixM** executables (`SixM.exe`, `runtime\dxgi.dll`, and `sixm-server.exe`) on Windows x64.

---

## 1. Official Release Artifacts (v0.5.0)

Always verify SHA-256 checksums before extracting or executing any binary.

| Artifact | Direct URL | Expected SHA-256 |
|---|---|---|
| **SixM Client v0.5.0** | `https://sixm.uilian.cloud/downloads/SixM-Client-v0.5.0.zip` | `6227b4d27e69c9eed65d34311468b39945f3cf8e0522b358e7716a9a83385a6c` *(see `api.php?action=client_manifest` for latest)* |
| **SixM Server v0.5.0** | `https://sixm.uilian.cloud/downloads/SixM-Server-v0.5.0.zip` | `fccfc22d32a789eaab4f842b3860d94d8061f7367ba195dba9ef88ef80684cde` *(see live page for latest)* |
| **GitHub Releases** | `https://github.com/uiliannn/sixm/releases/latest` | Match release notes |
| **Clean `dxgi.dll` v0.5.0** | Inside `SixM-Client-v0.5.0.zip` → `runtime\dxgi.dll` | `36373f5c87527383f6a08f236d8c87e732ff494d2bf99c5728b964e47cef30ec` |

> **Important:** The latest SHA-256 values for `SixM-Client-v0.5.0.zip` and `SixM-Server-v0.5.0.zip` are also published on https://sixm.uilian.cloud/#downloads and https://github.com/uiliannn/sixm/releases/tag/v0.5.0.

---

## 2. Installing SixM Client (`SixM.exe`) via PowerShell

Requirements: Windows 10/11 x64 (`SixM.exe` is self-contained, no .NET runtime install needed) and any compatible game fork folder (e.g., **VTBR**, **CNF**, **larp**, **larp-amd**, **Gimmzy**).

```powershell
$ErrorActionPreference = 'Stop'
$installDir = "C:\SixM\Client"
New-Item -ItemType Directory -Path $installDir -Force | Out-Null

$zipPath = "$installDir\SixM-Client-v0.5.0.zip"
Invoke-WebRequest -Uri "https://sixm.uilian.cloud/downloads/SixM-Client-v0.5.0.zip" -OutFile $zipPath

# Verify SHA-256 of runtime\dxgi.dll after extraction
Expand-Archive -Path $zipPath -DestinationPath $installDir -Force
$dllHash = (Get-FileHash "$installDir\runtime\dxgi.dll" -Algorithm SHA256).Hash.ToLower()
if ($dllHash -ne "36373f5c87527383f6a08f236d8c87e732ff494d2bf99c5728b964e47cef30ec") {
    throw "Unexpected dxgi.dll hash: $dllHash"
}
Write-Output "SixM Client installed cleanly at $installDir"
```

### Expected Client Folder Structure
```text
C:\SixM\Client\
├── SixM.exe                       # WPF Server Browser & Fork Auto-Detector
├── LEIA-ME.txt
└── runtime\
    ├── dxgi.dll                   # Clean MP proxy (zero cheats, Anti-Cheat v1, 3D HUD)
    ├── sixm-rvas.example.json     # Cleanroom RVA schema template
    └── sixm-rvas.json             # (Optional) Build-specific clean RVAs for 3D sync
```

### How `SixM.exe` Manages the Fork Directory Safely
1. User (or agent) selects the fork root directory in **Forks** (any directory containing `bin\<fork>.exe`, e.g., `bin\vtbr.exe`, `bin\larp.exe`, `bin\cnf.exe`).
2. When clicking **Conectar**:
   - Any existing single-player `<ForkDir>\bin\dxgi.dll` is safely backed up to `<ForkDir>\bin\dxgi.dll.sp-bak`.
   - `runtime\dxgi.dll`, `sixm-session.json`, and (if present) `runtime\sixm-rvas.json` are staged into `<ForkDir>\bin\`.
   - A marker `<ForkDir>\bin\.sixm_proxy_active` is created.
3. When the game exits (or on next `SixM.exe` startup after a crash):
   - SixM deletes the staged MP files and restores `dxgi.dll.sp-bak` → `dxgi.dll` automatically.

---

## 3. Installing & Running SixM Dedicated Server (`sixm-server.exe`)

```powershell
$ErrorActionPreference = 'Stop'
$srvDir = "C:\SixM\Server"
New-Item -ItemType Directory -Path $srvDir -Force | Out-Null

$zipPath = "$srvDir\SixM-Server-v0.5.0.zip"
Invoke-WebRequest -Uri "https://sixm.uilian.cloud/downloads/SixM-Server-v0.5.0.zip" -OutFile $zipPath
Expand-Archive -Path $zipPath -DestinationPath $srvDir -Force

# Open Windows Firewall UDP 30120 (run as Administrator)
# New-NetFirewallRule -DisplayName "SixM UDP 30120" -Direction Inbound -Protocol UDP -LocalPort 30120 -Action Allow

Set-Location $srvDir
.\sixm-server.exe
```

### `server.cfg` Reference
```ini
bind_addr = 0.0.0.0:30120
server_name = Meu Servidor SixM
max_players = 32
tick_rate = 20
start_hour = 16
start_minute = 30
weather_id = 0

# Optional: register server in SixM.exe -> Criar Servidor to obtain a server_key
master_url = https://sixm.uilian.cloud/api.php?action=heartbeat
server_key =
public_udp = play.seudominio.com:30120
manifest_url =

# Authoritative Anti-Cheat v1
anticheat_enabled = true
allowed_proxy_sha256 = 36373f5c87527383f6a08f236d8c87e732ff494d2bf99c5728b964e47cef30ec
require_clean_modules = true
max_speed_mps = 120.0
max_teleport_dist = 80.0
max_health = 200
max_violations = 5
max_packets_per_sec = 60
ban_seconds = 300
```

> **Note for AI Agents:** Multiple official `dxgi.dll` hashes can be whitelisted by separating them with commas in `allowed_proxy_sha256`. Leave empty only in local dev mode.

---

## 4. Master Server HTTP API

- **List online servers:** `GET https://sixm.uilian.cloud/api.php?action=servers`
- **Send server heartbeat (every 30s):** `POST https://sixm.uilian.cloud/api.php?action=heartbeat`
  ```json
  {
    "server_key": "sxm_...",
    "players_online": 4,
    "max_players": 32,
    "udp_endpoint": "play.seudominio.com:30120",
    "manifest_url": "https://seudominio.com/sixm/manifest.json"
  }
  ```

---

## 5. Building from Source (Zero External Rust Crates)

Requirements: Rust MSVC toolchain (`stable-x86_64-pc-windows-msvc`) + .NET 9 SDK.

```powershell
git clone https://github.com/uiliannn/sixm.git
Set-Location sixm

$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-msvc'
cargo test --workspace
cargo build --release --workspace

# Output binaries:
#   target\release\sixm-server.exe
#   target\release\dxgi.dll
#   target\release\sixm_client.dll

# Publish WPF Client:
dotnet publish client\SixM.csproj -c Release -r win-x64 --self-contained false -p:PublishSingleFile=true -o client\dist
Copy-Item target\release\dxgi.dll client\dist\runtime\dxgi.dll -Force
```

---

## 6. Diagnostics & Logs

- **In-game runtime log:** `<ForkDir>\bin\sixm_runtime.log`
  - Confirms `dxgi.dll` SHA-256, `ac_flags=0x0`, RVA profile load, UDP handshake, `main_tick` hook, and any Anti-Cheat kick code (`1001`–`1007`).
- **In-game hotkeys (100% conflict-free):**
  - `Y` — Chat input (`Enter` send, `Esc` cancel; supports `/help`, `/players`, `/cash`, `/pay`, `/me`, `/ooc`, `/respawn`, `/admin`, `/time`, `/weather`, `/kick`, `/ban`)
  - `F3` — Toggle player list with coordinates, distance, `[Carro]` badge, HP, and ping
  - `F4` — Toggle HUD visibility
