using Avalonia.Controls;
using Avalonia.Media;

namespace LANShare.App;

/// Qual tela aparece: início, criar sala, lista de salas/conectando e a sala.
/// - Fora da sala: fundo animado (partículas) atrás de tudo, lateral e cartões translúcidos.
/// - Na sala: sem animação nenhuma (leve em PCs mais fracos), fundos sólidos.
/// O rodapé (apoio + perfil) é um só e muda de lugar conforme a tela.
public partial class MainWindow
{
    private static readonly IBrush SidebarSolid = new SolidColorBrush(Color.Parse("#1B1F24"));
    private static readonly IBrush SidebarGlass = new SolidColorBrush(Color.Parse("#D9121620"));
    private static readonly IBrush StageSolid = new SolidColorBrush(Color.Parse("#111418"));

    private Grid _roomLayout = null!, _createScreen = null!;
    private Control _particles = null!;
    private Border _screenSidebar = null!, _stage = null!;
    private Border _homeFooterSlot = null!, _createFooterSlot = null!, _sidebarFooterSlot = null!;
    private StackPanel _footer = null!, _radarPanel = null!;
    private Control _radar = null!;
    private Button _supportButton = null!;
    private TextBlock _homeVersionText = null!, _createVersionText = null!;

    private void InitScreens()
    {
        _roomLayout = Find<Grid>("RoomLayout");
        _createScreen = Find<Grid>("CreateScreen");
        _particles = Find<Control>("Particles");
        _screenSidebar = Find<Border>("Sidebar");
        _stage = Find<Border>("Stage");
        _homeFooterSlot = Find<Border>("HomeFooterSlot");
        _createFooterSlot = Find<Border>("CreateFooterSlot");
        _sidebarFooterSlot = Find<Border>("SidebarFooterSlot");
        _footer = Find<StackPanel>("Footer");
        _radarPanel = Find<StackPanel>("RadarPanel");
        _radar = _radarPanel.Children.OfType<RadarControl>().First();
        _supportButton = Find<Button>("SupportButton");
        _homeVersionText = Find<TextBlock>("HomeVersionText");
        _createVersionText = Find<TextBlock>("CreateVersionText");
    }

    /// Mostra a tela certa para o momento. Chamado ao trocar de modo e quando a sala/conexão muda.
    private void UpdateScreens()
    {
        if (_roomLayout is null) return; // ainda montando a janela

        var home = _mode == Mode.Home;
        var create = _mode == Mode.Host && !_roomOpen;
        var inRoom = InRoom;

        _homePanel.IsVisible = home;
        _createScreen.IsVisible = create;
        _roomLayout.IsVisible = !home && !create;

        // Na sala o fundo animado some (e para de animar)
        _particles.IsVisible = !inRoom;
        _screenSidebar.Background = inRoom ? SidebarSolid : SidebarGlass;
        _stage.Background = inRoom ? StageSolid : Brushes.Transparent;

        MoveFooter(home ? _homeFooterSlot : create ? _createFooterSlot : _sidebarFooterSlot);
        _supportButton.IsVisible = !create; // em Criar sala, só o perfil

        var version = _versionText?.Text;
        _homeVersionText.Text = version;
        _createVersionText.Text = version;

        UpdateRadar();
        UpdateRoomBar(); // a dica do botão de sair: "Fechar a sala" (Host) ou "Sair da sala"
    }

    private void MoveFooter(Border slot)
    {
        if (ReferenceEquals(_footer.Parent, slot)) return;
        if (_footer.Parent is Border old) old.Child = null;
        slot.Child = _footer;
    }

    /// O radar aparece na lista de salas enquanto nenhuma sala foi encontrada.
    private void UpdateRadar()
    {
        if (_radarPanel is null) return;
        var show = _mode == Mode.Client && _clientState == ClientState.Idle && _roomCount == 0;
        _radarPanel.IsVisible = show;
        _radar.IsVisible = show; // o radar só anima visível
    }

    /// Troca o texto de um botão com ícone (o texto é o último TextBlock dele).
    private static void SetChipText(Button chip, string text)
    {
        if (chip.Content is StackPanel panel && panel.Children.OfType<TextBlock>().LastOrDefault() is { } label)
            label.Text = text;
        else
            chip.Content = text;
    }
}
