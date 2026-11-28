using System.Text.Json;
using Avalonia.Controls;

namespace LANShare.App;

/// Troca de Host:
/// - o Host passa a sala para alguém (menu "⋯" ao lado do nome) e continua nela como usuário;
/// - se o Host cair, o primeiro da sucessão recebe "become_host" e esta janela vira Host.
/// Quem está na sala vai para a sala nova sozinho, sem digitar a senha (o motor cuida disso).
public partial class MainWindow
{
    private string ClientUserName(ulong id) =>
        _clientUsers.TryGetValue(id, out var name) ? name : Loc.T("Common_Someone");

    /// Botão "⋯" ao lado de cada usuário na lista do Host: Passar o Host / Expulsar.
    private Control BuildUserMenu(ulong id, string name)
    {
        var makeHost = new MenuItem { Header = Loc.T("Users_MakeHost") };
        makeHost.Click += (_, _) => TransferHost(id);

        var kick = new MenuItem { Header = Loc.T("Users_Kick") };
        kick.Click += (_, _) => NativeMethods.HostKick(id);

        var button = new Button
        {
            Content = "⋯",
            Padding = new Avalonia.Thickness(10, 2),
            Flyout = new MenuFlyout { Items = { makeHost, kick } },
        };
        ToolTip.SetTip(button, Loc.T("Users_Menu"));
        return button;
    }

    /// Passa a sala para `id`: fecha a minha sala (todos são avisados antes) e entro na dele.
    private void TransferHost(ulong id)
    {
        var (ok, error, address, token) = NativeMethods.HostTransfer(id);
        if (!ok || address is null || token is null)
        {
            _placeholderText.Text = error ?? Loc.T("Host_TransferError");
            return;
        }

        CloseRoom();
        EnterClientMode();
        if (_clientActive) StartConnection(address, token);
    }

    /// O Host caiu e eu sou o próximo: fecho o Client e abro a sala igual à anterior.
    /// Quem estava nela entra sozinho, sem senha.
    private void BecomeHost(JsonElement room)
    {
        NativeMethods.ClientStop();
        _clientActive = false;
        _scanTimer.Stop();
        ResetClientSession();

        // A sala nova tem o mesmo nome, senha e tipo de conexão (só nesta vez; as preferências não mudam)
        _roomNameBox.Text = room.TryGetProperty("room_name", out var n) && n.ValueKind == JsonValueKind.String
            ? n.GetString()
            : "";
        _passwordBox.Text = room.TryGetProperty("password", out var p) && p.ValueKind == JsonValueKind.String
            ? p.GetString()
            : "";

        ShowMode(Mode.Host);
        var json = room.GetRawText();
        if (OpenRoom(() => NativeMethods.HostStartJson(json)))
            Notify(Loc.T("Host_YouAreHost"), JoinGlyph);
        else
            UpdateUi();
    }
}
