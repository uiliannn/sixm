using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

namespace SixM
{
    public sealed class SixMClientState
    {
        public string GameDir { get; set; } = @"G:\GTA-VI\GAME";
        public string ActiveHostId { get; set; } = "";
        public List<HostInstallation> Hosts { get; set; } = new();
        public List<int> FavoriteServerIds { get; set; } = new();
    }

    public partial class MainWindow : Window
    {
        private readonly string dataDir = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "SixM");
        private readonly string statePath;
        private readonly string authPath;

        private SixMClientState state = new();
        private SixMAuthSession auth;
        private List<ServerEntry> cachedServers = new();

        private Button[] navButtons;
        private Grid[] pages;
        private bool uiReady;

        public MainWindow()
        {
            InitializeComponent();
            statePath = Path.Combine(dataDir, "client.json");
            authPath = Path.Combine(dataDir, "auth.json");

            navButtons = new[] { NavServers, NavFavs, NavDirect, NavHosts, NavCreate };
            pages = new[] { PageServers, PageFavs, PageDirect, PageHosts, PageCreate };

            LoadState();
            LoadAuth();
            AutoDiscoverKnownForksIfEmpty();
            foreach (var h in state.Hosts) ResourceManager.RestoreAfterSession(h);
            TxtGameDir.Text = state.GameDir;
            RenderHosts();
            UpdateActiveHostFooter();
            SelectPage(0);
            uiReady = true;

            KeyDown += OnKeyDown;
            Loaded += async (_, _) =>
            {
                await VerifyAuthAsync();
                await RefreshServersAsync();

                var args = Environment.GetCommandLineArgs();
                int idx = Array.FindIndex(args, a => a.Equals("--capture-pages", StringComparison.OrdinalIgnoreCase));
                if (idx >= 0 && idx + 1 < args.Length)
                {
                    await CaptureAllPagesAsync(args[idx + 1]);
                    Application.Current.Shutdown();
                    return;
                }

                await CheckForClientUpdateAsync();
            };
        }

        private async Task CheckForClientUpdateAsync()
        {
            var (hasUpdate, manifest, _) = await Updater.CheckAsync("https://sixm.uilian.cloud");
            if (!hasUpdate || manifest == null) return;

            var res = MessageBox.Show(
                $"Nova versao do SixM Client disponivel: v{manifest.Version} (atual v{Updater.CurrentVersion}).\n\nDeseja baixar e instalar agora (com verificacao SHA-256)?",
                "Atualizacao SixM",
                MessageBoxButton.YesNo,
                MessageBoxImage.Information);
            if (res != MessageBoxResult.Yes) return;

            var (ok, msg) = await Updater.DownloadAndStageAsync(manifest);
            MessageBox.Show(msg, ok ? "Atualizacao Concluida" : "Erro na Atualizacao", MessageBoxButton.OK,
                ok ? MessageBoxImage.Information : MessageBoxImage.Warning);
        }

        private async Task CaptureAllPagesAsync(string outDir)
        {
            Directory.CreateDirectory(outDir);
            var names = new[] { "sixm-servidores.png", "sixm-favoritos.png", "sixm-direta.png", "sixm-forks.png", "sixm-criar.png" };
            for (int i = 0; i < names.Length; i++)
            {
                SelectPage(i);
                UpdateLayout();
                await Dispatcher.InvokeAsync(() => { }, DispatcherPriority.Render);
                await Task.Delay(120);

                var root = (FrameworkElement)Content;
                var rtb = new RenderTargetBitmap(
                    Math.Max(1, (int)Math.Ceiling(root.ActualWidth)),
                    Math.Max(1, (int)Math.Ceiling(root.ActualHeight)),
                    96, 96, PixelFormats.Pbgra32);
                rtb.Render(root);

                var enc = new PngBitmapEncoder();
                enc.Frames.Add(BitmapFrame.Create(rtb));
                using var fs = File.Create(Path.Combine(outDir, names[i]));
                enc.Save(fs);
            }
        }

        // ─── Navigation ──────────────────────────────────────────────────────

        private void OnNavClick(object sender, RoutedEventArgs e)
        {
            if (sender is Button b && b.CommandParameter is string s && int.TryParse(s, out int idx))
                SelectPage(idx);
        }

        private void SelectPage(int idx)
        {
            if (idx < 0 || idx >= pages.Length) return;
            for (int i = 0; i < pages.Length; i++)
            {
                pages[i].Visibility = i == idx ? Visibility.Visible : Visibility.Collapsed;
                navButtons[i].Background = i == idx ? (Brush)FindResource("BrushActive") : Brushes.Transparent;
                navButtons[i].Foreground = i == idx ? (Brush)FindResource("BrushText") : (Brush)FindResource("BrushDim");
            }
            if (idx == 1) RenderServersList(FavsContainer, cachedServers.Where(s => state.FavoriteServerIds.Contains(s.Id)).ToList(), true);
            else if (idx == 3) RenderHosts();
        }

        private void OnKeyDown(object sender, KeyEventArgs e)
        {
            if (Keyboard.Modifiers == ModifierKeys.Control)
            {
                switch (e.Key)
                {
                    case Key.D1: SelectPage(0); e.Handled = true; break;
                    case Key.D2: SelectPage(1); e.Handled = true; break;
                    case Key.D3: SelectPage(2); e.Handled = true; break;
                    case Key.D4: SelectPage(3); e.Handled = true; break;
                    case Key.D5: SelectPage(4); e.Handled = true; break;
                }
            }
        }

        // ─── State & HostAdapter ─────────────────────────────────────────────

        private void LoadState()
        {
            try
            {
                if (File.Exists(statePath))
                    state = JsonSerializer.Deserialize<SixMClientState>(File.ReadAllText(statePath)) ?? new SixMClientState();
            }
            catch { state = new SixMClientState(); }
        }

        private void SaveState()
        {
            try
            {
                Directory.CreateDirectory(dataDir);
                File.WriteAllText(statePath, JsonSerializer.Serialize(state, new JsonSerializerOptions { WriteIndented = true }));
            }
            catch { }
        }

        private void AutoDiscoverKnownForksIfEmpty()
        {
            if (state.Hosts.Count > 0) return;
            string[] candidates = { @"G:\VTBR\compilado" };
            foreach (var dir in candidates)
            {
                if (!Directory.Exists(dir)) continue;
                var (ok, _, host) = HostAdapter.Detect(dir);
                if (ok && host != null)
                {
                    state.Hosts.Add(host);
                    state.ActiveHostId = host.Id;
                    SaveState();
                    break;
                }
            }
        }

        private HostInstallation GetActiveHost() =>
            state.Hosts.FirstOrDefault(h => h.Id == state.ActiveHostId) ?? state.Hosts.FirstOrDefault();

        private void UpdateActiveHostFooter()
        {
            var host = GetActiveHost();
            if (host == null)
            {
                TxtActiveHost.Text = "Nenhum fork configurado";
                TxtActiveHost.Foreground = (Brush)FindResource("BrushOrange");
                TxtActiveHostMeta.Text = "Adicione em Instalações (Forks)";
            }
            else
            {
                TxtActiveHost.Text = host.DisplayName;
                TxtActiveHost.Foreground = (Brush)FindResource("BrushSuccess");
                TxtActiveHostMeta.Text = $"{host.EnvPrefix}* · {HostAdapter.CountPipelines(host):N0} pipelines";
            }
        }

        private void OnAddHostClick(object sender, RoutedEventArgs e)
        {
            var ofd = new Microsoft.Win32.OpenFolderDialog { Title = "Escolha a pasta do emulador / fork (ex.: VTBR\\compilado)" };
            if (ofd.ShowDialog() != true) return;

            var (ok, err, host) = HostAdapter.Detect(ofd.FolderName);
            if (!ok || host == null)
            {
                MessageBox.Show(err, "Detecção de Fork", MessageBoxButton.OK, MessageBoxImage.Warning);
                return;
            }

            state.Hosts.RemoveAll(h => h.HostDir.Equals(host.HostDir, StringComparison.OrdinalIgnoreCase));
            state.Hosts.Add(host);
            state.ActiveHostId = host.Id;
            SaveState();
            RenderHosts();
            UpdateActiveHostFooter();
            MessageBox.Show($"Fork detectado: {host.DisplayName}\nExecutável: {host.ExecutableRel}\nPrefixo Env: {host.EnvPrefix}*",
                "Fork Adicionado", MessageBoxButton.OK, MessageBoxImage.Information);
        }

        private void OnBrowseGameDir(object sender, RoutedEventArgs e)
        {
            var ofd = new Microsoft.Win32.OpenFolderDialog { Title = "Escolha a pasta do jogo (game_scarlett_master.exe)" };
            if (ofd.ShowDialog() != true) return;
            state.GameDir = ofd.FolderName;
            TxtGameDir.Text = state.GameDir;
            SaveState();
        }

        private void RenderHosts()
        {
            HostsContainer.Children.Clear();
            if (state.Hosts.Count == 0)
            {
                HostsContainer.Children.Add(new Border
                {
                    Background = (Brush)FindResource("BrushCard"),
                    BorderBrush = (Brush)FindResource("BrushBorder"),
                    BorderThickness = new Thickness(1),
                    CornerRadius = new CornerRadius(12),
                    Padding = new Thickness(20),
                    Child = new TextBlock
                    {
                        Text = "Nenhum fork configurado ainda. Clique em '+ ADICIONAR FORK' e aponte a pasta do VTBR ou de qualquer outro fork.",
                        Foreground = (Brush)FindResource("BrushDim")
                    }
                });
                return;
            }

            foreach (var host in state.Hosts)
            {
                bool active = host.Id == state.ActiveHostId || (string.IsNullOrEmpty(state.ActiveHostId) && host == state.Hosts[0]);
                var card = new Border
                {
                    Background = (Brush)FindResource("BrushCard"),
                    BorderBrush = active ? (Brush)FindResource("BrushCyan") : (Brush)FindResource("BrushBorder"),
                    BorderThickness = new Thickness(active ? 1.5 : 1),
                    CornerRadius = new CornerRadius(12),
                    Padding = new Thickness(18),
                    Margin = new Thickness(0, 0, 0, 12)
                };

                var dock = new DockPanel();
                var btns = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
                if (!active)
                {
                    var btnUse = new Button { Content = "Usar este Fork", Style = (Style)FindResource("SmallBtn"), Margin = new Thickness(0, 0, 8, 0) };
                    var captured = host;
                    btnUse.Click += (_, _) => { state.ActiveHostId = captured.Id; SaveState(); RenderHosts(); UpdateActiveHostFooter(); };
                    btns.Children.Add(btnUse);
                }
                var btnRem = new Button { Content = "Remover", Style = (Style)FindResource("GhostBtn"), Height = 30, Padding = new Thickness(12, 0, 12, 0) };
                var capRem = host;
                btnRem.Click += (_, _) =>
                {
                    state.Hosts.RemoveAll(h => h.Id == capRem.Id);
                    if (state.ActiveHostId == capRem.Id) state.ActiveHostId = state.Hosts.FirstOrDefault()?.Id ?? "";
                    SaveState(); RenderHosts(); UpdateActiveHostFooter();
                };
                btns.Children.Add(btnRem);
                DockPanel.SetDock(btns, Dock.Right);
                dock.Children.Add(btns);

                var info = new StackPanel();
                var titleRow = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 0, 0, 4) };
                titleRow.Children.Add(new TextBlock { Text = host.DisplayName, FontFamily = (FontFamily)FindResource("Display"), FontSize = 15 });
                if (active) titleRow.Children.Add(MakeBadge("ATIVO", "#222BE67A", "BrushSuccess"));
                titleRow.Children.Add(MakeBadge(host.EnvPrefix + "*", "#2222D3EE", "BrushCyan"));
                info.Children.Add(titleRow);
                info.Children.Add(new TextBlock { Text = host.HostDir, FontFamily = new FontFamily("Consolas"), FontSize = 11, Foreground = (Brush)FindResource("BrushDim") });
                info.Children.Add(new TextBlock { Text = $"Binário: {host.ExecutableRel} · Pipelines em cache: {HostAdapter.CountPipelines(host):N0}", FontSize = 11.5, Foreground = (Brush)FindResource("BrushDim"), Margin = new Thickness(0, 3, 0, 0) });

                dock.Children.Add(info);
                card.Child = dock;
                HostsContainer.Children.Add(card);
            }
        }

        // ─── Server Browser ──────────────────────────────────────────────────

        private async void OnRefreshServersClick(object sender, RoutedEventArgs e) => await RefreshServersAsync();
        private async void OnFilterChanged(object sender, TextChangedEventArgs e) { if (uiReady) await RefreshServersAsync(); }
        private async void OnRegionChanged(object sender, SelectionChangedEventArgs e) { if (uiReady) await RefreshServersAsync(); }
        private async void OnOnlineFilterChanged(object sender, RoutedEventArgs e) { if (uiReady) await RefreshServersAsync(); }

        private async Task RefreshServersAsync()
        {
            TxtServersSummary.Text = "Consultando Master Server (sixm.uilian.cloud)...";
            string region = (CmbRegion.SelectedItem as ComboBoxItem)?.Content?.ToString() ?? "ALL";
            var (ok, err, list) = await MasterClient.GetServersAsync(TxtSearch.Text ?? "", region, ChkOnlineOnly.IsChecked == true);

            if (!ok)
            {
                TxtServersSummary.Text = $"Master Server indisponível ({err})";
                TxtStatusBar.Text = "Offline — use Conexão Direta ou verifique sua conexão.";
                RenderServersList(ServersContainer, new List<ServerEntry>(), false);
                return;
            }

            cachedServers = list;
            int online = list.Count(s => s.IsOnline);
            int players = list.Sum(s => s.PlayersOnline);
            TxtServersSummary.Text = $"{list.Count} servidor(es) listado(s) · {online} online · {players} jogador(es)";
            TxtStatusBar.Text = $"Conectado ao Master Server · {list.Count} servidor(es)";
            RenderServersList(ServersContainer, list, false);
        }

        private void RenderServersList(StackPanel container, List<ServerEntry> list, bool isFavPage)
        {
            container.Children.Clear();
            if (list == null || list.Count == 0)
            {
                container.Children.Add(new Border
                {
                    Background = (Brush)FindResource("BrushCard"),
                    BorderBrush = (Brush)FindResource("BrushBorder"),
                    BorderThickness = new Thickness(1),
                    CornerRadius = new CornerRadius(12),
                    Padding = new Thickness(24),
                    Child = new TextBlock
                    {
                        Text = isFavPage
                            ? "Você ainda não favoritou nenhum servidor."
                            : "Nenhum servidor listado ainda. Registre o primeiro na aba CRIAR SERVIDOR ou use CONEXÃO DIRETA.",
                        Foreground = (Brush)FindResource("BrushDim"),
                        FontSize = 13
                    }
                });
                return;
            }

            foreach (var srv in list)
            {
                bool isFav = state.FavoriteServerIds.Contains(srv.Id);
                var card = new Border
                {
                    Background = (Brush)FindResource("BrushCard"),
                    BorderBrush = (Brush)FindResource("BrushBorder"),
                    BorderThickness = new Thickness(1),
                    CornerRadius = new CornerRadius(12),
                    Padding = new Thickness(18),
                    Margin = new Thickness(0, 0, 0, 12)
                };

                var dock = new DockPanel();
                var actions = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(14, 0, 0, 0) };

                var btnFav = new Button
                {
                    Content = isFav ? "★" : "☆",
                    Style = (Style)FindResource("GhostBtn"),
                    Width = 36,
                    Padding = new Thickness(0),
                    Margin = new Thickness(0, 0, 8, 0),
                    ToolTip = isFav ? "Remover dos favoritos" : "Favoritar servidor"
                };
                var capFav = srv;
                btnFav.Click += (_, _) =>
                {
                    if (state.FavoriteServerIds.Contains(capFav.Id)) state.FavoriteServerIds.Remove(capFav.Id);
                    else state.FavoriteServerIds.Add(capFav.Id);
                    SaveState();
                    RenderServersList(ServersContainer, cachedServers, false);
                    if (PageFavs.Visibility == Visibility.Visible)
                        RenderServersList(FavsContainer, cachedServers.Where(s => state.FavoriteServerIds.Contains(s.Id)).ToList(), true);
                };
                actions.Children.Add(btnFav);

                var btnConnect = new Button { Content = "▶ Conectar", Style = (Style)FindResource("PrimaryBtn"), Height = 36 };
                var capSrv = srv;
                btnConnect.Click += async (_, _) => await ConnectToServerAsync(capSrv, btnConnect);
                actions.Children.Add(btnConnect);

                DockPanel.SetDock(actions, Dock.Right);
                dock.Children.Add(actions);

                var info = new StackPanel();
                var head = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 0, 0, 5) };
                head.Children.Add(new TextBlock { Text = srv.Name, FontFamily = (FontFamily)FindResource("Display"), FontSize = 15.5 });
                head.Children.Add(srv.IsOnline ? MakeBadge("● ONLINE", "#222BE67A", "BrushSuccess") : MakeBadge("○ OFFLINE", "#22A79FC0", "BrushDim"));
                head.Children.Add(MakeBadge(srv.Region, "#2222D3EE", "BrushCyan"));
                head.Children.Add(MakeBadge($"{srv.PlayersOnline}/{srv.MaxPlayers}", "#22FF2E97", "BrushPink"));
                info.Children.Add(head);

                if (!string.IsNullOrWhiteSpace(srv.Description))
                    info.Children.Add(new TextBlock { Text = srv.Description, FontSize = 12, Foreground = (Brush)FindResource("BrushDim"), TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 0, 0, 5) });

                info.Children.Add(new TextBlock
                {
                    Text = $"por @{srv.OwnerUsername} · Endpoint: {(string.IsNullOrWhiteSpace(srv.UdpEndpoint) ? "—" : srv.UdpEndpoint)} · Tags: {(string.IsNullOrWhiteSpace(srv.Tags) ? "—" : srv.Tags)}",
                    FontSize = 11,
                    Foreground = (Brush)FindResource("BrushDim")
                });

                dock.Children.Add(info);
                card.Child = dock;
                container.Children.Add(card);
            }
        }

        private async void OnDirectConnectClick(object sender, RoutedEventArgs e)
        {
            var srv = new ServerEntry
            {
                Id = 0,
                Name = "Conexão Direta",
                UdpEndpoint = TxtDirectUdp.Text.Trim(),
                ManifestUrl = TxtDirectManifest.Text.Trim()
            };
            await ConnectToServerAsync(srv, sender as Button);
        }

        private async Task ConnectToServerAsync(ServerEntry server, Button btn)
        {
            var host = GetActiveHost();
            if (host == null)
            {
                MessageBox.Show("Configure pelo menos um fork compatível na aba INSTALAÇÕES (FORKS).", "SixM", MessageBoxButton.OK, MessageBoxImage.Warning);
                SelectPage(3);
                return;
            }

            string gameExe = Path.Combine(state.GameDir ?? "", "game_scarlett_master.exe");
            if (!File.Exists(gameExe))
            {
                MessageBox.Show("game_scarlett_master.exe não encontrado na pasta do jogo. Ajuste em INSTALAÇÕES (FORKS).", "SixM", MessageBoxButton.OK, MessageBoxImage.Warning);
                SelectPage(3);
                return;
            }

            if (btn != null) btn.IsEnabled = false;
            var progress = new Progress<string>(msg => TxtStatusBar.Text = msg);

            var (ok, msg, sessionPath) = await ResourceManager.PrepareConnectionAsync(server, host, auth?.Username ?? "JogadorSixM", progress);
            if (btn != null) btn.IsEnabled = true;

            if (!ok)
            {
                MessageBox.Show(msg, "SixM — Erro ao Conectar", MessageBoxButton.OK, MessageBoxImage.Error);
                return;
            }

            try
            {
                var psi = HostAdapter.BuildLaunchInfo(host, state.GameDir, sessionPath);
                var proc = Process.Start(psi);
                TxtStatusBar.Text = $"Iniciado via {host.DisplayName} (proxy limpo SixM) → {server.Name}";
                if (proc != null)
                {
                    var capturedHost = host;
                    _ = Task.Run(async () =>
                    {
                        try { await proc.WaitForExitAsync(); } catch { }
                        ResourceManager.RestoreAfterSession(capturedHost);
                        Dispatcher.Invoke(() => TxtStatusBar.Text = "Sessão SixM encerrada — single-player restaurado.");
                    });
                }
            }
            catch (Exception ex)
            {
                ResourceManager.RestoreAfterSession(host);
                MessageBox.Show("Erro ao iniciar fork: " + ex.Message, "SixM", MessageBoxButton.OK, MessageBoxImage.Error);
            }
        }

        // ─── Auth & Register Server ──────────────────────────────────────────

        private void LoadAuth()
        {
            try { if (File.Exists(authPath)) auth = JsonSerializer.Deserialize<SixMAuthSession>(File.ReadAllText(authPath)); }
            catch { auth = null; }
            UpdateAuthUi();
        }

        private void SaveAuth()
        {
            try
            {
                Directory.CreateDirectory(dataDir);
                if (auth == null) { if (File.Exists(authPath)) File.Delete(authPath); }
                else File.WriteAllText(authPath, JsonSerializer.Serialize(auth));
            }
            catch { }
            UpdateAuthUi();
        }

        private void UpdateAuthUi()
        {
            if (auth != null && !string.IsNullOrWhiteSpace(auth.Token))
            {
                TxtAuthUser.Text = $"● @{auth.Username}";
                TxtAuthUser.Foreground = (Brush)FindResource("BrushSuccess");
                BtnAuth.Content = "Sair";
            }
            else
            {
                TxtAuthUser.Text = "Desconectado";
                TxtAuthUser.Foreground = (Brush)FindResource("BrushDim");
                BtnAuth.Content = "Entrar";
            }
        }

        private async Task VerifyAuthAsync()
        {
            if (auth == null || string.IsNullOrWhiteSpace(auth.Token)) return;
            if (!await MasterClient.VerifySessionAsync(auth.Token))
            {
                auth = null;
                SaveAuth();
            }
        }

        private bool EnsureLoggedIn()
        {
            if (auth != null && !string.IsNullOrWhiteSpace(auth.Token)) return true;
            var dlg = new AuthDialog(this);
            if (dlg.ShowDialog() == true && dlg.ResultSession != null)
            {
                auth = dlg.ResultSession;
                SaveAuth();
                return true;
            }
            return false;
        }

        private async void OnAuthClick(object sender, RoutedEventArgs e)
        {
            if (auth != null && !string.IsNullOrWhiteSpace(auth.Token))
            {
                string tok = auth.Token;
                auth = null;
                SaveAuth();
                await MasterClient.LogoutAsync(tok);
            }
            else EnsureLoggedIn();
        }

        private async void OnRegisterServerClick(object sender, RoutedEventArgs e)
        {
            if (!EnsureLoggedIn()) return;
            string name = TxtNewSrvName.Text.Trim();
            if (string.IsNullOrWhiteSpace(name))
            {
                MessageBox.Show("Informe o nome do servidor.", "SixM");
                return;
            }
            int.TryParse(TxtNewSrvMax.Text, out int maxP);
            if (maxP < 2) maxP = 32;

            BtnRegisterServer.IsEnabled = false;
            var (ok, msg, key) = await MasterClient.RegisterServerAsync(
                auth.Token, name, TxtNewSrvDesc.Text.Trim(), TxtNewSrvRegion.Text.Trim(),
                TxtNewSrvTags.Text.Trim(), TxtNewSrvUdp.Text.Trim(), TxtNewSrvManifest.Text.Trim(), maxP);
            BtnRegisterServer.IsEnabled = true;

            if (!ok)
            {
                MessageBox.Show(msg, "Erro ao Registrar", MessageBoxButton.OK, MessageBoxImage.Error);
                return;
            }

            BoxServerKey.Visibility = Visibility.Visible;
            TxtGeneratedKey.Text = key;
            await RefreshServersAsync();
        }

        private Border MakeBadge(string text, string bgHex, string fgKey) => new Border
        {
            Background = new SolidColorBrush((Color)ColorConverter.ConvertFromString(bgHex)),
            CornerRadius = new CornerRadius(5),
            Padding = new Thickness(7, 2, 7, 2),
            Margin = new Thickness(8, 0, 0, 0),
            VerticalAlignment = VerticalAlignment.Center,
            Child = new TextBlock { Text = text, FontSize = 10.5, Foreground = (Brush)FindResource(fgKey) }
        };
    }
}
