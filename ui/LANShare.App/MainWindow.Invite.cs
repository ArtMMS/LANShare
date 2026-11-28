using System.Text.Json;
using Avalonia.Controls;
using Avalonia.Input.Platform;
using Avalonia.Threading;

namespace LANShare.App;

/// Links de convite: "Copiar convite" (Host e quem está na sala) e abrir um convite
/// (clicado no navegador/chat, vindo de outro LANShare aberto, ou colado no campo de IP).
public partial class MainWindow
{
    private Button _hostInviteButton = null!, _clientInviteButton = null!;

    /// Endereços da sala do Host ("ip:porta" de cada placa de rede, e o IPv6 na conexão IPv6).
    private List<string> _hostInviteAddresses = new();

    /// Endereço da sala em que este Client está (o último que ele tentou: é o que funcionou).
    private string? _lastRoomAddress;

    private void InitInvites()
    {
        _hostInviteButton = Find<Button>("HostInviteButton");
        _clientInviteButton = Find<Button>("ClientInviteButton");
        ToolTip.SetTip(_hostInviteButton, Loc.T("Invite_CopyHint"));
        ToolTip.SetTip(_clientInviteButton, Loc.T("Invite_CopyHint"));
        _hostInviteButton.Click += async (_, _) => await CopyInviteAsync(_hostInviteButton);
        _clientInviteButton.Click += async (_, _) => await CopyInviteAsync(_clientInviteButton);

        // Outro LANShare foi aberto (por exemplo, clicando num convite): ele manda o link para cá
        SingleInstance.Received += link => Dispatcher.UIThread.Post(() => HandleInvite(link));

        // O app foi aberto por um convite
        Opened += (_, _) =>
        {
            if (InviteLink.Pending is not { } link) return;
            InviteLink.Pending = null;
            HandleInvite(link);
        };
    }

    private void UpdateInviteButtons()
    {
        _hostInviteButton.IsVisible = _roomOpen;
        _clientInviteButton.IsVisible = _clientState == ClientState.Connected;
    }

    /// Evento "started" do Host: guarda os endereços da sala para o convite.
    /// Na conexão IPv6 o IPv6 vem primeiro; depois os IPv4 (LAN, Radmin, Hamachi).
    private void RememberHostInvite(JsonElement started)
    {
        _hostInviteAddresses = new List<string>();
        var port = started.TryGetProperty("port", out var p) && p.TryGetInt32(out var number)
            ? number
            : AppPreferences.DefaultConnectionPort;

        if (started.TryGetProperty("public_ipv6", out var v6) && v6.ValueKind == JsonValueKind.String
            && v6.GetString() is { } ipv6)
        {
            _hostInviteAddresses.Add(ipv6);
        }

        if (started.TryGetProperty("local_addresses", out var locals) && locals.ValueKind == JsonValueKind.Array)
        {
            foreach (var local in locals.EnumerateArray())
            {
                if (local.TryGetProperty("ip", out var ip) && ip.GetString() is { } text)
                    _hostInviteAddresses.Add($"{text}:{port}");
            }
        }
    }

    private Invite? CurrentInvite()
    {
        if (_roomOpen)
        {
            return new Invite
            {
                Addresses = _hostInviteAddresses,
                HostName = _username,
                HasPassword = !string.IsNullOrEmpty(_passwordBox.Text),
            };
        }

        if (_clientState == ClientState.Connected && _lastRoomAddress is { } address)
        {
            return new Invite { Addresses = new List<string> { address }, HostName = _hostName };
        }

        return null;
    }

    private async Task CopyInviteAsync(Button button)
    {
        var invite = CurrentInvite();
        if (invite is null || invite.Addresses.Count == 0)
        {
            Notify(Loc.T("Invite_NoAddress"), WarningGlyph);
            return;
        }
        if (Clipboard is not { } clipboard) return;

        await clipboard.SetTextAsync(InviteLink.Create(invite));

        SetChipText(button, Loc.T("Invite_Copied"));
        DispatcherTimer.RunOnce(() => SetChipText(button, Loc.T("Invite_Copy")), TimeSpan.FromSeconds(1.5));
    }

    /// Abre um convite: entra no modo Client e conecta. Se já estiver numa sala, só avisa.
    /// Texto vazio = outro LANShare foi aberto sem convite: só traz esta janela para a frente.
    private void HandleInvite(string link)
    {
        BringToFront();
        if (string.IsNullOrWhiteSpace(link) || !_coreOk) return;

        var invite = InviteLink.Parse(link);
        if (invite is null)
        {
            Notify(Loc.T("Invite_Invalid"), WarningGlyph);
            return;
        }

        if (_roomOpen || _clientState != ClientState.Idle)
        {
            Notify(Loc.T("Invite_LeaveFirst"), WarningGlyph);
            return;
        }

        if (!_clientActive)
        {
            EnterClientMode();
            if (!_clientActive) return;
        }

        // Se o nome ainda está sendo editado, salva antes (o motor lê o nome ao conectar)
        CommitName(_profileNameBox, _profileNameError);

        _kickedReason = null;
        var (ok, error) = NativeMethods.ClientConnectInvite(invite.Addresses);
        if (!ok)
        {
            _infoText.Text = error ?? Loc.T("Client_ConnectError");
            return;
        }

        // A senha (se a sala tiver) é pedida pelo caminho normal, quando o Host pedir
        _clientState = ClientState.Connecting;
        _infoText.Text = "";
        _clientAddressBox.Text = "";
        _connectingTitle.Text = Loc.T("Client_Connecting");
        _connectingText.Text = invite.HostName is { Length: > 0 } host ? Loc.F("Invite_Joining", host) : "";
        _passwordPanel.IsVisible = false;
        UpdateClientUi();
    }

    private void BringToFront()
    {
        if (WindowState == WindowState.Minimized) WindowState = WindowState.Normal;
        Activate();
        // O Windows não deixa roubar o foco: piscar o "sempre no topo" traz a janela para a frente
        Topmost = true;
        Topmost = false;
    }
}
