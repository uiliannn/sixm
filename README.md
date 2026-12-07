# SixM

Plataforma multiplayer, server browser e gerenciador de *resources* (estilo FiveM) **agnóstico a fork**, compatível com VTBR e qualquer outro fork derivado da mesma base de emulação.

## Documentação

- [Arquitetura Oficial](docs/ARCHITECTURE.md) — visão geral, `HostAdapter` agnóstico a fork, sistema de *resources* com SHA-256, Master Server API e protocolo multiplayer (M1–M4).

## Estrutura do Repositório

```text
sixm/
├── docs/          # Especificações técnicas e arquitetura
├── client/        # SixM Client App (C# / WPF .NET 9) — M1
├── master/        # Master Server API + Web Browser (PHP 8 + MySQL) — M1
├── server/        # Servidor Dedicado SixM (Rust, UDP/QUIC) — M2+
└── runtime/       # sixm-client.dll (plugin de sync + overlay) — M2+
```

## Roadmap

- **M1:** Master Server + SixM Client App (Server Browser, Favoritos, Conexão Direta, `HostAdapter` agnóstico a fork, download/cache de *resources* validados por SHA-256).
- **M2:** PoC Multiplayer — servidor dedicado Rust + `sixm-client.dll` (2+ jogadores no mapa + chat + hora/clima).
- **M3:** Sincronização de veículos, dano/combate e voz por proximidade (Opus).
- **M4:** Runtime de scripts (Lua/JS) e ecossistema RP.
