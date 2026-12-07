using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace SixM
{
    public sealed class HostInstallation
    {
        public string Id { get; set; } = Guid.NewGuid().ToString("N")[..8];
        public string DisplayName { get; set; } = "";
        public string HostDir { get; set; } = "";
        public string ExecutableRel { get; set; } = "";
        public string EnvPrefix { get; set; } = "";
        public string DetectedVersion { get; set; } = "";
        public string ProcessName => Path.GetFileNameWithoutExtension(ExecutableRel ?? "");
        public string FullExecutablePath => Path.Combine(HostDir ?? "", ExecutableRel ?? "");
        public string BinDir => Path.GetDirectoryName(FullExecutablePath) ?? Path.Combine(HostDir ?? "", "bin");
    }

    /// <summary>
    /// Detector agnostico a fork: reconhece VTBR ou qualquer outro fork da mesma base
    /// inspecionando bin\*.exe, --version e scripts .bat da pasta.
    /// </summary>
    public static class HostAdapter
    {
        public static (bool Ok, string Error, HostInstallation Host) Detect(string hostDir)
        {
            if (string.IsNullOrWhiteSpace(hostDir) || !Directory.Exists(hostDir))
                return (false, "Pasta de instalacao nao encontrada.", null);

            string binDir = Path.Combine(hostDir, "bin");
            string searchDir = Directory.Exists(binDir) ? binDir : hostDir;

            var exes = Directory.GetFiles(searchDir, "*.exe", SearchOption.TopDirectoryOnly)
                .Where(f => !Path.GetFileName(f).Contains("unins", StringComparison.OrdinalIgnoreCase) &&
                            !Path.GetFileName(f).Contains("crash", StringComparison.OrdinalIgnoreCase) &&
                            !Path.GetFileName(f).Contains("launcher", StringComparison.OrdinalIgnoreCase))
                .OrderByDescending(f => new FileInfo(f).Length)
                .ToArray();

            if (exes.Length == 0)
                return (false, "Nenhum executavel de motor encontrado em bin\\.", null);

            string chosenExe = exes[0];
            string relExe = Path.GetRelativePath(hostDir, chosenExe);
            string baseName = Path.GetFileNameWithoutExtension(chosenExe);

            string versionText = QueryVersion(chosenExe);
            string envPrefix = DetectEnvPrefix(hostDir, baseName);

            var host = new HostInstallation
            {
                DisplayName = string.IsNullOrWhiteSpace(versionText) ? baseName.ToUpperInvariant() : versionText,
                HostDir = hostDir,
                ExecutableRel = relExe,
                EnvPrefix = envPrefix,
                DetectedVersion = versionText
            };

            return (true, "", host);
        }

        private static string QueryVersion(string exePath)
        {
            try
            {
                var psi = new ProcessStartInfo(exePath, "--version")
                {
                    RedirectStandardOutput = true,
                    UseShellExecute = false,
                    CreateNoWindow = true
                };
                using var proc = Process.Start(psi);
                if (proc != null)
                {
                    string outTxt = proc.StandardOutput.ReadToEnd().Trim();
                    if (proc.WaitForExit(2000) && !string.IsNullOrWhiteSpace(outTxt))
                        return outTxt.Split('\n')[0].Trim();
                }
            }
            catch { }
            return "";
        }

        private static string DetectEnvPrefix(string hostDir, string fallbackName)
        {
            try
            {
                foreach (string bat in Directory.GetFiles(hostDir, "*.bat", SearchOption.TopDirectoryOnly))
                {
                    string content = File.ReadAllText(bat);
                    var m = Regex.Match(content, @"\b([A-Z0-9]{2,16})_(?:GAME_DIR|CACHE_DIR|DATA_DIR)\b");
                    if (m.Success) return m.Groups[1].Value + "_";
                }
            }
            catch { }

            string clean = Regex.Replace(fallbackName.ToUpperInvariant(), @"[^A-Z0-9]", "");
            return (string.IsNullOrEmpty(clean) ? "HOST" : clean) + "_";
        }

        public static bool IsHostRunning(HostInstallation host)
        {
            if (host == null || string.IsNullOrWhiteSpace(host.ProcessName)) return false;
            try { return Process.GetProcessesByName(host.ProcessName).Length > 0; }
            catch { return false; }
        }

        public static int CountPipelines(HostInstallation host)
        {
            if (host == null) return 0;
            try
            {
                string dir = Path.Combine(host.HostDir, "cache", "pipelines");
                return Directory.Exists(dir) ? Directory.GetFiles(dir, "*", SearchOption.AllDirectories).Length : 0;
            }
            catch { return 0; }
        }

        public static ProcessStartInfo BuildLaunchInfo(HostInstallation host, string gameDir, string sessionJsonPath, string consoleProfile = "series-x")
        {
            string gameExe = Path.Combine(gameDir, "game_scarlett_master.exe");
            string p = host.EnvPrefix;

            var psi = new ProcessStartInfo(host.FullExecutablePath)
            {
                Arguments = $"run \"{gameExe}\" --console {consoleProfile} --execute",
                WorkingDirectory = host.HostDir,
                UseShellExecute = false,
                CreateNoWindow = false
            };

            psi.Environment[p + "GAME_DIR"] = gameDir;
            psi.Environment[p + "CACHE_DIR"] = Path.Combine(host.HostDir, "cache");
            psi.Environment[p + "DATA_DIR"] = Path.Combine(host.HostDir, "data");
            psi.Environment[p + "DLSS_PATH"] = Path.Combine(host.BinDir, "dlss");
            psi.Environment[p + "FSR_PATH"] = Path.Combine(host.BinDir, "fsr");
            psi.Environment[p + "SHADER_REPLACE"] = Path.Combine(host.BinDir, "shader-replace");
            psi.Environment[p + "CONTROLS_INI"] = Path.Combine(host.HostDir, "controls.ini");
            psi.Environment[p + "DISPLAY_MODE"] = "borderless";

            // Contrato universal SixM para runtime/plugins
            psi.Environment["SIXM_SESSION"] = sessionJsonPath;
            psi.Environment["SIXM_HOST_PREFIX"] = p;
            return psi;
        }
    }
}
