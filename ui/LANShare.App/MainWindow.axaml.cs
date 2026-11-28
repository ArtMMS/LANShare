using System.Runtime.InteropServices;
using System.Text.Json;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Layout;
using Avalonia.Markup.Xaml;
using Avalonia.Media.Imaging;
using Avalonia.Platform;
using Avalonia.Threading;

namespace LANShare.App;

public partial class MainWindow : Window
{
    private enum Mode { Home, Host, Client }
    private enum ClientState { Idle, Connecting, Connected }

    private sealed record RoomEntry(
        string Name, string Address, int Users, int? MaxUsers, bool HasPassword, bool Compatible);

    // Fonte dos ícones (Windows 11 / Windows 10)
    private static readonly Avalonia.Media.FontFamily IconFont =
        new("Segoe Fluent Icons, Segoe MDL2 Assets");

    // Estrutura geral
    private readonly Grid _mainLayout, _clientLobby;
    private readonly Panel _homePanel;
    private readonly DockPanel _hostPanel, _clientPanel;
    private readonly Border _clientConnecting;
    private readonly TextBlock _versionText, _placeholderText, _infoText;
    private readonly Image _previewImage;

    // Tela de nome (primeira abertura)
    private readonly Border _nameScreen;
    private readonly TextBlock _nameError;
    private readonly TextBox _nameInput;
    private readonly Button _nameConfirmButton;

    // Cartão de perfil (rodapé da lateral)
    private readonly TextBox _profileNameBox;
    private readonly TextBlock _profileNameError;

    // Início
    private readonly Button _createRoomButton, _joinRoomButton;

    // Transmitir (Host e Client): resolução e FPS ficam no painel de escolha do que transmitir
    private readonly ComboBox _resolutionBox, _fpsBox;

    // Host
    private readonly TextBlock _statusLabel;
    private readonly TextBox _roomNameBox, _passwordBox;
    private readonly Button _roomButton, _hostBackButton;
    private readonly StackPanel _usersPanel;

    // Client
    private readonly TextBlock _clientStatusLabel, _roomsStatusText, _passwordHint,
        _clientUsersHeader, _connectingTitle, _connectingText;
    private readonly TextBox _clientAddressBox, _clientPasswordBox;
    private readonly Button _refreshRoomsButton, _passwordConfirmButton, _clientConnectButton,
        _clientBackButton, _clientDisconnectButton, _connectingCancelButton;
    private readonly ListBox _roomsList;
    private readonly StackPanel _passwordPanel, _clientUsersPanel;

    private readonly DispatcherTimer _timer = new() { Interval = TimeSpan.FromMilliseconds(16) };
    private readonly DispatcherTimer _scanTimer = new() { Interval = TimeSpan.FromSeconds(5) };

    // Buffer reaproveitado para receber a imagem do Rust (prévia ou transmissão assistida)
    private readonly byte[] _previewBuffer = new byte[NativeMethods.PreviewBufferSize];
    private WriteableBitmap? _previewBitmap;

    private Mode _mode = Mode.Home;
    private bool _coreOk;
    private string? _username;

    // A minha transmissão (Host ou Client)
    private bool _streaming;
    private bool _wasStreaming; // para avisar só quando a transmissão começa
    private string? _ownStreamInfo; // resumo da minha transmissão (barra de baixo do Client)

    // Host
    private bool _roomOpen;

    // Client
    private bool _clientActive;
    private ClientState _clientState = ClientState.Idle;
    private readonly Dictionary<ulong, string> _clientUsers = new();
    private ulong _myId;
    private string _hostName = "Host";
    private string? _roomsSignature;
    private int _roomCount;
    private string? _kickedReason;
    private int _pingMs = -1;

    // Transmissão assistida (Host e Client)
    private double _videoFps, _videoMbps;
    private double? _syncMs; // diferença média entre imagem e som (null = sem som)
    private string? _videoSize;

    public MainWindow()
    {
        // Antes das telas: o fundo animado e o radar perguntam a ele se podem animar
        AnimationGate.Attach(this);
        InitializeComponent();

        // Permite à janela receber o foco (usado para tirar o cursor do campo do nome)
        Focusable = true;

        _mainLayout = Find<Grid>("MainLayout");
        _clientLobby = Find<Grid>("ClientLobby");
        _homePanel = Find<Panel>("HomePanel");
        InitScreens();
        _hostPanel = Find<DockPanel>("HostPanel");
        _clientPanel = Find<DockPanel>("ClientPanel");
        _clientConnecting = Find<Border>("ClientConnecting");
        _versionText = Find<TextBlock>("VersionText");
        _placeholderText = Find<TextBlock>("PlaceholderText");
        _infoText = Find<TextBlock>("InfoText");
        _previewImage = Find<Image>("PreviewImage");

        _nameScreen = Find<Border>("NameScreen");
        _nameError = Find<TextBlock>("NameError");
        _nameInput = Find<TextBox>("NameInput");
        _nameConfirmButton = Find<Button>("NameConfirmButton");

        _profileNameBox = Find<TextBox>("ProfileNameBox");
        _profileNameError = Find<TextBlock>("ProfileNameError");

        _createRoomButton = Find<Button>("CreateRoomButton");
        _joinRoomButton = Find<Button>("JoinRoomButton");

        _resolutionBox = Find<ComboBox>("ResolutionBox");
        _fpsBox = Find<ComboBox>("FpsBox");

        _statusLabel = Find<TextBlock>("StatusLabel");
        _roomNameBox = Find<TextBox>("RoomNameBox");
        _passwordBox = Find<TextBox>("PasswordBox");
        _roomButton = Find<Button>("RoomButton");
        _hostBackButton = Find<Button>("HostBackButton");
        _usersPanel = Find<StackPanel>("UsersPanel");
        InitPublicIpv6();
        InitInvites();

        _clientStatusLabel = Find<TextBlock>("ClientStatusLabel");
        _roomsStatusText = Find<TextBlock>("RoomsStatusText");
        _passwordHint = Find<TextBlock>("PasswordHint");
        _clientUsersHeader = Find<TextBlock>("ClientUsersHeader");
        _connectingTitle = Find<TextBlock>("ConnectingTitle");
        _connectingText = Find<TextBlock>("ConnectingText");
        _clientAddressBox = Find<TextBox>("ClientAddressBox");
        _clientPasswordBox = Find<TextBox>("ClientPasswordBox");
        _refreshRoomsButton = Find<Button>("RefreshRoomsButton");
        _passwordConfirmButton = Find<Button>("PasswordConfirmButton");
        _clientConnectButton = Find<Button>("ClientConnectButton");
        _clientBackButton = Find<Button>("ClientBackButton");
        _clientDisconnectButton = Find<Button>("ClientDisconnectButton");
        _connectingCancelButton = Find<Button>("ConnectingCancelButton");
        _roomsList = Find<ListBox>("RoomsList");
        _passwordPanel = Find<StackPanel>("PasswordPanel");
        _clientUsersPanel = Find<StackPanel>("ClientUsersPanel");

        // Tela da sala, painel de escolha do que transmitir, cartão de perfil (avatar) e avisos
        InitRoomView();
        InitSourcePicker();
        InitAvatar();
        InitNotifications();
        InitVolume(); // antes do InitFullscreen: o Esc fecha o painel de volume antes de sair da tela cheia
        InitSoundboard(); // idem: o Esc fecha o painel de efeitos sonoros antes de sair da tela cheia
        InitPowerRequest(); // tela ligada enquanto assiste ou transmite

        // Tela de nome (primeira abertura)
        _nameConfirmButton.Click += (_, _) => ConfirmName();
        _nameInput.KeyDown += (_, e) =>
        {
            if (e.Key != Key.Enter) return;
            ConfirmName();
            e.Handled = true;
        };

        // Nome editável no cartão de perfil
        WireInlineName(_profileNameBox, _profileNameError);

        // Início
        _createRoomButton.Click += (_, _) => { ShowMode(Mode.Host); UpdateUi(); };
        _joinRoomButton.Click += (_, _) => EnterClientMode();

        // Host
        _roomButton.Click += (_, _) => ToggleRoom();
        _hostBackButton.Click += (_, _) => ShowMode(Mode.Home); // só aparece com a sala fechada

        // Client
        _refreshRoomsButton.Click += (_, _) => ScanRooms();
        _roomsList.DoubleTapped += (_, _) => ConnectToSelectedRoom();
        _roomsList.KeyDown += (_, e) =>
        {
            if (e.Key != Key.Enter) return;
            ConnectToSelectedRoom();
            e.Handled = true;
        };
        _clientConnectButton.Click += (_, _) => OnClientConnectClick();
        _clientAddressBox.KeyDown += (_, e) =>
        {
            if (e.Key != Key.Enter) return;
            OnClientConnectClick();
            e.Handled = true;
        };
        _passwordConfirmButton.Click += (_, _) => SubmitPassword();
        _clientPasswordBox.KeyDown += (_, e) =>
        {
            if (e.Key != Key.Enter) return;
            SubmitPassword();
            e.Handled = true;
        };
        _connectingCancelButton.Click += (_, _) => NativeMethods.ClientDisconnect();
        _clientDisconnectButton.Click += (_, _) => NativeMethods.ClientDisconnect();
        _clientBackButton.Click += (_, _) => LeaveClientMode();

        _timer.Tick += (_, _) => OnTick();
        _scanTimer.Tick += (_, _) =>
        {
            if (_clientActive && _clientState == ClientState.Idle) ScanRooms();
        };

        InitFullscreen();

        var savedName = ShowCoreStatus();
        if (_coreOk)
        {
            ShowMode(Mode.Home);
            if (string.IsNullOrWhiteSpace(savedName))
            {
                OpenNameScreen();
            }
            else
            {
                ApplyUsername(savedName);
            }
        }

        // Procura versão nova no GitHub (só se estiver ligado nas configurações)
        _ = CheckForUpdatesOnStartupAsync();

        Opened += (_, _) =>
        {
            if (_nameScreen.IsVisible) _nameInput.Focus();
        };
        Closing += (_, _) =>
        {
            if (!_coreOk) return;
            NativeMethods.HostStop();
            NativeMethods.ClientStop();
        };
    }

    private void InitializeComponent() => AvaloniaXamlLoader.Load(this);

    private T Find<T>(string name) where T : Control => this.FindControl<T>(name)!;

    /// Confere se a ponte C# ↔ Rust funciona. Devolve o nome salvo (null na primeira abertura).
    private string? ShowCoreStatus()
    {
        _versionText.Text = AppInfo.DisplayVersion;
        try
        {
            _ = NativeMethods.GetVersion(); // só confere que a DLL do Rust carregou
            NativeMethods.SetLanguage(Loc.Code); // mensagens do motor no idioma do app
            if (!NativeMethods.SetRoomPort(_preferences.ConnectionPort))
                _preferences.ConnectionPort = AppPreferences.DefaultConnectionPort; // o motor recusou: volta ao padrão
            var saved = NativeMethods.GetUsername();
            _coreOk = true;
            return saved;
        }
        catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException)
        {
            _versionText.Text = Loc.F("Core_Unavailable", AppInfo.DisplayVersion);
            _placeholderText.Text = Loc.T("Core_DllProblem");
            _createRoomButton.IsEnabled = _joinRoomButton.IsEnabled = _profileNameBox.IsEnabled = false;
            return null;
        }
    }

    // ───────────────────────── Nome de usuário ─────────────────────────

    /// Tela de primeira abertura (por cima de tudo, dentro do app).
    private void OpenNameScreen()
    {
        _nameInput.Text = "";
        SetInlineError(_nameError, null);

        _nameScreen.IsVisible = true;
        _mainLayout.IsEnabled = false;
        Dispatcher.UIThread.Post(() => _nameInput.Focus());
    }

    private void ConfirmName()
    {
        var (ok, name, error) = NativeMethods.SetUsername(_nameInput.Text);
        if (!ok)
        {
            SetInlineError(_nameError, error ?? Loc.T("Name_Invalid"));
            return;
        }

        ApplyUsername(name!);
        _nameScreen.IsVisible = false;
        _mainLayout.IsEnabled = true;
    }

    private void ApplyUsername(string name)
    {
        _username = name;
        _profileNameBox.Text = name;
    }

    /// O nome é enviado ao abrir a sala ou ao conectar: só dá para editar fora disso.
    private void UpdateProfileState()
    {
        _profileNameBox.IsEnabled = _coreOk && !_roomOpen && _clientState == ClientState.Idle;
    }

    /// Nome que parece texto: clicar edita; Enter ou clicar fora salva; Esc cancela.
    private void WireInlineName(TextBox box, TextBlock error)
    {
        box.LostFocus += (_, _) => CommitName(box, error);
        box.KeyDown += (_, e) =>
        {
            if (e.Key == Key.Enter)
            {
                CommitName(box, error);
                Focus(); // tira o cursor do campo
                e.Handled = true;
            }
            else if (e.Key == Key.Escape)
            {
                box.Text = _username;
                SetInlineError(error, null);
                Focus();
                e.Handled = true;
            }
        };
    }

    private void CommitName(TextBox box, TextBlock error)
    {
        var typed = box.Text?.Trim() ?? "";
        if (string.Equals(typed, _username, StringComparison.Ordinal))
        {
            box.Text = _username;
            return;
        }

        var (ok, name, message) = NativeMethods.SetUsername(typed);
        if (!ok)
        {
            box.Text = _username; // volta ao nome anterior
            SetInlineError(error, message ?? Loc.T("Name_Invalid"));
            DispatcherTimer.RunOnce(() => SetInlineError(error, null), TimeSpan.FromSeconds(3));
            return;
        }

        ApplyUsername(name!);
        SetInlineError(error, null);
    }

    private static void SetInlineError(TextBlock label, string? message)
    {
        label.Text = message ?? "";
        label.IsVisible = !string.IsNullOrEmpty(message);
    }

    // ───────────────────────── Modos (Início / Host / Client) ─────────────────────────

    private void ShowMode(Mode mode)
    {
        _mode = mode;
        _hostPanel.IsVisible = mode == Mode.Host;
        _clientPanel.IsVisible = mode == Mode.Client;
        UpdateScreens();

        HidePreview(mode switch
        {
            Mode.Host => Loc.T("Host_OpenToStart"),
            Mode.Client => Loc.T("Client_ChooseRoom"),
            _ => Loc.T("Home_ChooseOption"),
        });
        _infoText.Text = "";
        UpdateProfileState();
        UpdateStreamControls();
        UpdateVolumeControls(); // também atualiza o botão 🎉 dos efeitos sonoros
    }

    /// Decide o que aparece na área grande: salas, conexão, grade da sala, imagem ou mensagem.
    private void UpdateStage()
    {
        var lobby = _mode == Mode.Client && _clientState == ClientState.Idle;
        var connecting = _mode == Mode.Client && _clientState == ClientState.Connecting;
        var room = !lobby && !connecting && RoomViewVisible;

        _clientLobby.IsVisible = lobby;
        _clientConnecting.IsVisible = connecting;
        UpdateRadar();
        _roomView.IsVisible = room;
        _placeholderText.IsVisible = !lobby && !connecting && !room && !_previewImage.IsVisible;
    }

    private void StopTimerIfIdle()
    {
        if (!_roomOpen && !_clientActive) _timer.Stop();
    }

    /// A cada ~16 ms (60x por segundo): lê os eventos do Rust e atualiza a imagem.
    private void OnTick()
    {
        try
        {
            if (_roomOpen)
            {
                PollHostEvents();
                UpdateStageImage();
            }

            if (_clientActive)
            {
                PollClientEvents();
                if (_clientState == ClientState.Connected) UpdateStageImage();
            }
        }
        catch (Exception ex)
        {
            _infoText.Text = Loc.F("Common_Error", ex.Message);
        }
    }

    /// Assistindo alguém, a transmissão que assisto ocupa a área grande (mesmo se eu também
    /// estiver transmitindo); senão, a prévia da minha transmissão vai para o quadrado dela na grade
    /// (ou para a área grande, se eu cliquei nela).
    private void UpdateStageImage()
    {
        if (_watchState != WatchState.None) UpdateWatchFrame();
        else if (_streaming && _ownPreviewBig) UpdateOwnPreviewBig();
        else if (_streaming) UpdateOwnStreamTile();

        UpdateOwnCameraTile(); // a minha câmera no meu quadrado (só com a grade na tela)
        UpdateCameraTiles(); // as câmeras dos outros nos quadrados deles
    }

    // ───────────────────────── Transmitir (Host e Client) ─────────────────────────

    /// Dá para transmitir agora? (Host com a sala aberta ou Client conectado.)
    private bool CanStream =>
        (_mode == Mode.Host && _roomOpen) || (_mode == Mode.Client && _clientState == ClientState.Connected);

    /// Botão de transmitir da barra de baixo e painel de escolha (o mesmo nos dois modos).
    private void UpdateStreamControls()
    {
        // Aviso + som só no momento em que a transmissão começa (trocar de fonte não conta)
        var changed = _streaming != _wasStreaming;
        if (_streaming && !_wasStreaming)
            Notify(Loc.T("Notify_YouStarted"), StreamGlyph, Sound.StreamStarted);
        _wasStreaming = _streaming;

        UpdateRoomBar();
        if (_pickerOpen) UpdatePickerConfirm();

        // O ícone de tela no meu nome acompanha a minha transmissão
        if (changed) RefreshSfxUserLists();
    }

    /// Começa a transmitir o monitor escolhido no painel ("index" da lista de monitores).
    private void StartStream(int monitorIndex)
    {
        var height = _resolutionBox.SelectedIndex == 0 ? 720u : 1080u;
        var fps = _fpsBox.SelectedIndex == 0 ? 15u : 30u;
        var (ok, error) = NativeMethods.StreamStartMonitor(height, fps, monitorIndex);
        if (!ok)
        {
            _infoText.Text = error ?? Loc.T("Stream_StartError");
            return;
        }

        OnOwnStreamStarted(Loc.T("Stream_CapturingScreen"));
    }

    /// A minha transmissão começou (monitor ou janela): atualiza a lateral e a barra de baixo.
    private void OnOwnStreamStarted(string info)
    {
        _streaming = true;
        SetOwnStreamInfo(info);
        UpdateModeUi();
    }

    /// Texto da minha transmissão na barra de baixo (divide a barra com a transmissão que
    /// assisto e, no Client, com a conexão).
    private void SetOwnStreamInfo(string? text)
    {
        _ownStreamInfo = text;
        if (_mode == Mode.Client) RefreshClientInfo();
        else RefreshHostInfo();
    }

    /// Linha de informações do Host: a minha transmissão e/ou a transmissão que estou assistindo.
    private void RefreshHostInfo()
    {
        var parts = new List<string>();
        if (_streaming && _ownStreamInfo is { } own) parts.Add(own);
        if (WatchInfoText() is { } watch) parts.Add(watch);
        _infoText.Text = string.Join(" — ", parts);
    }

    /// "Transmitindo — 4.2 Mbps, 2 usuário(s)" e, quando o bitrate adaptativo reduziu a
    /// qualidade, "— Conexão instável: qualidade reduzida para 2.9 Mbps".
    /// `viewersField`: "clients" no Host, "viewers" no Client.
    private static string OwnStreamStatsText(JsonElement e, string viewersField)
    {
        var text = Loc.F("Stream_Stats", e.GetProperty("mbps").GetDouble(), e.GetProperty(viewersField).GetInt32());

        var unstable = e.TryGetProperty("unstable", out var u) && u.ValueKind == JsonValueKind.True;
        if (!unstable) return text;

        var bitrate = e.TryGetProperty("bitrate_mbps", out var b) && b.ValueKind == JsonValueKind.Number
            ? b.GetDouble()
            : 0;
        return $"{text} — {Loc.F("Stream_UnstableReduced", bitrate)}";
    }

    /// A minha transmissão terminou (parei, ou ela caiu com `error`).
    private void OnOwnStreamStopped(string? error)
    {
        _streaming = false;
        SetOwnStreamInfo(null);
        ClearOwnStreamTile(); // o quadrado da minha transmissão sai da grade no UpdateModeUi
        CloseOwnPreviewBig(); // se a prévia estava grande, volta para a grade

        // A grade (ou a transmissão que assisto) continua na tela; se a minha caiu, avisa
        if (error is not null)
        {
            Notify(Loc.F("Stream_Interrupted", error), StreamGlyph);
            if (_mode == Mode.Host && _watchState == WatchState.None)
                _infoText.Text = Loc.F("Stream_Interrupted", error);
        }

        UpdateModeUi();
    }

    /// Atualiza a lateral do modo atual (status, botões e listas).
    private void UpdateModeUi()
    {
        if (_mode == Mode.Host) UpdateUi();
        else if (_mode == Mode.Client) UpdateClientUi();
    }

    // ───────────────────────── Host ─────────────────────────

    private void ToggleRoom()
    {
        if (_roomOpen)
        {
            CloseRoom();
            ShowMode(Mode.Home); // fechar a sala já volta para o início
            return;
        }

        OpenRoom(() => NativeMethods.HostStart(
            _passwordBox.Text, null, _roomNameBox.Text, _preferences.HostUseIpv6));
    }

    /// Fecha a sala do Host (avisa todos com o Bye) e limpa a tela da sala.
    private void CloseRoom()
    {
        NativeMethods.HostStop();
        _roomOpen = false;
        _streaming = false;
        _ownStreamInfo = null;
        _peerAvatars.Clear();
        _sfxHighlights.Clear();
        ResetWatch();
        StopTimerIfIdle();
        _usersPanel.Children.Clear();
        HidePublicIpv6();
        UpdateUi();
    }

    /// Abre a sala com `start` (o botão Abrir sala, ou a sala que veio de outro Host).
    private bool OpenRoom(Func<(bool Ok, string? Error)> start)
    {
        // Se o nome ainda está sendo editado, salva antes (o motor lê o nome ao abrir a sala)
        CommitName(_profileNameBox, _profileNameError);

        var (ok, error) = start();
        if (!ok)
        {
            _placeholderText.Text = error ?? Loc.T("Host_OpenError");
            return false;
        }

        _roomOpen = true;
        _roomJoinedAt = DateTime.UtcNow;
        _peerAvatars.Clear();
        ResetWatch();
        NativeMethods.HostSetAvatar(AvatarStore.ExportForNetwork()); // vai para quem entrar
        ApplyAudioOutput(); // o Host também assiste: som na saída escolhida...
        ApplyVolume(); // ...e no volume salvo
        _timer.Start();
        UpdateUi();
        RefreshUsers(); // eu já apareço na grade da sala, antes de alguém entrar
        UpdateStage();
        return true;
    }

    private void PollHostEvents()
    {
        var changedUsers = false;
        while (NativeMethods.HostPollEvent() is { } doc)
        {
            using (doc)
            {
                var e = doc.RootElement;
                var type = e.GetProperty("type").GetString() ?? "";

                // Transmissões da sala e a transmissão que o Host assiste
                if (HandleWatchEvent(type, e)) continue;

                switch (type)
                {
                    case "started":
                        _placeholderText.Text = Loc.T("Host_RoomOpenHint");
                        ShowPublicIpv6(e);
                        RememberHostInvite(e);
                        changedUsers = true; // mostra o próprio Host na lista
                        break;
                    case "user_joined":
                        Notify(Loc.F("Notify_Joined", EventName(e)), JoinGlyph, Sound.UserJoined);
                        changedUsers = true;
                        break;
                    case "user_left":
                        _peerAvatars.Remove(e.GetProperty("id").GetUInt64());
                        Notify(Loc.F("Notify_Left", EventName(e)), LeaveGlyph, Sound.UserLeft);
                        changedUsers = true;
                        break;
                    case "user_kicked":
                        _peerAvatars.Remove(e.GetProperty("id").GetUInt64());
                        Notify(Loc.F("Notify_Kicked", EventName(e)), KickGlyph, Sound.UserLeft);
                        changedUsers = true;
                        break;
                    case "user_avatar":
                        SetPeerAvatar(e.GetProperty("id").GetUInt64(), e.GetProperty("png_base64").GetString());
                        changedUsers = true;
                        break;
                    case "sfx_played":
                        // Um Client tocou um efeito sonoro (o motor já repassou aos outros)
                        PlayRemoteSfx(e.GetProperty("user_id").GetUInt64(), e.GetProperty("sfx_id").GetUInt64(),
                            fromHostEngine: true);
                        break;
                    case "stream_started":
                        SetOwnStreamInfo(Loc.F(
                            "Stream_Started",
                            e.GetProperty("width").GetInt32(),
                            e.GetProperty("height").GetInt32(),
                            e.GetProperty("fps").GetInt32()));
                        break;
                    case "stream_stats":
                        SetOwnStreamInfo(OwnStreamStatsText(e, "clients"));
                        break;
                    case "stream_stopped":
                        OnOwnStreamStopped(e.TryGetProperty("error", out var err) && err.ValueKind == JsonValueKind.String
                            ? err.GetString()
                            : null);
                        break;
                }
            }
        }

        if (changedUsers) RefreshUsers();
    }

    /// Nome que veio num evento (ou "Alguém", se faltar).
    private static string EventName(JsonElement e) =>
        e.TryGetProperty("name", out var n) && n.ValueKind == JsonValueKind.String && !string.IsNullOrWhiteSpace(n.GetString())
            ? n.GetString()!
            : Loc.T("Common_Someone");

    /// Lista da sala (lateral e grade): primeiro o próprio Host, depois os clients (na lateral,
    /// com o botão Expulsar). Quem transmite ganha o ícone de tela; quem eu assisto fica com a borda verde.
    private void RefreshUsers()
    {
        _usersPanel.Children.Clear();
        _hostUserNames.Clear();
        var members = new List<RoomMember>();
        if (!_roomOpen)
        {
            SetRoomMembers(members);
            return;
        }

        var myName = Loc.F("Users_YouHost", _username);
        _hostUserNames[HostUserId] = _username ?? "Host";
        _usersPanel.Children.Add(BuildUserRow(_myAvatar, myName, HostUserId));
        members.Add(new RoomMember(HostUserId, myName, _myAvatar));

        using var users = NativeMethods.HostUsers();
        foreach (var user in users.RootElement.EnumerateArray())
        {
            var id = user.GetProperty("id").GetUInt64();
            var name = user.GetProperty("name").GetString() ?? "?";
            _hostUserNames[id] = name;

            _usersPanel.Children.Add(BuildUserRow(PeerAvatar(id), name, id, BuildUserMenu(id, name)));
            members.Add(new RoomMember(id, name, PeerAvatar(id)));
        }

        SetRoomMembers(members);
    }

    private void UpdateUi()
    {
        _statusLabel.Text = _roomOpen
            ? Loc.T(_streaming ? "Host_Streaming" : "Host_RoomOpen")
            : Loc.T("Host_RoomClosed");
        _roomButton.Content = Loc.T(_roomOpen ? "Host_CloseRoom" : "Host_OpenRoom");
        _roomNameBox.IsEnabled = _passwordBox.IsEnabled = !_roomOpen;
        UpdateConnectionModeButtons();
        UpdateInviteButtons();
        UpdateScreens();

        _hostBackButton.IsVisible = !_roomOpen; // com a sala aberta, "Fechar sala" já volta ao início

        UpdateStreamControls();
        UpdateProfileState();
        UpdateSoundboardControls(); // o botão 🎉 aparece com a sala aberta
    }

    // ───────────────────────── Client ─────────────────────────

    private void EnterClientMode()
    {
        var (ok, error) = NativeMethods.ClientStart();
        if (!ok)
        {
            HidePreview(error ?? Loc.T("Client_StartError"));
            return;
        }

        _clientActive = true;
        NativeMethods.ClientSetAvatar(AvatarStore.ExportForNetwork()); // vai ao Host ao entrar numa sala
        ApplyAudioOutput(); // por onde sai o som das transmissões
        ApplyVolume(); // volume salvo da última vez
        ResetClientSession();
        _roomsList.ItemsSource = null;
        _roomsSignature = null;
        _roomCount = 0;
        _clientAddressBox.Text = "";

        ShowMode(Mode.Client);
        UpdateClientUi();

        _timer.Start();
        _scanTimer.Start();
        ScanRooms();
    }

    private void LeaveClientMode()
    {
        NativeMethods.ClientStop(); // desconecta (manda o Bye) e encerra o motor
        _clientActive = false;
        _scanTimer.Stop();
        ResetClientSession();
        _roomsList.ItemsSource = null;
        _roomsSignature = null;
        _roomCount = 0;
        SetRoomsStatus("");
        StopTimerIfIdle();
        ShowMode(Mode.Home);
    }

    private void ResetClientSession()
    {
        _clientState = ClientState.Idle;
        _clientUsers.Clear();
        _clientUsersPanel.Children.Clear();
        _peerAvatars.Clear();
        _sfxHighlights.Clear();
        _passwordPanel.IsVisible = false;
        _clientPasswordBox.Text = "";
        _hostName = "Host";
        _kickedReason = null;
        _pingMs = -1;
        _streaming = false;
        _wasStreaming = false;
        _ownStreamInfo = null;
        ResetWatch();
    }

    private void ScanRooms()
    {
        if (!_clientActive) return;
        if (_roomCount == 0) SetRoomsStatus(Loc.T("Client_Searching"));
        NativeMethods.ClientScan(); // se já estiver procurando, o Rust ignora
    }

    private void SetRoomsStatus(string message)
    {
        _roomsStatusText.Text = message;
        _roomsStatusText.IsVisible = !string.IsNullOrEmpty(message);
    }

    /// Botão "Conectar" do cartão de IP.
    private void OnClientConnectClick()
    {
        if (_clientState != ClientState.Idle) return;

        var typed = _clientAddressBox.Text?.Trim();
        if (string.IsNullOrEmpty(typed))
        {
            _infoText.Text = Loc.T("Client_TypeIp");
            return;
        }

        // Um link de convite colado no campo de IP também funciona
        if (InviteLink.LooksLikeInvite(typed))
        {
            HandleInvite(typed);
            return;
        }

        StartConnection(typed);
    }

    private void ConnectToSelectedRoom()
    {
        if (_clientState != ClientState.Idle) return;
        if (_roomsList.SelectedItem is not ListBoxItem { Tag: RoomEntry room }) return;

        if (!room.Compatible)
        {
            _infoText.Text = Loc.T("Client_IncompatibleRoom");
            return;
        }
        StartConnection(room.Address);
    }

    /// `token`: o ingresso de volta (entrar na sala de um novo Host sem senha).
    private void StartConnection(string address, string? token = null)
    {
        // Se o nome ainda está sendo editado, salva antes (o motor lê o nome do settings.json ao conectar)
        CommitName(_profileNameBox, _profileNameError);

        _kickedReason = null;
        var (ok, error) = token is null
            ? NativeMethods.ClientConnect(address)
            : NativeMethods.ClientConnectResume(address, token);
        if (!ok)
        {
            _infoText.Text = error ?? Loc.T("Client_ConnectError");
            return;
        }

        _clientState = ClientState.Connecting;
        _infoText.Text = "";
        _connectingTitle.Text = Loc.T("Client_Connecting");
        _connectingText.Text = Loc.F("Client_ConnectingTo", address);
        _passwordPanel.IsVisible = false;
        UpdateClientUi();
    }

    private void SubmitPassword()
    {
        var password = _clientPasswordBox.Text ?? "";
        if (password.Length == 0) return;

        var (ok, error) = NativeMethods.ClientSubmitPassword(password);
        if (!ok)
        {
            _infoText.Text = error ?? Loc.T("Client_PasswordSendError");
            return;
        }

        _clientPasswordBox.Text = "";
        _passwordPanel.IsVisible = false;
        _connectingTitle.Text = Loc.T("Client_Connecting");
        _connectingText.Text = Loc.T("Client_CheckingPassword");
    }

    private void PollClientEvents()
    {
        while (NativeMethods.ClientPollEvent() is { } doc)
        {
            using (doc)
            {
                var e = doc.RootElement;
                var type = e.GetProperty("type").GetString() ?? "";

                // Transmissões da sala e a transmissão que o Client assiste
                if (HandleWatchEvent(type, e)) continue;

                switch (type)
                {
                    case "rooms":
                        ApplyRooms(e.GetProperty("rooms"));
                        break;

                    case "scan_failed":
                        SetRoomsStatus(e.GetProperty("error").GetString() ?? Loc.T("Client_ScanError"));
                        break;

                    case "connecting":
                        _lastRoomAddress = e.GetProperty("address").GetString();
                        _connectingText.Text = Loc.F("Client_ConnectingTo", _lastRoomAddress);
                        break;

                    case "password_required":
                        _connectingTitle.Text = Loc.T("Client_ProtectedRoom");
                        _connectingText.Text = "";
                        _passwordHint.Text = e.GetProperty("retry").GetBoolean()
                            ? Loc.T("Client_WrongPassword")
                            : Loc.T("Client_RoomHasPassword");
                        // As tentativas são por endereço e valem para a sala inteira
                        if (e.TryGetProperty("attempts_left", out var left) && left.TryGetInt32(out var attempts))
                        {
                            _passwordHint.Text += " " + (attempts == 1
                                ? Loc.T("Client_LastAttempt")
                                : Loc.F("Client_AttemptsLeft", attempts));
                        }
                        _clientPasswordBox.Text = "";
                        _passwordPanel.IsVisible = true;
                        _clientPasswordBox.Focus();
                        break;

                    case "connected":
                        _clientState = ClientState.Connected;
                        _roomJoinedAt = DateTime.UtcNow;
                        _myId = e.GetProperty("client_id").GetUInt64();
                        _hostName = e.TryGetProperty("host_name", out var hn)
                                    && hn.ValueKind == JsonValueKind.String
                                    && !string.IsNullOrWhiteSpace(hn.GetString())
                            ? hn.GetString()!
                            : "Host";
                        _clientUsers.Clear();
                        foreach (var u in e.GetProperty("users").EnumerateArray())
                            _clientUsers[u.GetProperty("id").GetUInt64()] = u.GetProperty("name").GetString() ?? "?";
                        _pingMs = -1;
                        _passwordPanel.IsVisible = false;
                        HidePreview(Loc.T("Watch_PickHint"));
                        RefreshClientUsers();
                        UpdateClientUi();
                        RefreshClientInfo();
                        break;

                    case "user_joined":
                        _clientUsers[e.GetProperty("id").GetUInt64()] = e.GetProperty("name").GetString() ?? "?";
                        Notify(Loc.F("Notify_Joined", EventName(e)), JoinGlyph, Sound.UserJoined);
                        RefreshClientUsers();
                        break;

                    case "user_left":
                    case "user_kicked":
                    {
                        var id = e.GetProperty("id").GetUInt64();
                        var kickedOut = type == "user_kicked";
                        _clientUsers.Remove(id);
                        _peerAvatars.Remove(id);
                        Notify(
                            Loc.F(kickedOut ? "Notify_Kicked" : "Notify_Left", EventName(e)),
                            kickedOut ? KickGlyph : LeaveGlyph,
                            Sound.UserLeft);
                        RefreshClientUsers();
                        break;
                    }

                    case "user_avatar":
                        SetPeerAvatar(e.GetProperty("id").GetUInt64(), e.GetProperty("png_base64").GetString());
                        RefreshClientUsers();
                        break;

                    case "sfx_played":
                        // O Host ou outro Client tocou um efeito sonoro (id 0 = o Host)
                        PlayRemoteSfx(e.GetProperty("user_id").GetUInt64(), e.GetProperty("sfx_id").GetUInt64(),
                            fromHostEngine: false);
                        break;

                    // ── A minha transmissão ──
                    case "own_stream_started":
                        SetOwnStreamInfo(Loc.F(
                            "Stream_Started",
                            e.GetProperty("width").GetInt32(),
                            e.GetProperty("height").GetInt32(),
                            e.GetProperty("fps").GetInt32()));
                        break;

                    case "own_stream_stats":
                        SetOwnStreamInfo(OwnStreamStatsText(e, "viewers"));
                        break;

                    case "own_stream_stopped":
                        OnOwnStreamStopped(e.TryGetProperty("error", out var err) && err.ValueKind == JsonValueKind.String
                            ? err.GetString()
                            : null);
                        break;

                    case "kicked":
                        _kickedReason = e.GetProperty("reason").GetString() ?? Loc.T("Client_KickedDefault");
                        _infoText.Text = _kickedReason;
                        break;

                    case "ping":
                        _pingMs = (int)e.GetProperty("rtt_ms").GetUInt64();
                        RefreshClientInfo();
                        break;

                    case "rejected":
                        EndClientSession(Loc.F("Client_Rejected", e.GetProperty("reason").GetString()));
                        break;

                    case "connect_failed":
                        EndClientSession(e.GetProperty("error").GetString() ?? Loc.T("Client_ConnectFailed"));
                        break;

                    // ── Troca de Host ──
                    case "host_handoff":
                        Notify(Loc.F("Host_HandoffNotice", ClientUserName(e.GetProperty("user_id").GetUInt64())), JoinGlyph);
                        break;
                    case "host_lost":
                        Notify(Loc.T("Host_LostNotice"), WarningGlyph);
                        break;
                    case "host_changed":
                        _peerAvatars.Clear(); // os ids mudam na sala nova
                        Notify(Loc.T("Host_ChangedNotice"), JoinGlyph);
                        break;
                    case "become_host":
                        BecomeHost(e.GetProperty("room"));
                        return; // o Client acabou: os próximos eventos são do Host

                    case "disconnected":
                        var local = e.TryGetProperty("local", out var l) && l.ValueKind == JsonValueKind.True;
                        var message = _kickedReason
                            ?? (local ? "" : Loc.F("Client_DisconnectedReason", e.GetProperty("reason").GetString()));
                        EndClientSession(message);
                        break;
                }
            }
        }
    }

    /// Volta o Client para "desconectado" (a lista de salas volta para a tela).
    private void EndClientSession(string message)
    {
        ResetClientSession();
        HidePreview("");
        _infoText.Text = message;
        UpdateClientUi();
        ScanRooms();
    }

    private void ApplyRooms(JsonElement rooms)
    {
        var entries = new List<RoomEntry>();
        foreach (var r in rooms.EnumerateArray())
        {
            entries.Add(new RoomEntry(
                r.GetProperty("name").GetString() ?? Loc.T("Room_DefaultName"),
                r.GetProperty("address").GetString() ?? "",
                r.GetProperty("users").GetInt32(),
                r.TryGetProperty("max_users", out var max) && max.ValueKind == JsonValueKind.Number
                    ? max.GetInt32()
                    : (int?)null,
                r.GetProperty("has_password").GetBoolean(),
                r.GetProperty("compatible").GetBoolean()));
        }

        _roomCount = entries.Count;
        UpdateRadar();
        SetRoomsStatus(entries.Count == 0 ? Loc.T("Client_NoRooms") : "");

        // Só refaz a lista se algo mudou (para não perder a seleção a cada busca)
        var signature = string.Join("|", entries.Select(x =>
            $"{x.Name};{x.Address};{x.Users};{x.MaxUsers};{x.HasPassword};{x.Compatible}"));
        if (signature == _roomsSignature) return;
        _roomsSignature = signature;

        var selected = (_roomsList.SelectedItem as ListBoxItem)?.Tag as RoomEntry;
        var items = entries.Select(BuildRoomItem).ToList();
        _roomsList.ItemsSource = items;
        if (selected is not null)
            _roomsList.SelectedItem = items.FirstOrDefault(i => (i.Tag as RoomEntry)?.Address == selected.Address);
    }

    private static TextBlock GlyphIcon(string glyph, double size) => new()
    {
        Text = glyph,
        FontFamily = IconFont,
        FontSize = size,
        Opacity = 0.8,
        VerticalAlignment = VerticalAlignment.Center,
    };

    private static StackPanel InfoLine(string glyph, string text)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        row.Children.Add(GlyphIcon(glyph, 12));
        row.Children.Add(new TextBlock { Text = text, FontSize = 12, Opacity = 0.75 });
        return row;
    }

    /// Cartão de uma sala: nome, endereço, usuários e senha.
    private static ListBoxItem BuildRoomItem(RoomEntry room)
    {
        var people = room.MaxUsers is { } max
            ? Loc.F("Room_UsersMax", room.Users, max)
            : Loc.F("Room_Users", room.Users);

        var details = new StackPanel { Spacing = 4 };
        details.Children.Add(new TextBlock
        {
            Text = room.Name,
            FontSize = 18,
            FontWeight = Avalonia.Media.FontWeight.SemiBold,
            TextTrimming = Avalonia.Media.TextTrimming.CharacterEllipsis,
        });
        details.Children.Add(new TextBlock { Text = room.Address, FontSize = 12, Opacity = 0.7 });
        details.Children.Add(InfoLine("\uE716", people));
        if (room.HasPassword) details.Children.Add(InfoLine("\uE72E", Loc.T("Room_WithPassword")));
        if (!room.Compatible) details.Children.Add(InfoLine("\uE7BA", Loc.T("Room_Incompatible")));

        var grid = new Grid { ColumnDefinitions = new ColumnDefinitions("*,Auto") };
        grid.Children.Add(details);
        if (room.HasPassword)
        {
            var lockIcon = GlyphIcon("\uE72E", 16);
            lockIcon.VerticalAlignment = VerticalAlignment.Top;
            Grid.SetColumn(lockIcon, 1);
            grid.Children.Add(lockIcon);
        }

        var item = new ListBoxItem { Content = grid, Tag = room };
        item.Classes.Add("room");
        return item;
    }

    /// Lista da sala (lateral e grade): primeiro o Host, depois os clients (você marcado), cada um
    /// com o avatar. Quem transmite ganha o ícone de tela; quem eu assisto fica com a borda verde.
    private void RefreshClientUsers()
    {
        _clientUsersPanel.Children.Clear();
        var members = new List<RoomMember>();

        var hostName = Loc.F("Users_Host", _hostName);
        _clientUsersPanel.Children.Add(BuildUserRow(PeerAvatar(HostUserId), hostName, HostUserId));
        members.Add(new RoomMember(HostUserId, hostName, PeerAvatar(HostUserId)));

        foreach (var (id, name) in _clientUsers.OrderBy(u => u.Key))
        {
            var mine = id == _myId;
            var avatar = mine ? _myAvatar : PeerAvatar(id);
            var label = mine ? Loc.F("Users_You", name) : name;
            _clientUsersPanel.Children.Add(BuildUserRow(avatar, label, id));
            members.Add(new RoomMember(id, label, avatar));
        }

        SetRoomMembers(members);
    }

    /// Linha de informações embaixo do vídeo: conectado, ping, a minha transmissão
    /// e a transmissão que estou assistindo.
    private void RefreshClientInfo()
    {
        if (_clientState != ClientState.Connected || _kickedReason is not null) return;

        var parts = new List<string> { Loc.T("Client_Connected") };
        if (_pingMs >= 0) parts.Add($"ping {_pingMs} ms");
        if (_streaming && _ownStreamInfo is { } own) parts.Add(own);
        if (WatchInfoText() is { } watch) parts.Add(watch);
        _infoText.Text = string.Join(" — ", parts);
    }

    private void UpdateClientUi()
    {
        var idle = _clientState == ClientState.Idle;
        var connected = _clientState == ClientState.Connected;

        _clientStatusLabel.Text = _clientState switch
        {
            ClientState.Idle => Loc.T("Client_Disconnected"),
            ClientState.Connecting => Loc.T("Client_Connecting"),
            _ => Loc.T(_streaming ? "Host_Streaming" : "Client_Connected"),
        };

        _clientUsersHeader.IsVisible = _clientUsersPanel.IsVisible = connected;
        // Na sala, quem sai é o botão vermelho da barra de baixo
        _clientDisconnectButton.IsVisible = false;
        UpdateInviteButtons();
        _clientBackButton.Content = Loc.T(idle ? "Common_BackHome" : "Client_LeaveAndBack");
        _clientBackButton.IsVisible = !connected;
        UpdateScreens();

        UpdateProfileState();
        UpdateStage();
        UpdateStreamControls();
        UpdateVolumeControls(); // os botões de volume e 🎉 dependem da conexão
    }

    // ───────────────────────── Imagem (Host e Client) ─────────────────────────

    /// Desenha na área grande a imagem BGRA que está em _previewBuffer.
    private void PaintFrame(int width, int height)
    {
        if (_previewBitmap is null || _previewBitmap.PixelSize.Width != width || _previewBitmap.PixelSize.Height != height)
        {
            _previewBitmap = new WriteableBitmap(
                new PixelSize(width, height), new Vector(96, 96), PixelFormat.Bgra8888, AlphaFormat.Opaque);
            _previewImage.Source = _previewBitmap;
        }

        using (var frame = _previewBitmap.Lock())
        {
            // Copia linha por linha: o bitmap pode ter bytes extras no fim de cada linha
            for (var y = 0; y < height; y++)
                Marshal.Copy(_previewBuffer, y * width * 4, frame.Address + y * frame.RowBytes, width * 4);
        }

        // Força o redesenho com o conteúdo novo
        _previewImage.InvalidateVisual();

        if (!_previewImage.IsVisible)
        {
            _previewImage.IsVisible = true;
            UpdateStage();
        }
    }

    private void HidePreview(string message)
    {
        _previewImage.IsVisible = false;
        _previewImage.Source = null;
        _previewBitmap = null;
        _placeholderText.Text = message;
        UpdateStage();
    }
}


