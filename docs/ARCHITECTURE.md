# SixM — Arquitetura Oficial

Plataforma multiplayer e gerenciador de servidores/recursos **agnóstico a fork** (inspirado no FiveM), compatível com o **VTBR** e com qualquer outro fork derivado da mesma base de emulação.

---

## 1. Visão e Princípios Fundamentais

1. **Agnóstico a fork:** o SixM não depende de um nome de executável nem de um prefixo fixo de variáveis de ambiente. Ele detecta e adapta qualquer instalação compatível via **HostAdapter** (`fork-profiles.json`).
2. **Compatibilidade pela build do jogo:** o que garante que dois jogadores podem jogar no mesmo servidor é o **hash da build do jogo** (`game_scarlett_master.exe`) + **versão do protocolo SixM** + **versão do `rvas.json`**, não o nome do fork.
3. **Isolamento do Single-Player:** conectar em um servidor SixM baixa os *resources* (mods, scripts, configs, mapas) em cache isolado e monta o ambiente temporariamente — sem corromper saves ou configurações locais do usuário.
4. **Integridade obrigatória:** todo binário, pacote de *resource* e atualização exige verificação **SHA-256** antes de executar ou extrair, sobre **TLS estrito**.
5. **Evolução incremental:** começar pelo **M1 (Client App + Master Server + Resources)** entregando a experiência estilo FiveM ponta-a-ponta, com o protocolo de sincronização em tempo real (**M2–M4**) já previsto na arquitetura para plugar sem reescrever a base.

---

## 2. Arquitetura Geral (4 Componentes)

```mermaid
flowchart TB
    subgraph Web["1. SixM Master Server (Web API + DB)"]
        MS["Master API\n/servers · /heartbeat · /auth"]
        DB[(MySQL / SQLite)]
        MS --- DB
    end

    subgraph Dedicated["2. SixM Dedicated Server (Rust)"]
        SRV["sixm-server\nUDP/QUIC · HTTP Resources · Heartbeat"]
        RES["resources/\n(scripts, mods, configs)"]
        SRV --- RES
    end

    subgraph Client["3. SixM Client App (C# / WPF)"]
        UI["Server Browser · Favoritos\nConexão Direta · Contas"]
        HA["HostAdapter\n(Detecta qualquer fork)"]
        RM["Resource Manager\n(Download + SHA-256 + Staging)"]
        UI --> HA
        UI --> RM
    end

    subgraph Runtime["4. SixM Runtime (C++ / Rust DLL)"]
        DLL["sixm-client.dll (via dxgi.dll)\nOverlay · Sync UDP · Scripts"]
        GAME["Jogo em Memória (D3D12 + RVAs)"]
        DLL --- GAME
    end

    SRV -- "Heartbeat (30s HTTPS)" --> MS
    UI -- "Lista de servidores (HTTPS)" --> MS
    RM -- "Baixa resources.json + pacotes" --> SRV
    HA -- "Inicia fork + injeta/stageia" --> DLL
    DLL <-- "Sync 20-30Hz (UDP/QUIC)" --> SRV
```

---

## 3. Detecção Agnóstica de Forks (`HostAdapter`)

Para funcionar no **VTBR** e em **qualquer outro fork derivado da mesma base**, o SixM não fixa caminhos ou nomes de processo. Ele usa um sistema de perfis declarativos (`host-profiles.json`) + autodetecção:

### Como o SixM reconhece uma instalação
Ao apontar uma pasta de emulador (`HostDir`), o `HostAdapter` inspeciona:
1. **Binário em `<HostDir>\bin\*.exe`:** identifica o executável principal do motor (ex.: `vtbr.exe` ou equivalente de outro fork) e consulta `<exe> --version` para extrair nome e versão.
2. **Prefixo de variáveis de ambiente:** lido do perfil detectado (ou inferido do nome do executável/scripts `.bat` na raiz do pacote, ex.: `VTBR_` ou outro prefixo `<FORK>_`).
3. **Estrutura padrão de pastas:**
   - `<HostDir>\bin\` — onde o runtime proxy (`dxgi.dll` + `sixmStuff\` / `vtbrStuff\`) precisa residir ao lado do executável do motor.
   - `<HostDir>\data\<titleid>\` — `settings.ini` e `saves\`.
   - `<HostDir>\cache\` — cache de pipelines (compartilhado para não recompilar PSOs ao trocar de servidor!).

### Exemplo de `HostProfile` (JSON)
```json
{
  "id": "vtbr",
  "display_name": "VTBR",
  "executable_rel": "bin\\vtbr.exe",
  "env_prefix": "VTBR_",
  "args_template": "run \"{game_exe}\" --console {console} --execute",
  "supports_settings_ini": true,
  "proxy_dir_rel": "bin"
}
```
> Se o usuário apontar um fork novo não listado, o `HostAdapter` gera um perfil automático detectando o `.exe` em `bin\` e o prefixo das variáveis nos `.bat` da pasta.

---

## 4. Sistema de *Resources* por Servidor (Estilo FiveM)

Cada servidor SixM publica um manifesto HTTP (`GET http(s)://<server>:<http_port>/sixm/manifest.json`):

```json
{
  "protocol_version": 1,
  "server_name": "Vitória BR Roleplay #1",
  "game_build_sha256": "...",
  "connect_udp": "play.servidor.com:30120",
  "max_players": 32,
  "resources": [
    {
      "name": "vtbr-dx12-core",
      "version": "3.1.0",
      "type": "proxy_mod",
      "sha256": "1b8b3977...",
      "size": 4242509,
      "url": "/sixm/resources/vtbr-dx12-core-3.1.0.zip"
    },
    {
      "name": "rp-hud-br",
      "version": "1.0.0",
      "type": "script_pack",
      "sha256": "...",
      "size": 182400,
      "url": "/sixm/resources/rp-hud-br-1.0.0.zip"
    }
  ]
}
```

### Fluxo de Conexão ("Conectar" com 1 clique)
1. **Pré-checagem:** verifica se o emulador não está aberto, valida versão do protocolo e compatibilidade da build do jogo.
2. **Cache por SHA-256:** baixa apenas os *resources* que ainda não existem em `%LocalAppData%\SixM\cache\resources\<sha256>\`.
3. **Verificação de integridade:** valida o SHA-256 de cada arquivo baixado (recusa se divergir ou faltar hash).
4. **Staging seguro:** prepara `<HostDir>\bin\sixm-session.json` (com `server_endpoint`, `player_token`, `player_name` e lista de *resources* ativos) e aplica os arquivos necessários preservando `vtbrConfig.ini` e backups `.bak`.
5. **Launch + Monitoramento:** inicia o fork escolhido via `HostAdapter` e monitora o processo; ao encerrar o jogo, limpa arquivos temporários de sessão mantendo o cache quente.

---

## 5. Master Server API (M1)

Pode rodar no mesmo servidor PHP 8 + MySQL (ex.: `sixm.uilian.cloud` ou subpasta `/sixm/`), usando o mesmo padrão de segurança (PDO prepared statements, tokens SHA-256, TLS estrito):

### Endpoints
| Método | Rota | Descrição |
|---|---|---|
| `GET` | `/api.php?action=servers` | Lista servidores ativos (heartbeat < 90s), filtros por `q`, `tag`, `region`, `sort=players\|name` |
| `GET` | `/api.php?action=server&id=<id>` | Detalhes completos de um servidor (regras, tags, resources, endpoint) |
| `POST` | `/api.php?action=heartbeat` | Servidor dedicado envia status a cada 30s (`server_key`, `players`, `max_players`, `map`, `tags`, `manifest_url`, `udp_endpoint`) |
| `POST` | `/api.php?action=register_server` | Dono de servidor autenticado cadastra seu servidor e recebe `server_key` |
| `POST` | `/api.php?action=login` / `register` | Conta global SixM do jogador (nick único, token Bearer 30 dias) |

### Schema MySQL (resumo)
- `sixm_users` (`id`, `username`, `email`, `password_hash`, `is_active`, `created_at`)
- `sixm_tokens` (`id`, `user_id`, `token_hash`, `expires_at`)
- `sixm_servers` (`id`, `owner_user_id`, `server_key_hash`, `name`, `description`, `region`, `tags`, `udp_endpoint`, `manifest_url`, `players_online`, `max_players`, `game_build`, `protocol_version`, `last_heartbeat`, `is_listed`)

---

## 6. Protocolo Multiplayer (M2–M4 — Preparado desde já)

Quando o **M1** estiver redondo, o `sixm-client.dll` (carregado pelo proxy `dxgi.dll` em `<HostDir>\bin\`) conecta no `sixm-server` (Rust) usando **UDP/QUIC**:

| Canal | Frequência | Conteúdo |
|---|---|---|
| **Confiável (Control)** | Sob demanda | Handshake, Auth Token, Join/Leave, Chat, Eventos de Script, Mudança de Hora/Clima |
| **Não-confiável (State)** | 20–30 Hz | `PlayerState` (pos XYZ, rot, vel, anim/flags, arma, vida, `vehicle_net_id`, assento) |
| **Entidades (M3)** | 15–20 Hz | `VehicleState` (pos, quat, vel, volante, dano, dono da entidade) |
| **Voz (M3)** | 50 Hz (20ms) | Pacotes **Opus** com atenução espacial por distância entre jogadores |

- **Interpolação no Cliente:** buffer de 50–100 ms com interpolação linear/Hermite para movimento suave mesmo com jitter de rede.
- **Sync Agnóstico a Fork:** o `sixm-client.dll` usa apenas `rvas.json` (spawn de ped, teleporte/set-coords, set-weather/time, spawn de veículo) + hook D3D12 (ImGui para chat, placar `Tab` e status de rede).

---

## 7. Estrutura de Pastas do Projeto (`G:\VTBR\sixm\`)

Projeto totalmente isolado de `G:\VTBR\filho\` e `G:\VTBR\launcher\`:

```text
G:\VTBR\sixm\
├── docs\
│   └── ARCHITECTURE.md          # Este documento
├── client\                      # App SixM estilo FiveM (C# / WPF .NET 9, single-file)
│   ├── SixM.csproj
│   ├── HostAdapter.cs           # Detecção automática de qualquer fork
│   ├── MasterClient.cs          # Comunicação com Master Server (TLS estrito)
│   ├── ResourceManager.cs       # Cache SHA-256 + staging isolado por servidor
│   └── UI\                      # Server Browser, Favoritos, Direct Connect, Config de Forks
├── master\                      # Master Server API + Painel Web (PHP 8 + MySQL)
│   ├── api.php
│   ├── index.php                # Lista web pública de servidores SixM
│   ├── schema.sql
│   └── .htaccess
├── server\                      # (M2+) Servidor Dedicado SixM em Rust (UDP/QUIC + HTTP)
│   ├── Cargo.toml
│   └── src\
└── runtime\                     # (M2+) sixm-client.dll (C++ / plugin do dxgi.dll)
```

---

## 8. Roadmap por Marcos (Começando pela Opção B — M1)

### Marco 1 — SixM Client App + Master Server + Resources *(Próximo passo)*
- [ ] **Master Server (`master/`):** API `servers`, `heartbeat`, `register_server`, `login`/`register` + schema MySQL + deploy em subdomínio dedicado.
- [ ] **SixM Client (`client/`):**
  - Tela inicial estilo FiveM (tema escuro Vice City / neon): **SERVIDORES** (busca, filtros, tags, ping, contagem de jogadores), **FAVORITOS**, **CONEXÃO DIRETA (`ip:porta`)**, **INSTALAÇÕES / FORKS** (autodetecção de VTBR e outros forks) e **CONTA SIXM**.
  - **Resource Manager:** lê `manifest.json` do servidor, baixa pacotes no cache por SHA-256, valida integridade, grava `sixm-session.json` e lança o fork detectado.
- [ ] **Servidor de Teste M1:** pequeno servidor HTTP/heartbeat de referência (pode ser um executável leve ou script) para aparecer na lista do SixM, entregar `manifest.json` e testar o fluxo **Selecionar Servidor → Baixar Resources → Iniciar Jogo** ponta-a-ponta.
- **Critério de aceite M1:** usuário aponta qualquer fork compatível + pasta do jogo, escolhe um servidor na lista do SixM, baixa automaticamente os *resources* validados por SHA-256 e abre o jogo em 1 clique — sem estragar o single-player.

### Marco 2 — PoC Multiplayer (2 Jogadores no Mapa)
- [ ] `sixm-server` (Rust) com UDP + heartbeat automático para o Master Server.
- [ ] `sixm-client.dll` lendo `sixm-session.json`, conectando via UDP, spawnando ped remoto por jogador, sincronizando posição/rotação/velocidade + chat (tecla `T`) + hora/clima.
- **Critério de aceite M2:** dois jogadores em PCs diferentes entram no mesmo servidor via SixM, se veem andando no mapa e conversam pelo chat.

### Marco 3 — Veículos, Combate e Voz
- [ ] Sincronização de veículos (entrada/saída, direção, posse de entidade), dano/armas e voz por proximidade (Opus).

### Marco 4 — Scripting & Ecossistema RP
- [ ] Runtime de scripts (Lua/JS) no servidor e no cliente + UI customizada (overlay) para criação de servidores RP completos.
