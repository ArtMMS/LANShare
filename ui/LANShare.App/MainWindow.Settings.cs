using System.Diagnostics;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Layout;
using Avalonia.Media;

namespace LANShare.App;

/// Painel de configurações: abre pela engrenagem, por cima de tudo, com o fundo escurecido e desfocado.
public partial class MainWindow
{
    /// Preferências da interface (lidas uma vez ao abrir o app; o painel salva as mudanças).
    private readonly AppPreferences _preferences = AppPreferences.Load();

    private Border _settingsOverlay = null!;
    private SettingsView _settingsView = null!;
    private bool _settingsOpen;

    /// Chamado uma vez, pelo InitFullscreen (o atalho da tela cheia vem das preferências).
    private void InitSettings()
    {
        _settingsView = new SettingsView
        {
            HorizontalAlignment = HorizontalAlignment.Stretch,
            VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(24),
        };
        _settingsView.CloseRequested += (_, _) => CloseSettings();
        _settingsView.PreferencesChanged += (_, _) =>
        {
            ApplyStreamDefaults();
            ApplyAudioOutput();
            ApplyAudioExclusions();
            NativeMethods.SetRoomPort(_preferences.ConnectionPort); // vale para a próxima sala/transmissão
        };
        _settingsView.RestartRequested += (_, _) => RestartForLanguage();

        _settingsOverlay = new Border
        {
            Background = new SolidColorBrush(Color.Parse("#99000000")),
            IsVisible = false,
            ZIndex = 50,
            Child = _settingsView,
        };

        // Clicar na parte escurecida (fora do painel) fecha
        _settingsOverlay.PointerPressed += (_, e) =>
        {
            if (ReferenceEquals(e.Source, _settingsOverlay)) CloseSettings();
        };

        if (Content is Panel root) root.Children.Add(_settingsOverlay);

        var settingsButton = Find<Button>("SettingsButton");
        ToolTip.SetTip(settingsButton, Loc.T("Settings_Title"));
        settingsButton.Click += (_, _) => OpenSettings();

        AddHandler(KeyDownEvent, OnSettingsKeyDown, RoutingStrategies.Tunnel);

        ApplyStreamDefaults();
        ApplyAudioExclusions();
    }

    /// Diz ao motor quais apps não transmitem som (monitor inteiro). Não precisa da sala aberta.
    private void ApplyAudioExclusions()
    {
        try
        {
            NativeMethods.SetAudioExclusions(_preferences.ExcludedExes);
        }
        catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException)
        {
            // Motor Rust indisponível: a tela inicial já mostra o problema
        }
    }

    private void OpenSettings()
    {
        if (_settingsOpen || _pickerOpen || _avatarEditorOpen) return;

        _settingsOpen = true;
        _settingsView.Load(_preferences);
        _settingsView.StartCameraSection(_cameraOn); // lista as câmeras e liga a prévia
        _settingsOverlay.IsVisible = true;

        // Fundo travado e desfocado enquanto o painel está aberto
        _mainLayout.IsEnabled = false;
        _mainLayout.Effect = new BlurEffect { Radius = 12 };
    }

    private void CloseSettings()
    {
        if (!_settingsOpen) return;

        _settingsView.CancelCapture();
        _settingsView.StopCameraSection(); // desliga a câmera da prévia
        _settingsOpen = false;
        _settingsOverlay.IsVisible = false;
        _mainLayout.IsEnabled = true;
        _mainLayout.Effect = null;
    }

    private void OnSettingsKeyDown(object? sender, KeyEventArgs e)
    {
        // Gravando a tecla do atalho: o Esc é dela ("sem atalho"), não fecha o painel
        if (!_settingsOpen || e.Key != Key.Escape || _settingsView.IsCapturingKey) return;
        CloseSettings();
        e.Handled = true;
    }

    /// Coloca a resolução e o FPS padrão nos seletores da lateral (só fora de uma transmissão).
    private void ApplyStreamDefaults()
    {
        if (_streaming) return;
        _resolutionBox.SelectedIndex = _preferences.StreamHeight == 720 ? 0 : 1;
        _fpsBox.SelectedIndex = _preferences.StreamFps == 15 ? 0 : 1;
    }

    /// Diz ao motor por onde sai o som das transmissões assistidas (Host com a sala aberta
    /// ou modo Client ligado). Se já houver som tocando, ele muda de saída na hora.
    private void ApplyAudioOutput()
    {
        if (_roomOpen || _clientActive) NativeMethods.SetAudioOutput(_preferences.AudioOutputDevice);
    }

    /// "Reiniciar agora" depois de trocar o idioma: abre o LANShare de novo e fecha este.
    /// Com sala aberta ou conectado não reinicia (derrubaria todo mundo).
    private void RestartForLanguage()
    {
        if (_roomOpen || _clientState != ClientState.Idle)
        {
            _settingsView.SetRestartMessage(Loc.T("Settings_RestartBlocked"));
            return;
        }

        try
        {
            var exe = Environment.ProcessPath ?? throw new InvalidOperationException("ProcessPath");
            // O argumento faz o novo esperar este fechar (só pode haver um LANShare aberto)
            Process.Start(new ProcessStartInfo(exe, Program.RestartedArgument)
            {
                UseShellExecute = false,
                WorkingDirectory = System.IO.Path.GetDirectoryName(exe)!,
            });
        }
        catch (Exception ex)
        {
            _settingsView.SetRestartMessage(Loc.F("Settings_RestartFailed", ex.Message));
            return;
        }

        Close();
    }

    /// O som desse tipo de aviso está ligado nas configurações?
    private bool SoundAllowed(Sound sound) => sound switch
    {
        Sound.StreamStarted => _preferences.SoundOnStreamStart,
        _ => _preferences.SoundOnUserJoinLeave,
    };
}


