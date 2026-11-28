using System.Text.Json;
using Avalonia.Controls;
using Avalonia.Input.Platform;
using Avalonia.Threading;

namespace LANShare.App;

/// O endereço IPv6 público do Host na sala aberta (conexão direta pela internet, sem VPN),
/// com o botão de copiar.
public partial class MainWindow
{
    private StackPanel _ipv6Panel = null!;
    private TextBlock _ipv6Text = null!, _ipv6Hint = null!;
    private Button _ipv6CopyButton = null!;

    /// "[ipv6]:porta" da sala aberta (null = sala fechada ou PC sem IPv6 público).
    private string? _publicIpv6;

    private void InitPublicIpv6()
    {
        _ipv6Panel = Find<StackPanel>("Ipv6Panel");
        _ipv6Text = Find<TextBlock>("Ipv6Text");
        _ipv6Hint = Find<TextBlock>("Ipv6Hint");
        _ipv6CopyButton = Find<Button>("Ipv6CopyButton");
        _ipv6CopyButton.Click += async (_, _) => await CopyPublicIpv6Async();
    }

    /// Evento "started" do Host: mostra o IPv6 (se o PC tiver um público).
    private void ShowPublicIpv6(JsonElement started)
    {
        _publicIpv6 = started.TryGetProperty("public_ipv6", out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;
        var port = started.TryGetProperty("port", out var p) && p.TryGetInt32(out var number)
            ? number
            : AppPreferences.DefaultConnectionPort;

        _ipv6Text.Text = _publicIpv6 ?? "";
        ToolTip.SetTip(_ipv6Text, _publicIpv6);
        _ipv6Hint.Text = Loc.F("Host_Ipv6Hint", $"{port}-{port + 9}");
        _ipv6CopyButton.Content = Loc.T("Host_Ipv6Copy");
        _ipv6Panel.IsVisible = _publicIpv6 is not null;
    }

    private void HidePublicIpv6()
    {
        _publicIpv6 = null;
        _ipv6Panel.IsVisible = false;
    }

    private async Task CopyPublicIpv6Async()
    {
        if (_publicIpv6 is not { } text || Clipboard is not { } clipboard) return;

        await clipboard.SetTextAsync(text);

        // "Copiado!" por um instante, depois volta a "Copiar"
        _ipv6CopyButton.Content = Loc.T("Host_Ipv6Copied");
        DispatcherTimer.RunOnce(() => _ipv6CopyButton.Content = Loc.T("Host_Ipv6Copy"), TimeSpan.FromSeconds(1.5));
    }
}
