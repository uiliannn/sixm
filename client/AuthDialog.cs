using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;

namespace SixM
{
    internal sealed class AuthDialog : Window
    {
        public SixMAuthSession ResultSession { get; private set; }

        private bool isRegister;
        private readonly TextBox txtUser;
        private readonly PasswordBox txtPass;
        private readonly TextBox txtEmail;
        private readonly StackPanel emailPanel;
        private readonly TextBlock txtErr;
        private readonly TextBlock txtTitle;
        private readonly Button btnSubmit;
        private readonly Button btnToggle;

        public AuthDialog(Window owner)
        {
            Owner = owner;
            Title = "Conta SixM — sixm.uilian.cloud";
            Width = 420;
            Height = 385;
            ResizeMode = ResizeMode.NoResize;
            WindowStartupLocation = WindowStartupLocation.CenterOwner;
            Background = (Brush)owner.FindResource("BrushBg");
            Foreground = (Brush)owner.FindResource("BrushText");
            FontFamily = (FontFamily)owner.FindResource("Body");

            var card = new Border
            {
                Margin = new Thickness(20),
                Padding = new Thickness(22),
                CornerRadius = new CornerRadius(12),
                Background = (Brush)owner.FindResource("BrushCard"),
                BorderBrush = (Brush)owner.FindResource("BrushBorder"),
                BorderThickness = new Thickness(1)
            };

            var stack = new StackPanel();
            txtTitle = new TextBlock
            {
                Text = "ENTRAR NO SIXM",
                FontFamily = (FontFamily)owner.FindResource("Display"),
                FontSize = 18,
                Margin = new Thickness(0, 0, 0, 6)
            };
            stack.Children.Add(txtTitle);
            stack.Children.Add(new TextBlock
            {
                Text = "Use sua conta SixM para registrar servidores e identificar seu perfil.",
                FontSize = 11.5,
                Foreground = (Brush)owner.FindResource("BrushDim"),
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 0, 0, 14)
            });

            stack.Children.Add(new TextBlock { Text = "USUÁRIO", Style = (Style)owner.FindResource("LabelStyle") });
            txtUser = new TextBox { Style = (Style)owner.FindResource("FieldStyle"), Margin = new Thickness(0, 0, 0, 10) };
            stack.Children.Add(txtUser);

            stack.Children.Add(new TextBlock { Text = "SENHA", Style = (Style)owner.FindResource("LabelStyle") });
            txtPass = new PasswordBox
            {
                Height = 34,
                Padding = new Thickness(8, 6, 8, 6),
                Background = (Brush)owner.FindResource("BrushField"),
                Foreground = (Brush)owner.FindResource("BrushText"),
                BorderBrush = (Brush)owner.FindResource("BrushBorder"),
                BorderThickness = new Thickness(1),
                Margin = new Thickness(0, 0, 0, 10)
            };
            stack.Children.Add(txtPass);

            emailPanel = new StackPanel { Visibility = Visibility.Collapsed };
            emailPanel.Children.Add(new TextBlock { Text = "E-MAIL (OPCIONAL)", Style = (Style)owner.FindResource("LabelStyle") });
            txtEmail = new TextBox { Style = (Style)owner.FindResource("FieldStyle"), Margin = new Thickness(0, 0, 0, 10) };
            emailPanel.Children.Add(txtEmail);
            stack.Children.Add(emailPanel);

            txtErr = new TextBlock
            {
                Foreground = (Brush)owner.FindResource("BrushPink"),
                FontSize = 11.5,
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 0, 0, 10),
                Visibility = Visibility.Collapsed
            };
            stack.Children.Add(txtErr);

            btnSubmit = new Button
            {
                Content = "ENTRAR",
                Style = (Style)owner.FindResource("PrimaryBtn"),
                Height = 40,
                Margin = new Thickness(0, 4, 0, 10)
            };
            btnSubmit.Click += OnSubmit;
            stack.Children.Add(btnSubmit);

            btnToggle = new Button
            {
                Content = "Não tem conta? Criar conta SixM",
                Background = Brushes.Transparent,
                BorderThickness = new Thickness(0),
                Foreground = (Brush)owner.FindResource("BrushCyan"),
                Cursor = Cursors.Hand,
                HorizontalAlignment = HorizontalAlignment.Center
            };
            btnToggle.Click += (_, _) =>
            {
                isRegister = !isRegister;
                emailPanel.Visibility = isRegister ? Visibility.Visible : Visibility.Collapsed;
                Height = isRegister ? 445 : 385;
                txtTitle.Text = isRegister ? "CRIAR CONTA SIXM" : "ENTRAR NO SIXM";
                btnSubmit.Content = isRegister ? "CRIAR CONTA" : "ENTRAR";
                btnToggle.Content = isRegister ? "Já tem conta? Entrar" : "Não tem conta? Criar conta SixM";
                txtErr.Visibility = Visibility.Collapsed;
            };
            stack.Children.Add(btnToggle);

            card.Child = stack;
            Content = card;
        }

        private async void OnSubmit(object sender, RoutedEventArgs e)
        {
            string u = txtUser.Text.Trim();
            string p = txtPass.Password;
            if (string.IsNullOrWhiteSpace(u) || string.IsNullOrWhiteSpace(p))
            {
                txtErr.Text = "Preencha usuário e senha.";
                txtErr.Visibility = Visibility.Visible;
                return;
            }
            btnSubmit.IsEnabled = false;
            txtErr.Visibility = Visibility.Collapsed;

            var (ok, err, session) = await MasterClient.AuthenticateAsync(isRegister, u, p, txtEmail.Text.Trim());
            btnSubmit.IsEnabled = true;

            if (!ok || session == null)
            {
                txtErr.Text = err;
                txtErr.Visibility = Visibility.Visible;
                return;
            }
            ResultSession = session;
            DialogResult = true;
            Close();
        }
    }
}
