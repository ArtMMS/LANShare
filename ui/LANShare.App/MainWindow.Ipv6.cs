using System.Text.Json;
using Avalonia.Controls;
using Avalonia.Input.Platform;
using Avalonia.Threading;

namespace LANShare.App;

/// Tipo de conexão da sala (via LAN ou IPv6) e, na conexão IPv6, o botão que copia o endereço
/// do Host. O endereço nunca aparece na tela: se o Host transmitir a tela, ele não vaza.
public partial class MainWindow
{
    /// Ícone de aviso (Segoe MDL2 Assets "Warning").
    private const string WarningGlyph = "\uE7BA";

    private Button _lanModeButton = null!, _ipv6ModeButton = null!;
    private StackPanel _ipv6Panel = null!;
    private Button _ipv6CopyButton = null!;

    /// "[ipv6]:porta" da sala aberta (null = sala fechada, conexão via LAN ou PC sem IPv6 público).
    private string? _publicIpv6;

    private void InitPublicIpv6()
    {
        _lanModeButton = Find<Button>("LanModeButton");
        _ipv6ModeButton = Find<Button>("Ipv6ModeButton");
        _ipv6Panel = Find<StackPanel>("Ipv6Panel");
        _ipv6CopyButton = Find<Button>("Ipv6CopyButton");

        _lanModeButton.Click += (_, _) => SetConnectionMode(ipv6: false);
        _ipv6ModeButton.Click += (_, _) => SetConnectionMode(ipv6: true);
        _ipv6CopyButton.Click += async (_, _) => await CopyPublicIpv6Async();

        UpdateConnectionModeButtons();
    }

    /// A escolha fica salva e vale ao abrir a sala.
    private void SetConnectionMode(bool ipv6)
    {
        if (_roomOpen || _preferences.HostUseIpv6 == ipv6) return;
        _preferences.HostUseIpv6 = ipv6;
        _preferences.Save();
        UpdateConnectionModeButtons();
    }

    /// Mostra qual está escolhida; com a sala aberta, a escolha trava.
    private void UpdateConnectionModeButtons()
    {
        _lanModeButton.Classes.Set("active", !_preferences.HostUseIpv6);
        _ipv6ModeButton.Classes.Set("active", _preferences.HostUseIpv6);
        _lanModeButton.IsEnabled = _ipv6ModeButton.IsEnabled = !_roomOpen;
    }

    /// Evento "started" do Host. Na conexão IPv6: mostra o botão de copiar e avisa (só no aviso
    /// temporário) que a sala pode ser acessada pela internet.
    private void ShowPublicIpv6(JsonElement started)
    {
        var ipv6Mode = started.TryGetProperty("ipv6", out var mode) && mode.ValueKind == JsonValueKind.True;
        _publicIpv6 = ipv6Mode && started.TryGetProperty("public_ipv6", out var value)
                      && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;
        var port = started.TryGetProperty("port", out var p) && p.TryGetInt32(out var number)
            ? number
            : AppPreferences.DefaultConnectionPort;

        // A explicação aparece parando o mouse no botão por 2 segundos
        ToolTip.SetTip(_ipv6CopyButton, Loc.F("Host_Ipv6Hint", $"{port}-{port + 9}"));
        SetChipText(_ipv6CopyButton, Loc.T("Host_Ipv6Copy"));
        _ipv6Panel.IsVisible = _publicIpv6 is not null;
        UpdateConnectionModeButtons();

        if (!ipv6Mode) return;

        if (_publicIpv6 is null)
        {
            Notify(Loc.T("Host_NoIpv6"), WarningGlyph);
            return;
        }

        var hasPassword = started.TryGetProperty("has_password", out var hp) && hp.ValueKind == JsonValueKind.True;
        Notify(Loc.T(hasPassword ? "Host_InternetWarning" : "Host_InternetWarningNoPassword"), WarningGlyph);
    }

    private void HidePublicIpv6()
    {
        _publicIpv6 = null;
        _ipv6Panel.IsVisible = false;
        UpdateConnectionModeButtons();
    }

    private async Task CopyPublicIpv6Async()
    {
        if (_publicIpv6 is not { } text || Clipboard is not { } clipboard) return;

        await clipboard.SetTextAsync(text);

        // "Copiado!" por um instante, depois volta a "Copiar"
        SetChipText(_ipv6CopyButton, Loc.T("Host_Ipv6Copied"));
        DispatcherTimer.RunOnce(() => SetChipText(_ipv6CopyButton, Loc.T("Host_Ipv6Copy")), TimeSpan.FromSeconds(1.5));
    }
}
