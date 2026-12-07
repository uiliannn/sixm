<div align="center">

# SixM

**Plataforma Multiplayer Agnóstica a Fork, Servidor Dedicado & Anti-Cheat Autoritativo**

🌐 **Idioma:** [English](README.md) · **Português (Brasil)**

[![Portal Oficial](https://img.shields.io/badge/Portal-sixm.uilian.cloud-FF2E97?style=for-the-badge)](https://sixm.uilian.cloud/)
[![Client v0.2.0](https://img.shields.io/badge/Client-v0.2.0%20(278%20KB)-22D3EE?style=for-the-badge)](https://sixm.uilian.cloud/downloads/SixM-Client-v0.2.0.zip)
[![Server v0.2.0](https://img.shields.io/badge/Server-v0.2.0%20(200%20KB)-2BE67A?style=for-the-badge)](https://sixm.uilian.cloud/downloads/SixM-Server-v0.2.0.zip)
[![Protocolo](https://img.shields.io/badge/Protocolo%20UDP-SXM1%20v2%20(20%20Hz)-FF8C1A?style=for-the-badge)](docs/ARCHITECTURE.md)

</div>

---

## O que é o SixM?

O **SixM** é uma plataforma multiplayer leve inspirada no FiveM, construída para funcionar com **todos os forks compatíveis** derivados da mesma base (incluindo **VTBR**, **CNF**, **larp**, **larp-amd**, **Gimmzy** e outros) sem alterar nem bagunçar o seu single-player.

- **Portal Oficial & Lista de Servidores ao Vivo:** [https://sixm.uilian.cloud/](https://sixm.uilian.cloud/)
- **API JSON do Master Server:** [https://sixm.uilian.cloud/api.php?action=servers](https://sixm.uilian.cloud/api.php?action=servers)
- **Documento de Arquitetura:** [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)

---

## Principais Recursos (v0.2.0 — M1–M4)

| Módulo | Destaques |
|---|---|
| **Cliente Agnóstico a Fork (`SixM.exe`)** | Detecta automaticamente qualquer fork via `HostAdapter`, baixa resources validados por SHA-256 em cache isolado e faz **swap/restore automático** do seu `dxgi.dll` de single-player (`.sp-bak`) ao entrar e sair do servidor. |
| **Proxy MP Limpo (`dxgi.dll`)** | **Zero cheats / zero mod menu.** Encaminhamento DXGI transparente para `System32\dxgi.dll`, leitor RVA cleanroom (`sixm-rvas.json`) protegido com `VirtualQuery` e auto-detecção de `title_image_base` (`0x140000000`). |
| **Anti-Cheat v1 Autoritativo** | Handshake Challenge-Response em SHA-256 FIPS 180-4 puro em Rust, whitelist de hash do `dxgi.dll`, detector de módulos suspeitos e debugger, bloqueio autoritativo de teleporte/speedhack/NaN/godmode, rate-limit UDP e ban temporário por IP. |
| **Sync 3D & HUD In-Game (M3+M4)** | Protocolo UDP `SXM1` v2 a 20 Hz, interpolação linear de 50 ms, avatares remotos sincronizados via `ped_pool`, **Nametags 3D flutuantes + barra de HP + distância**, **Chat (`T`)**, **Placar de Jogadores (`Tab`)** e **ocultar HUD (`F9`)**. |

---

## Downloads Oficiais (v0.2.0)

| Pacote | Link | Tamanho | SHA-256 |
|---|---|---|---|
| **SixM Client v0.2.0** (`SixM.exe` + `dxgi.dll` limpo) | [Baixar SixM-Client-v0.2.0.zip](https://sixm.uilian.cloud/downloads/SixM-Client-v0.2.0.zip) | 278 KB | `57d275ed8220c0bda8fcf25bdd45f23c2eba6acee47291637e5009f8f503b1a7` |
| **SixM Dedicated Server v0.2.0** (`sixm-server.exe` + `server.cfg`) | [Baixar SixM-Server-v0.2.0.zip](https://sixm.uilian.cloud/downloads/SixM-Server-v0.2.0.zip) | 200 KB | `8d9b995346d6d3060d45c2ef3cec076c6f9efcacac2c59ab561d9d97313f8929` |
| **`dxgi.dll` Oficial v0.2.0** (para `allowed_proxy_sha256`) | Incluso no ZIP do Client | 380 KB | `f94b5ec8c57db23b79fc3b926935fae4993a47429277c7b3bbf766e92f3047af` |

---

## Como Usar

### Para Jogadores
1. Baixe e extraia **[SixM-Client-v0.2.0.zip](https://sixm.uilian.cloud/downloads/SixM-Client-v0.2.0.zip)**.
2. Abra o `SixM.exe`, vá em **Forks** e aponte a pasta do seu fork (VTBR, CNF, larp, larp-amd, etc.).
3. Escolha um servidor em **Servidores** (ou informe o IP em **Conexão Direta**) e clique em **Conectar**.
4. Atalhos dentro do jogo:
   - **`T`** — Abrir caixa de chat (`Enter` envia, `Esc` cancela)
   - **`Tab`** (segurar) — Lista de jogadores com distância, coordenadas, HP e ping
   - **`F9`** — Mostrar/ocultar o HUD

### Para Donos de Servidor
1. Baixe e extraia **[SixM-Server-v0.2.0.zip](https://sixm.uilian.cloud/downloads/SixM-Server-v0.2.0.zip)**.
2. Edite o `server.cfg` (`server_name`, `bind_addr`, e opcionalmente a `server_key` gerada em `SixM.exe → Criar Servidor` para aparecer em [sixm.uilian.cloud](https://sixm.uilian.cloud/)).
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

- [`protocol/`](protocol/) — Protocolo binário UDP (`SXM1` v2) sem dependências + SHA-256 FIPS 180-4 puro em Rust
- [`server/`](server/) — Servidor dedicado UDP 20 Hz + motor Anti-Cheat v1 autoritativo
- [`runtime/`](runtime/) — Runtime de rede (`sixm_client.dll`) + header C-ABI ([`sixm_client.h`](runtime/include/sixm_client.h)) + testes de integração
- [`proxy/`](proxy/) — Proxy `dxgi.dll` limpo (zero cheats) + ponte de memória RVA segura + overlay HUD Win32
- [`client/`](client/) — App WPF Server Browser, detector de forks (`HostAdapter`), gerenciador de resources SHA-256 e swap/restore automático `.sp-bak`
- [`master/`](master/) — Master Server PHP/MySQL + landing page ([sixm.uilian.cloud](https://sixm.uilian.cloud/))
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — Arquitetura técnica completa e roadmap
