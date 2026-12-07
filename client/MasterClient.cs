using System;
using System.Collections.Generic;
using System.Net.Http;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Threading.Tasks;

namespace SixM
{
    public sealed class ServerEntry
    {
        [JsonPropertyName("id")] public int Id { get; set; }
        [JsonPropertyName("name")] public string Name { get; set; } = "";
        [JsonPropertyName("description")] public string Description { get; set; } = "";
        [JsonPropertyName("region")] public string Region { get; set; } = "BR";
        [JsonPropertyName("tags")] public string Tags { get; set; } = "";
        [JsonPropertyName("udp_endpoint")] public string UdpEndpoint { get; set; } = "";
        [JsonPropertyName("manifest_url")] public string ManifestUrl { get; set; } = "";
        [JsonPropertyName("players_online")] public int PlayersOnline { get; set; }
        [JsonPropertyName("max_players")] public int MaxPlayers { get; set; } = 32;
        [JsonPropertyName("owner_username")] public string OwnerUsername { get; set; } = "";
        [JsonPropertyName("is_online")] public bool IsOnline { get; set; }
        [JsonPropertyName("last_heartbeat")] public string LastHeartbeat { get; set; } = "";
    }

    public sealed class ServersResponse
    {
        [JsonPropertyName("ok")] public bool Ok { get; set; }
        [JsonPropertyName("count")] public int Count { get; set; }
        [JsonPropertyName("servers")] public List<ServerEntry> Servers { get; set; } = new();
    }

    public sealed class SixMAuthSession
    {
        public string Token { get; set; } = "";
        public string Username { get; set; } = "";
    }

    public static class MasterClient
    {
        public const string BaseUrl = "https://sixm.uilian.cloud";

        // TLS estrito padrao do sistema (sem callback relaxado)
        private static readonly HttpClient Http = CreateHttp();

        private static readonly JsonSerializerOptions JsonOpts = new()
        {
            PropertyNameCaseInsensitive = true,
            NumberHandling = JsonNumberHandling.AllowReadingFromString
        };

        private static HttpClient CreateHttp()
        {
            var c = new HttpClient { Timeout = TimeSpan.FromSeconds(15) };
            c.DefaultRequestHeaders.UserAgent.ParseAdd("SixM-Client/0.1.0");
            return c;
        }

        public static HttpClient SharedHttp => Http;

        public static async Task<(bool Ok, string Error, List<ServerEntry> Servers)> GetServersAsync(
            string query = "", string region = "", bool onlineOnly = false)
        {
            try
            {
                string url = $"{BaseUrl}/api.php?action=servers";
                if (!string.IsNullOrWhiteSpace(query)) url += "&q=" + Uri.EscapeDataString(query.Trim());
                if (!string.IsNullOrWhiteSpace(region) && region != "ALL") url += "&region=" + Uri.EscapeDataString(region);
                if (onlineOnly) url += "&online_only=1";

                string json = await Http.GetStringAsync(url);
                var data = JsonSerializer.Deserialize<ServersResponse>(json, JsonOpts);
                return (true, "", data?.Servers ?? new List<ServerEntry>());
            }
            catch (Exception ex)
            {
                return (false, ex.InnerException?.Message ?? ex.Message, new List<ServerEntry>());
            }
        }

        public static async Task<(bool Ok, string Error, SixMAuthSession Session)> AuthenticateAsync(
            bool isRegister, string username, string password, string email = "")
        {
            try
            {
                string action = isRegister ? "register" : "login";
                var body = isRegister
                    ? new Dictionary<string, string> { ["username"] = username, ["password"] = password, ["email"] = email }
                    : new Dictionary<string, string> { ["username"] = username, ["password"] = password };

                using var content = new StringContent(JsonSerializer.Serialize(body), Encoding.UTF8, "application/json");
                using var resp = await Http.PostAsync($"{BaseUrl}/api.php?action={action}", content);
                string raw = await resp.Content.ReadAsStringAsync();
                using var doc = JsonDocument.Parse(raw);
                var root = doc.RootElement;

                if (!resp.IsSuccessStatusCode || !root.TryGetProperty("ok", out var okEl) || !okEl.GetBoolean())
                {
                    string err = root.TryGetProperty("error", out var e) ? e.GetString() : $"HTTP {(int)resp.StatusCode}";
                    return (false, err ?? "Falha na autenticacao.", null);
                }

                return (true, "", new SixMAuthSession
                {
                    Token = root.GetProperty("token").GetString() ?? "",
                    Username = root.GetProperty("user").GetProperty("username").GetString() ?? username
                });
            }
            catch (Exception ex)
            {
                return (false, ex.InnerException?.Message ?? ex.Message, null);
            }
        }

        public static async Task<bool> VerifySessionAsync(string token)
        {
            if (string.IsNullOrWhiteSpace(token)) return false;
            try
            {
                using var req = new HttpRequestMessage(HttpMethod.Get, $"{BaseUrl}/api.php?action=me");
                req.Headers.TryAddWithoutValidation("Authorization", "Bearer " + token);
                req.Headers.TryAddWithoutValidation("X-SixM-Token", token);
                using var resp = await Http.SendAsync(req);
                return resp.IsSuccessStatusCode;
            }
            catch { return false; }
        }

        public static async Task LogoutAsync(string token)
        {
            if (string.IsNullOrWhiteSpace(token)) return;
            try
            {
                using var req = new HttpRequestMessage(HttpMethod.Post, $"{BaseUrl}/api.php?action=logout");
                req.Headers.TryAddWithoutValidation("Authorization", "Bearer " + token);
                req.Headers.TryAddWithoutValidation("X-SixM-Token", token);
                using var _ = await Http.SendAsync(req);
            }
            catch { }
        }

        public static async Task<(bool Ok, string Message, string ServerKey)> RegisterServerAsync(
            string token, string name, string description, string region, string tags,
            string udpEndpoint, string manifestUrl, int maxPlayers)
        {
            try
            {
                var payload = new Dictionary<string, object>
                {
                    ["name"] = name,
                    ["description"] = description,
                    ["region"] = region,
                    ["tags"] = tags,
                    ["udp_endpoint"] = udpEndpoint,
                    ["manifest_url"] = manifestUrl,
                    ["max_players"] = maxPlayers
                };
                using var req = new HttpRequestMessage(HttpMethod.Post, $"{BaseUrl}/api.php?action=register_server");
                req.Headers.TryAddWithoutValidation("Authorization", "Bearer " + token);
                req.Headers.TryAddWithoutValidation("X-SixM-Token", token);
                req.Content = new StringContent(JsonSerializer.Serialize(payload), Encoding.UTF8, "application/json");

                using var resp = await Http.SendAsync(req);
                string raw = await resp.Content.ReadAsStringAsync();
                using var doc = JsonDocument.Parse(raw);
                var root = doc.RootElement;
                if (!resp.IsSuccessStatusCode || !root.TryGetProperty("ok", out var okEl) || !okEl.GetBoolean())
                {
                    string err = root.TryGetProperty("error", out var e) ? e.GetString() : $"HTTP {(int)resp.StatusCode}";
                    return (false, err ?? "Erro ao registrar servidor.", "");
                }

                string key = root.TryGetProperty("server_key", out var k) ? (k.GetString() ?? "") : "";
                string msg = root.TryGetProperty("message", out var m) ? (m.GetString() ?? "Servidor registrado!") : "Servidor registrado!";
                return (true, msg, key);
            }
            catch (Exception ex)
            {
                return (false, ex.InnerException?.Message ?? ex.Message, "");
            }
        }
    }
}
