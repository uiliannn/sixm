using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Threading.Tasks;

namespace SixM
{
    public sealed class ServerResourceItem
    {
        [JsonPropertyName("name")] public string Name { get; set; } = "";
        [JsonPropertyName("version")] public string Version { get; set; } = "";
        [JsonPropertyName("type")] public string Type { get; set; } = "proxy_mod";
        [JsonPropertyName("sha256")] public string Sha256 { get; set; } = "";
        [JsonPropertyName("size")] public long Size { get; set; }
        [JsonPropertyName("url")] public string Url { get; set; } = "";
    }

    public sealed class ServerManifest
    {
        [JsonPropertyName("protocol_version")] public int ProtocolVersion { get; set; } = 1;
        [JsonPropertyName("server_name")] public string ServerName { get; set; } = "";
        [JsonPropertyName("connect_udp")] public string ConnectUdp { get; set; } = "";
        [JsonPropertyName("resources")] public List<ServerResourceItem> Resources { get; set; } = new();
    }

    public static class ResourceManager
    {
        private static readonly string CacheRoot = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "SixM", "cache", "resources");

        public static bool IsValidSha256Hex(string sha)
        {
            if (string.IsNullOrWhiteSpace(sha) || sha.Length != 64) return false;
            foreach (char c in sha)
            {
                bool hex = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
                if (!hex) return false;
            }
            return true;
        }

        public static string ComputeSha256(string path)
        {
            using var s = File.OpenRead(path);
            return Convert.ToHexString(SHA256.HashData(s)).ToLowerInvariant();
        }

        /// <summary>
        /// Prepara a sessao SixM para conectar a um servidor:
        /// - Bloqueia se o emulador estiver aberto
        /// - Baixa resources do manifest (se houver) validando SHA-256 obrigatorio
        /// - Grava sixm-session.json em bin\ para o runtime ler
        /// </summary>
        public static async Task<(bool Ok, string Message, string SessionJsonPath)> PrepareConnectionAsync(
            ServerEntry server,
            HostInstallation host,
            string playerName,
            IProgress<string> status = null)
        {
            if (host == null || !File.Exists(host.FullExecutablePath))
                return (false, "Nenhuma instalacao de fork valida selecionada. Configure em INSTALACOES (FORKS).", "");

            if (HostAdapter.IsHostRunning(host))
                return (false, $"Feche o emulador ({host.ProcessName}.exe) antes de conectar.", "");

            var stagedResources = new List<object>();

            if (!string.IsNullOrWhiteSpace(server.ManifestUrl))
            {
                try
                {
                    status?.Report($"Lendo manifesto de {server.Name}...");
                    string json = await MasterClient.SharedHttp.GetStringAsync(server.ManifestUrl);
                    var manifest = JsonSerializer.Deserialize<ServerManifest>(json, new JsonSerializerOptions
                    {
                        PropertyNameCaseInsensitive = true
                    });

                    if (manifest?.Resources != null && manifest.Resources.Count > 0)
                    {
                        var baseUri = new Uri(server.ManifestUrl);
                        foreach (var res in manifest.Resources)
                        {
                            if (!IsValidSha256Hex(res.Sha256))
                                return (false, $"Resource '{res.Name}' sem sha256 valido: conexao bloqueada.", "");

                            string sha = res.Sha256.ToLowerInvariant();
                            string resCacheDir = Path.Combine(CacheRoot, sha);
                            string cachedZip = Path.Combine(resCacheDir, "package.zip");
                            Directory.CreateDirectory(resCacheDir);

                            if (!File.Exists(cachedZip) || !string.Equals(ComputeSha256(cachedZip), sha, StringComparison.OrdinalIgnoreCase))
                            {
                                status?.Report($"Baixando resource {res.Name} v{res.Version}...");
                                string dlUrl = Uri.TryCreate(res.Url, UriKind.Absolute, out _)
                                    ? res.Url
                                    : new Uri(baseUri, res.Url).ToString();

                                string tmp = cachedZip + ".new";
                                using (var resp = await MasterClient.SharedHttp.GetAsync(dlUrl))
                                {
                                    resp.EnsureSuccessStatusCode();
                                    await using var src = await resp.Content.ReadAsStreamAsync();
                                    await using var dst = File.Create(tmp);
                                    await src.CopyToAsync(dst);
                                }

                                string gotSha = await Task.Run(() => ComputeSha256(tmp));
                                if (!string.Equals(gotSha, sha, StringComparison.OrdinalIgnoreCase))
                                {
                                    File.Delete(tmp);
                                    return (false, $"Falha SHA-256 no resource '{res.Name}'.", "");
                                }
                                File.Move(tmp, cachedZip, overwrite: true);
                            }

                            stagedResources.Add(new { res.Name, res.Version, res.Type, sha256 = sha, cache_path = cachedZip });
                        }
                    }
                }
                catch (Exception ex)
                {
                    return (false, $"Falha ao carregar manifesto do servidor: {ex.Message}", "");
                }
            }

            Directory.CreateDirectory(host.BinDir);
            string sessionPath = Path.Combine(host.BinDir, "sixm-session.json");
            var sessionObj = new
            {
                sixm_protocol = 1,
                server_id = server.Id,
                server_name = server.Name,
                udp_endpoint = server.UdpEndpoint,
                manifest_url = server.ManifestUrl,
                player_name = string.IsNullOrWhiteSpace(playerName) ? "JogadorSixM" : playerName,
                host_display = host.DisplayName,
                host_prefix = host.EnvPrefix,
                resources = stagedResources,
                created_at = DateTime.UtcNow.ToString("o")
            };

            File.WriteAllText(sessionPath, JsonSerializer.Serialize(sessionObj, new JsonSerializerOptions { WriteIndented = true }), new UTF8Encoding(false));

            // Stageia o dxgi.dll limpo do SixM (zero cheats) preservando qualquer dxgi.dll single-player em .sp-bak
            var (proxyOk, proxyMsg) = StageCleanProxy(host);
            if (!proxyOk)
                return (false, proxyMsg, "");

            status?.Report("Sessao SixM pronta (proxy limpo ativo)!");
            return (true, "Pronto para iniciar.", sessionPath);
        }

        public static string FindCleanProxyDll()
        {
            string exeDir = Path.GetDirectoryName(Environment.ProcessPath ?? "") ?? AppContext.BaseDirectory;
            string[] candidates =
            {
                Path.Combine(exeDir, "dxgi.dll"),
                Path.Combine(exeDir, "runtime", "dxgi.dll"),
                Path.GetFullPath(Path.Combine(exeDir, "..", "..", "target", "release", "dxgi.dll")),
                @"G:\VTBR\sixm\target\release\dxgi.dll"
            };
            return candidates.FirstOrDefault(File.Exists);
        }

        public static (bool Ok, string Message) StageCleanProxy(HostInstallation host)
        {
            string cleanDll = FindCleanProxyDll();
            if (string.IsNullOrWhiteSpace(cleanDll))
                return (false, "dxgi.dll limpo do SixM nao encontrado ao lado do SixM.exe.");

            string targetDll = Path.Combine(host.BinDir, "dxgi.dll");
            string spBak = targetDll + ".sp-bak";
            string marker = Path.Combine(host.BinDir, ".sixm_proxy_active");

            try
            {
                // Se ja existir um dxgi.dll single-player (ex.: mod menu) e ainda nao estiver em sessao SixM, salva em .sp-bak
                if (File.Exists(targetDll) && !File.Exists(marker) && !File.Exists(spBak))
                {
                    File.Move(targetDll, spBak, overwrite: true);
                }

                string staged = targetDll + ".new";
                File.Copy(cleanDll, staged, overwrite: true);
                File.Move(staged, targetDll, overwrite: true);

                string rvaSrc = Path.Combine(Path.GetDirectoryName(cleanDll) ?? "", "sixm-rvas.json");
                if (File.Exists(rvaSrc))
                {
                    File.Copy(rvaSrc, Path.Combine(host.BinDir, "sixm-rvas.json"), overwrite: true);
                }

                File.WriteAllText(marker, ComputeSha256(targetDll));
                return (true, "");
            }
            catch (Exception ex)
            {
                return (false, "Erro ao preparar dxgi.dll limpo do SixM: " + ex.Message);
            }
        }

        public static void RestoreAfterSession(HostInstallation host)
        {
            if (host == null || HostAdapter.IsHostRunning(host)) return;

            string binDir = host.BinDir;
            string marker = Path.Combine(binDir, ".sixm_proxy_active");
            if (!File.Exists(marker)) return;

            string targetDll = Path.Combine(binDir, "dxgi.dll");
            string spBak = targetDll + ".sp-bak";
            string sessionPath = Path.Combine(binDir, "sixm-session.json");
            string rvaPath = Path.Combine(binDir, "sixm-rvas.json");

            try
            {
                if (File.Exists(targetDll)) File.Delete(targetDll);
                if (File.Exists(sessionPath)) File.Delete(sessionPath);
                if (File.Exists(rvaPath)) File.Delete(rvaPath);
                if (File.Exists(spBak)) File.Move(spBak, targetDll, overwrite: true);
                File.Delete(marker);
            }
            catch { }
        }
    }
}
