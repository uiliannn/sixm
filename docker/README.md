# SixM Dedicated Server — Docker / CasaOS (Debian)

Rode o **SixM Dedicated Server** 24/7 no seu servidor **Debian + CasaOS** com menos de **5 MB de RAM**.

## 1. Subir no Debian / CasaOS (via SSH)

```bash
git clone https://github.com/uiliannn/sixm.git /DATA/AppData/sixm-src
cd /DATA/AppData/sixm-src
mkdir -p /DATA/AppData/sixm-server
docker compose up -d --build
```

Na primeira execução, o container gera automaticamente `/DATA/AppData/sixm-server/server.cfg`.

## 2. Configurar `server.cfg` (IP Fixo + Master Server + Anti-Cheat v1)

Edite `/DATA/AppData/sixm-server/server.cfg`:

```ini
bind_addr = 0.0.0.0:30120
server_name = SixM Brasil FreeRoam 24/7
max_players = 128
tick_rate = 20
aoi_radius_m = 300.0
admin_password = sua_senha_admin_forte

# Cadastre o servidor no SixM.exe -> Criar Servidor para obter sua server_key
master_url = https://sixm.uilian.cloud/api.php?action=heartbeat
server_key = sxm_sua_chave_aqui
public_udp = SEU_IP_FIXO:30120

# Anti-Cheat v1 (whitelist oficial do dxgi.dll v0.5.0)
anticheat_enabled = true
allowed_proxy_sha256 = 8ba6ef1546d5a952a7f26fe5a1bfbc47425a9ad1845894e8f1a18dacfdfc6a7c
require_clean_modules = true
```

Reinicie o container para aplicar:
```bash
docker compose restart
docker logs -f sixm-server
```

## 3. Liberar Porta UDP `30120` no Debian

```bash
sudo ufw allow 30120/udp
```

*(Se o roteador faz NAT para o Debian, certifique-se de que **UDP 30120** também está encaminhada para o IP interno do Debian.)*
