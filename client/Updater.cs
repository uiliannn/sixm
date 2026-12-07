using System;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Security.Cryptography;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Threading.Tasks;

namespace SixM
{
    public sealed class ClientManifestResponse
    {
        [JsonPropertyName("ok")] public bool Ok { get; set; }
        [JsonPropertyName("version")] public string Version { get; set; } = "";
        [JsonPropertyName("url")] public string Url { get; set; } = "";
        [JsonPropertyName("sha256")] public string Sha256 { get; set; } = "";
        [JsonPropertyName("size")] public long Size { get; set; }
    }

    /// <summary>
    /// M10 Auto-Updater Seguro do SixM Client:
    /// - Comparacao SemVer estrita (nunca entra em loop por hash diferente)
    /// - TLS padrao estrito (MasterClient.SharedHttp)
    /// - Verificacao obrigatoria de SHA-256 (64 hex) antes de extrair/aplicar
    /// - Substituicao atomica (.new + File.Replace com .bak) para SixM.exe e runtime\dxgi.dll
    /// </summary>
    public static class Updater
    {
        public static Version CurrentVersion
        {
            get
            {
                var v = Assembly.GetExecutingAssembly().GetName().Version;
                return v != null ? new Version(v.Major, v.Minor, Math.Max(0, v.Build)) : new Version(0, 5, 0);
            }
        }

        public static async Task<(bool HasUpdate, ClientManifestResponse Manifest, string Error)> CheckAsync(string masterBaseUrl)
        {
            try
            {
                string url = masterBaseUrl.TrimEnd('/') + "/api.php?action=client_manifest";
                string json = await MasterClient.SharedHttp.GetStringAsync(url);
                var m = JsonSerializer.Deserialize<ClientManifestResponse>(json, new JsonSerializerOptions
                {
                    PropertyNameCaseInsensitive = true
                });
                if (m == null || !m.Ok || string.IsNullOrWhiteSpace(m.Version) || string.IsNullOrWhiteSpace(m.Url))
                    return (false, null, "Manifesto invalido.");

                if (!ResourceManager.IsValidSha256Hex(m.Sha256))
                    return (false, null, "Manifesto sem SHA-256 valido (64 hex obrigatorio).");

                if (!Version.TryParse(m.Version.TrimStart('v', 'V'), out var remoteVer))
                    return (false, null, "Versao SemVer invalida no manifesto.");

                bool newer = remoteVer > CurrentVersion;
                return (newer, m, "");
            }
            catch (Exception ex)
            {
                return (false, null, ex.Message);
            }
        }

        public static async Task<(bool Ok, string Message)> DownloadAndStageAsync(ClientManifestResponse manifest, IProgress<string> status = null)
        {
            if (manifest == null || !ResourceManager.IsValidSha256Hex(manifest.Sha256))
                return (false, "SHA-256 obrigatorio ausente ou invalido.");

            string exePath = Environment.ProcessPath ?? "";
            string exeDir = Path.GetDirectoryName(exePath) ?? AppContext.BaseDirectory;
            string tmpDir = Path.Combine(Path.GetTempPath(), "sixm_update_" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(tmpDir);
            string zipTmp = Path.Combine(tmpDir, "update.zip.new");

            try
            {
                status?.Report($"Baixando SixM v{manifest.Version}...");
                using (var resp = await MasterClient.SharedHttp.GetAsync(manifest.Url))
                {
                    resp.EnsureSuccessStatusCode();
                    await using var src = await resp.Content.ReadAsStreamAsync();
                    await using var dst = File.Create(zipTmp);
                    await src.CopyToAsync(dst);
                }

                status?.Report("Validando SHA-256...");
                string gotSha = await Task.Run(() => ComputeSha256(zipTmp));
                if (!string.Equals(gotSha, manifest.Sha256, StringComparison.OrdinalIgnoreCase))
                {
                    return (false, $"SHA-256 divergente! Esperado {manifest.Sha256[..12]}..., obtido {gotSha[..12]}...");
                }

                string extractDir = Path.Combine(tmpDir, "extracted");
                ZipFile.ExtractToDirectory(zipTmp, extractDir, overwriteFiles: true);

                // Atualiza runtime\dxgi.dll atomicamente se presente
                string newDll = Path.Combine(extractDir, "runtime", "dxgi.dll");
                if (File.Exists(newDll))
                {
                    string runtimeDir = Path.Combine(exeDir, "runtime");
                    Directory.CreateDirectory(runtimeDir);
                    AtomicReplace(newDll, Path.Combine(runtimeDir, "dxgi.dll"));
                }

                // Atualiza SixM.exe atomicamente (.new -> File.Replace com .bak)
                string newExe = Path.Combine(extractDir, "SixM.exe");
                if (File.Exists(newExe) && !string.IsNullOrWhiteSpace(exePath) && File.Exists(exePath))
                {
                    AtomicReplace(newExe, exePath);
                }

                return (true, $"SixM v{manifest.Version} atualizado com sucesso! Reinicie o SixM.exe para aplicar.");
            }
            catch (Exception ex)
            {
                return (false, "Falha ao aplicar atualizacao: " + ex.Message);
            }
            finally
            {
                try { Directory.Delete(tmpDir, recursive: true); } catch { }
            }
        }

        private static void AtomicReplace(string sourceFile, string targetFile)
        {
            string staged = targetFile + ".new";
            string bak = targetFile + ".bak";
            File.Copy(sourceFile, staged, overwrite: true);
            if (File.Exists(targetFile))
            {
                File.Replace(staged, targetFile, bak, ignoreMetadataErrors: true);
            }
            else
            {
                File.Move(staged, targetFile, overwrite: true);
            }
        }

        private static string ComputeSha256(string path)
        {
            using var sha = SHA256.Create();
            using var fs = File.OpenRead(path);
            return Convert.ToHexString(sha.ComputeHash(fs)).ToLowerInvariant();
        }
    }
}
