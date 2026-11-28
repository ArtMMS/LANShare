using System.ComponentModel;
using System.Diagnostics;
using Avalonia.Controls;
using Avalonia.Input;

namespace LANShare.App;

/// Cartão "Conexão" das Configurações: a porta da sala e a regra do Firewall do Windows.
public partial class SettingsView
{
    /// Nome da regra no Firewall do Windows (criar de novo substitui a anterior).
    private const string FirewallRuleName = "LANShare";

    private TextBox _portBox = null!;
    private Button _portDefaultButton = null!, _firewallButton = null!;
    private TextBlock _portHint = null!, _firewallStatusText = null!;

    private void InitConnection()
    {
        _portBox = Find<TextBox>("PortBox");
        _portDefaultButton = Find<Button>("PortDefaultButton");
        _portHint = Find<TextBlock>("PortHint");
        _firewallButton = Find<Button>("FirewallButton");
        _firewallStatusText = Find<TextBlock>("FirewallStatusText");

        // A porta vale ao apertar Enter ou sair do campo
        _portBox.KeyDown += (_, e) =>
        {
            if (e.Key == Key.Enter) ApplyPort();
        };
        _portBox.LostFocus += (_, _) => ApplyPort();
        _portDefaultButton.Click += (_, _) =>
        {
            _portBox.Text = AppPreferences.DefaultConnectionPort.ToString();
            ApplyPort();
        };

        _firewallButton.Click += async (_, _) => await AddFirewallRuleAsync();
    }

    /// Chamado ao abrir as Configurações.
    private void RefreshConnection()
    {
        _portBox.Text = _prefs.ConnectionPort.ToString();
        ShowPortHint(valid: true);
        _ = RefreshFirewallStatusAsync();
    }

    private void ApplyPort()
    {
        var typed = _portBox.Text?.Trim();
        if (typed == _prefs.ConnectionPort.ToString())
        {
            ShowPortHint(valid: true);
            return;
        }

        // O motor confere a porta (a faixa inteira precisa caber e não pegar a da descoberta)
        if (!int.TryParse(typed, out var port) || !NativeMethods.SetRoomPort(port))
        {
            ShowPortHint(valid: false);
            return;
        }

        Change(p => p.ConnectionPort = port);
        ShowPortHint(valid: true);
    }

    private void ShowPortHint(bool valid)
    {
        var port = _prefs.ConnectionPort;
        _portHint.Text = valid ? Loc.F("Settings_PortHint", $"{port}-{port + 9}") : Loc.T("Settings_PortInvalid");
        if (valid) _portHint.ClearValue(TextBlock.ForegroundProperty);
        else _portHint.Foreground = Avalonia.Media.Brushes.IndianRed;
    }

    /// Cria (ou recria) a regra do Firewall para este .exe. O Windows pede confirmação (UAC).
    private async Task AddFirewallRuleAsync()
    {
        if (Environment.ProcessPath is not { } exe)
        {
            ShowFirewallStatus(Loc.T("Settings_FirewallFailed"));
            return;
        }

        var commands =
            $"/c netsh advfirewall firewall delete rule name=\"{FirewallRuleName}\" >nul 2>&1 & " +
            $"netsh advfirewall firewall add rule name=\"{FirewallRuleName}\" dir=in action=allow " +
            $"program=\"{exe}\" enable=yes profile=private,public";

        _firewallButton.IsEnabled = false;
        try
        {
            var start = new ProcessStartInfo("cmd.exe", commands)
            {
                UseShellExecute = true, // necessário para pedir administrador
                Verb = "runas",
                WindowStyle = ProcessWindowStyle.Hidden,
            };
            using var process = Process.Start(start);
            if (process is null)
            {
                ShowFirewallStatus(Loc.T("Settings_FirewallFailed"));
                return;
            }
            await process.WaitForExitAsync();

            if (process.ExitCode == 0) await RefreshFirewallStatusAsync();
            else ShowFirewallStatus(Loc.T("Settings_FirewallFailed"));
        }
        catch (Win32Exception)
        {
            // O usuário recusou o pedido de administrador
            ShowFirewallStatus(Loc.T("Settings_FirewallCancelled"));
        }
        finally
        {
            _firewallButton.IsEnabled = true;
        }
    }

    /// Confere se a regra existe (não precisa de administrador).
    private async Task RefreshFirewallStatusAsync()
    {
        try
        {
            var start = new ProcessStartInfo("netsh",
                $"advfirewall firewall show rule name=\"{FirewallRuleName}\"")
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
            };
            using var process = Process.Start(start);
            if (process is null) return;
            await process.StandardOutput.ReadToEndAsync();
            await process.WaitForExitAsync();

            ShowFirewallStatus(Loc.T(process.ExitCode == 0 ? "Settings_FirewallOk" : "Settings_FirewallMissing"));
        }
        catch (Exception)
        {
            // Sem netsh (não deveria acontecer no Windows): não mostra nada
        }
    }

    private void ShowFirewallStatus(string text)
    {
        _firewallStatusText.Text = text;
        _firewallStatusText.IsVisible = true;
    }
}
