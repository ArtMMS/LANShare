using System.Globalization;
using Avalonia.Markup.Xaml;

namespace LANShare.App;

internal enum AppLanguage { Portuguese, English, Spanish }

/// Textos da interface em português, inglês e espanhol.
/// O idioma é escolhido uma vez, ao abrir o app (trocar nas Configurações pede reinício).
internal static class Loc
{
    public static AppLanguage Current { get; private set; } = AppLanguage.Portuguese;

    /// "pt", "en" ou "es" (também é o que vai para o motor Rust e para o preferences.json).
    public static string Code => CodeOf(Current);

    public static readonly AppLanguage[] All = { AppLanguage.Portuguese, AppLanguage.English, AppLanguage.Spanish };

    public static string CodeOf(AppLanguage language) => language switch
    {
        AppLanguage.English => "en",
        AppLanguage.Spanish => "es",
        _ => "pt",
    };

    /// Nome do idioma escrito nele mesmo (aparece igual em qualquer idioma do app).
    public static string NativeName(AppLanguage language) => language switch
    {
        AppLanguage.English => "English",
        AppLanguage.Spanish => "Español",
        _ => "Português",
    };

    public static AppLanguage? FromCode(string? code) => code?.Trim().ToLowerInvariant() switch
    {
        "pt" => AppLanguage.Portuguese,
        "en" => AppLanguage.English,
        "es" => AppLanguage.Spanish,
        _ => null,
    };

    /// Idioma do Windows: português e espanhol têm versão própria; o resto usa inglês.
    public static AppLanguage FromSystem() => CultureInfo.CurrentUICulture.TwoLetterISOLanguageName switch
    {
        "pt" => AppLanguage.Portuguese,
        "es" => AppLanguage.Spanish,
        _ => AppLanguage.English,
    };

    /// Chamado no Program.Main, antes de qualquer janela. Sem idioma salvo = idioma do Windows.
    public static void Init(string? savedCode) => Current = FromCode(savedCode) ?? FromSystem();

    /// Texto no idioma atual. Chave desconhecida = a própria chave (fácil de achar o erro).
    public static string T(string key) =>
        Table.TryGetValue(key, out var texts) ? texts[(int)Current] : key;

    /// Texto com valores, no formato do string.Format ({0}, {1:F1}...).
    public static string F(string key, params object?[] args) =>
        string.Format(CultureInfo.CurrentCulture, T(key), args);

    // Ordem de cada linha: português, inglês, espanhol.
    // Termos técnicos (FPS, Ping, Mbps, Host, IP...) ficam iguais nos três.
    private static readonly Dictionary<string, string[]> Table = new()
    {
        // ── Geral ──
        ["Common_Cancel"] = new[] { "Cancelar", "Cancel", "Cancelar" },
        ["Common_Confirm"] = new[] { "Confirmar", "Confirm", "Confirmar" },
        ["Common_Save"] = new[] { "Salvar", "Save", "Guardar" },
        ["Common_BackHome"] = new[] { "Voltar ao início", "Back to start", "Volver al inicio" },
        ["Common_Error"] = new[] { "Erro: {0}", "Error: {0}", "Error: {0}" },
        ["Common_Someone"] = new[] { "Alguém", "Someone", "Alguien" },
        ["Link_OpenError"] = new[] { "Não foi possível abrir o link: {0}", "Could not open the link: {0}", "No se pudo abrir el enlace: {0}" },

        // ── Motor Rust ──
        ["Core_Unavailable"] = new[] { "{0} — motor Rust indisponível", "{0} — Rust engine unavailable", "{0} — motor Rust no disponible" },
        ["Core_DllProblem"] = new[]
        {
            "Problema com a lanshare_ffi.dll. Rode: cargo build --release -p lanshare-ffi",
            "Problem with lanshare_ffi.dll. Run: cargo build --release -p lanshare-ffi",
            "Problema con lanshare_ffi.dll. Ejecuta: cargo build --release -p lanshare-ffi",
        },

        // ── Título e apoio ──
        ["Title_Tooltip"] = new[] { "Abrir a página do LANShare no GitHub", "Open the LANShare page on GitHub", "Abrir la página de LANShare en GitHub" },
        ["Support_Button"] = new[] { "Apoie o LANShare", "Support LANShare", "Apoya a LANShare" },

        // ── Nome de usuário ──
        ["Name_Welcome"] = new[] { "Seja bem-vindo ao LANShare", "Welcome to LANShare", "Bienvenido a LANShare" },
        ["Name_Prompt"] = new[] { "Para começar, insira seu nome de usuário", "To get started, enter your username", "Para empezar, introduce tu nombre de usuario" },
        ["Name_Placeholder"] = new[] { "Digite seu nome de usuário...", "Type your username...", "Escribe tu nombre de usuario..." },
        ["Name_Invalid"] = new[] { "Nome inválido.", "Invalid name.", "Nombre no válido." },
        ["Profile_EditNameTooltip"] = new[] { "Clique para editar o nome", "Click to edit your name", "Haz clic para editar el nombre" },

        // ── Início ──
        ["Home_Start"] = new[] { "COMEÇAR", "GET STARTED", "EMPEZAR" },
        ["Home_CreateRoom"] = new[] { "Criar sala", "Create room", "Crear sala" },
        ["Home_JoinRoom"] = new[] { "Entrar em sala", "Join room", "Unirse a una sala" },
        ["Home_ChooseOption"] = new[] { "Escolha uma opção ao lado para começar.", "Choose an option on the side to get started.", "Elige una opción del lateral para empezar." },

        // ── Host ──
        ["Host_StatusHeader"] = new[] { "STATUS", "STATUS", "ESTADO" },
        ["Host_ConnectionHeader"] = new[] { "CONEXÃO", "CONNECTION", "CONEXIÓN" },
        ["Host_RoomNamePlaceholder"] = new[] { "Nome da sala (opcional)", "Room name (optional)", "Nombre de la sala (opcional)" },
        ["Host_PasswordPlaceholder"] = new[] { "Senha (opcional)", "Password (optional)", "Contraseña (opcional)" },
        ["Host_OpenRoom"] = new[] { "Abrir sala", "Open room", "Abrir sala" },
        ["Host_CloseRoom"] = new[] { "Fechar sala", "Close room", "Cerrar sala" },
        ["Host_RoomOpen"] = new[] { "Sala aberta", "Room open", "Sala abierta" },
        ["Host_RoomClosed"] = new[] { "Sala fechada", "Room closed", "Sala cerrada" },
        ["Host_Streaming"] = new[] { "Transmitindo", "Streaming", "Transmitiendo" },
        ["Host_OpenToStart"] = new[] { "Abra a sala para começar.", "Open the room to get started.", "Abre la sala para empezar." },
        ["Host_OpenError"] = new[] { "Erro ao abrir a sala.", "Error opening the room.", "Error al abrir la sala." },
        ["Host_RoomOpenHint"] = new[]
        {
            "Sala aberta. Clique em Iniciar transmissão, ou no ícone de tela ao lado de um nome para assistir.",
            "Room open. Click Start stream, or the screen icon next to a name to watch.",
            "Sala abierta. Haz clic en Iniciar transmisión, o en el icono de pantalla junto a un nombre para ver.",
        },

        // ── Lista de usuários ──
        ["Room_UsersHeader"] = new[] { "USUÁRIOS NA SALA", "USERS IN THE ROOM", "USUARIOS EN LA SALA" },
        ["Room_OpenTooltip"] = new[] { "Abrir a tela da sala", "Open the room screen", "Abrir la pantalla de la sala" },
        ["Room_YourStream"] = new[] { "Sua transmissão", "Your stream", "Tu transmisión" },
        ["Room_WatchCameraTooltip"] = new[] { "Ver a câmera grande", "View the camera in large", "Ver la cámara en grande" },
        ["Room_CameraTurnOn"] = new[] { "Ligar a câmera", "Turn on the camera", "Encender la cámara" },
        ["Room_CameraTurnOff"] = new[] { "Desligar a câmera", "Turn off the camera", "Apagar la cámara" },
        ["Camera_StartError"] = new[] { "Não foi possível ligar a câmera.", "Could not turn on the camera.", "No se pudo encender la cámara." },
        ["Camera_Stopped"] = new[] { "A câmera desligou: {0}", "The camera turned off: {0}", "La cámara se apagó: {0}" },
        ["Picker_QualityLocked"] = new[] { "Para mudar, pare a transmissão primeiro.", "To change it, stop the stream first.", "Para cambiarlo, detén la transmisión primero." },
        ["Room_YourStreamTooltip"] = new[] { "Ver a sua transmissão grande", "View your stream in large", "Ver tu transmisión en grande" },
        ["Users_YouHost"] = new[] { "{0} (você, host)", "{0} (you, host)", "{0} (tú, host)" },
        ["Users_You"] = new[] { "{0} (você)", "{0} (you)", "{0} (tú)" },
        ["Users_Host"] = new[] { "{0} (host)", "{0} (host)", "{0} (host)" },
        ["Users_Kick"] = new[] { "Expulsar", "Kick", "Expulsar" },
        ["Invite_Copy"] = new[] { "Copiar convite", "Copy invite", "Copiar invitación" },
        ["Invite_Copied"] = new[] { "Convite copiado!", "Invite copied!", "¡Invitación copiada!" },
        ["Invite_CopyHint"] = new[]
        {
            "Copia um link para entrar nesta sala (a senha não vai no link). Quem tem o LANShare clica no link ou cola ele no campo de IP.",
            "Copies a link to join this room (the password is not in the link). People with LANShare click the link or paste it into the IP field.",
            "Copia un enlace para entrar en esta sala (la contraseña no va en el enlace). Quien tiene LANShare hace clic en el enlace o lo pega en el campo de IP.",
        },
        ["Invite_Invalid"] = new[] { "Este convite não é válido.", "This invite is not valid.", "Esta invitación no es válida." },
        ["Invite_LeaveFirst"] = new[]
        {
            "Você recebeu um convite: saia da sala atual para entrar nele.",
            "You received an invite: leave the current room to join it.",
            "Recibiste una invitación: sal de la sala actual para entrar.",
        },
        ["Invite_Joining"] = new[] { "Entrando na sala de {0}...", "Joining {0}'s room...", "Entrando en la sala de {0}..." },
        ["Invite_NoAddress"] = new[]
        {
            "Não há endereço para o convite (o PC não tem rede?).",
            "There is no address for the invite (no network on this PC?).",
            "No hay dirección para la invitación (¿el PC no tiene red?).",
        },
        ["Users_MakeHost"] = new[] { "Passar o Host", "Make Host", "Pasar el Host" },
        ["Users_Menu"] = new[] { "Opções", "Options", "Opciones" },
        ["Host_TransferError"] = new[] { "Não foi possível passar o Host.", "Could not hand over the Host.", "No se pudo pasar el Host." },
        ["Host_HandoffNotice"] = new[] { "{0} agora é o Host. Entrando na sala dele...", "{0} is now the Host. Joining their room...", "{0} ahora es el Host. Entrando en su sala..." },
        ["Host_LostNotice"] = new[] { "O Host caiu. Tentando voltar...", "The Host dropped. Trying to reconnect...", "El Host se cayó. Intentando volver..." },
        ["Host_ChangedNotice"] = new[] { "Entrando na sala do novo Host...", "Joining the new Host's room...", "Entrando en la sala del nuevo Host..." },
        ["Host_YouAreHost"] = new[] { "Você agora é o Host da sala.", "You are now the room's Host.", "Ahora eres el Host de la sala." },

        // ── Transmissão ──
        ["Stream_Start"] = new[] { "Iniciar transmissão", "Start stream", "Iniciar transmisión" },
        ["Stream_Change"] = new[] { "Alterar transmissão", "Change stream", "Cambiar transmisión" },
        ["Stream_Stop"] = new[] { "Parar transmissão", "Stop stream", "Detener transmisión" },
        ["Stream_StartError"] = new[] { "Erro ao iniciar a transmissão.", "Error starting the stream.", "Error al iniciar la transmisión." },
        ["Stream_ChangeError"] = new[] { "Não foi possível alterar a transmissão.", "Could not change the stream.", "No se pudo cambiar la transmisión." },
        ["Stream_ChangedWindow"] = new[] { "Transmissão alterada para a janela.", "Stream switched to the window.", "Transmisión cambiada a la ventana." },
        ["Stream_ChangedMonitor"] = new[] { "Transmissão alterada para o monitor.", "Stream switched to the monitor.", "Transmisión cambiada al monitor." },
        ["Stream_CapturingScreen"] = new[]
        {
            "Capturando a tela. A imagem é enviada quando um usuário entrar.",
            "Capturing the screen. The image is sent when a user joins.",
            "Capturando la pantalla. La imagen se envía cuando entre un usuario.",
        },
        ["Stream_CapturingWindow"] = new[]
        {
            "Capturando a janela. A imagem é enviada quando um usuário entrar.",
            "Capturing the window. The image is sent when a user joins.",
            "Capturando la ventana. La imagen se envía cuando entre un usuario.",
        },
        ["Stream_Started"] = new[] { "Transmitindo {0}x{1} @ {2} FPS", "Streaming {0}x{1} @ {2} FPS", "Transmitiendo {0}x{1} @ {2} FPS" },
        ["Stream_Stats"] = new[] { "Transmitindo — {0:F1} Mbps, {1} usuário(s)", "Streaming — {0:F1} Mbps, {1} user(s)", "Transmitiendo — {0:F1} Mbps, {1} usuario(s)" },
        ["Stream_Unstable"] = new[] { "Conexão instável", "Unstable connection", "Conexión inestable" },
        ["Stream_UnstableReduced"] = new[]
        {
            "Conexão instável: qualidade reduzida para {0:F1} Mbps",
            "Unstable connection: quality lowered to {0:F1} Mbps",
            "Conexión inestable: calidad reducida a {0:F1} Mbps",
        },
        ["Stream_Interrupted"] = new[] { "Transmissão interrompida: {0}", "Stream interrupted: {0}", "Transmisión interrumpida: {0}" },
        ["Stream_Stopped"] = new[] { "Transmissão parada.", "Stream stopped.", "Transmisión detenida." },

        // ── Assistir ──
        ["Watch_Tooltip"] = new[] { "Assistir a transmissão", "Watch the stream", "Ver la transmisión" },
        ["Watch_StopTooltip"] = new[] { "Parar de assistir", "Stop watching", "Dejar de ver" },
        ["Overlay_You"] = new[] { "Você", "You", "Tú" },
        ["Overlay_Hide"] = new[] { "Esconder esta câmera", "Hide this camera", "Ocultar esta cámara" },
        ["Camera_HideTooltip"] = new[] { "Esconder a câmera", "Hide the camera", "Ocultar la cámara" },
        ["Camera_ShowTooltip"] = new[] { "Mostrar a câmera", "Show the camera", "Mostrar la cámara" },
        ["Settings_HideCameras"] = new[] { "Esconder/mostrar câmeras", "Hide/show cameras", "Ocultar/mostrar cámaras" },
        ["Settings_HideCamerasHint"] = new[]
        {
            "Uma vez esconde todas as câmeras; de novo mostra todas. Esc deixa sem atalho.",
            "Once hides all cameras; again shows them all. Esc leaves it without a shortcut.",
            "Una vez oculta todas las cámaras; otra vez las muestra todas. Esc lo deja sin atajo.",
        },
        ["Camera_OwnTooltip"] = new[] { "A sua câmera está ligada", "Your camera is on", "Tu cámara está encendida" },
        ["Settings_Camera"] = new[] { "Câmera", "Camera", "Cámara" },
        ["Settings_CameraDevice"] = new[] { "Dispositivo", "Device", "Dispositivo" },
        ["Settings_CameraResolution"] = new[] { "Resolução", "Resolution", "Resolución" },
        ["Settings_CameraFps"] = new[] { "FPS", "FPS", "FPS" },
        ["Settings_CameraHint"] = new[]
        {
            "A lista mostra só o que a câmera suporta. Quem abrir a sua câmera grande recebe nesta qualidade; os quadrados da sala recebem até 720p.",
            "The list only shows what the camera supports. Whoever opens your camera in large gets this quality; the room tiles get up to 720p.",
            "La lista solo muestra lo que admite la cámara. Quien abra tu cámara en grande la recibe con esta calidad; los cuadros de la sala reciben hasta 720p.",
        },
        ["Settings_CameraSearching"] = new[] { "Procurando câmeras...", "Looking for cameras...", "Buscando cámaras..." },
        ["Settings_CameraNone"] = new[] { "Nenhuma câmera encontrada.", "No camera found.", "No se encontró ninguna cámara." },
        ["Settings_CameraStarting"] = new[] { "Ligando a câmera...", "Turning on the camera...", "Encendiendo la cámara..." },
        ["Settings_CameraInUse"] = new[]
        {
            "A sua câmera está ligada na sala (o seu quadrado mostra a imagem). As mudanças valem na próxima vez que você ligar.",
            "Your camera is on in the room (your tile shows the image). Changes apply the next time you turn it on.",
            "Tu cámara está encendida en la sala (tu cuadro muestra la imagen). Los cambios se aplican la próxima vez que la enciendas.",
        },
        ["Settings_CameraError"] = new[] { "Não foi possível ligar a câmera: {0}", "Could not turn on the camera: {0}", "No se pudo encender la cámara: {0}" },
        ["Settings_CameraModesError"] = new[] { "Não foi possível ler os formatos da câmera: {0}", "Could not read the camera formats: {0}", "No se pudieron leer los formatos de la cámara: {0}" },
        ["Watch_OwnTooltip"] = new[] { "Você está transmitindo (clique para ver grande)", "You are streaming (click to view in large)", "Estás transmitiendo (haz clic para verla en grande)" },
        ["Watch_PickHint"] = new[]
        {
            "Clique no ícone de tela ao lado de um nome para assistir a transmissão.",
            "Click the screen icon next to a name to watch their stream.",
            "Haz clic en el icono de pantalla junto a un nombre para ver su transmisión.",
        },
        ["Watch_Connecting"] = new[] { "Conectando à transmissão de {0}...", "Connecting to {0}'s stream...", "Conectando a la transmisión de {0}..." },
        ["Watch_Watching"] = new[] { "Assistindo {0}", "Watching {0}", "Viendo a {0}" },
        ["Watch_Error"] = new[] { "Não foi possível assistir: {0}", "Could not watch: {0}", "No se pudo ver: {0}" },
        ["Watch_Failed"] = new[] { "Não foi possível assistir {0}: {1}", "Could not watch {0}: {1}", "No se pudo ver a {0}: {1}" },
        ["Watch_Ended"] = new[] { "A transmissão de {0} terminou.", "{0}'s stream ended.", "La transmisión de {0} terminó." },
        ["Watch_Lost"] = new[] { "A transmissão de {0} caiu: {1}", "{0}'s stream dropped: {1}", "Se cayó la transmisión de {0}: {1}" },
        ["Watch_DeniedNotStreaming"] = new[] { "{0} não está transmitindo.", "{0} isn't streaming.", "{0} no está transmitiendo." },
        ["Watch_DeniedSelf"] = new[] { "Você não pode assistir a própria transmissão.", "You can't watch your own stream.", "No puedes ver tu propia transmisión." },
        ["Watch_DeniedBusy"] = new[] { "Pare a sua transmissão para assistir outra pessoa.", "Stop your stream to watch someone else.", "Detén tu transmisión para ver a otra persona." },

        // ── Avisos (canto da janela) ──
        ["Notify_Joined"] = new[] { "{0} entrou na sala.", "{0} joined the room.", "{0} entró en la sala." },
        ["Notify_Left"] = new[] { "{0} saiu da sala.", "{0} left the room.", "{0} salió de la sala." },
        ["Notify_Kicked"] = new[] { "{0} foi removido da sala.", "{0} was removed from the room.", "{0} fue expulsado de la sala." },
        ["Notify_YouStarted"] = new[] { "Você iniciou a transmissão.", "You started the stream.", "Iniciaste la transmisión." },
        ["Notify_HostStarted"] = new[] { "{0} iniciou a transmissão.", "{0} started the stream.", "{0} inició la transmisión." },
        ["Notify_StreamEnded"] = new[] { "{0} encerrou a transmissão.", "{0} ended the stream.", "{0} terminó la transmisión." },

        // ── Client ──
        ["Client_Disconnect"] = new[] { "Desconectar", "Disconnect", "Desconectar" },
        ["Client_Disconnected"] = new[] { "Desconectado", "Disconnected", "Desconectado" },
        ["Client_Connecting"] = new[] { "Conectando...", "Connecting...", "Conectando..." },
        ["Client_Connected"] = new[] { "Conectado", "Connected", "Conectado" },
        ["Client_LeaveAndBack"] = new[] { "Sair da sala e voltar", "Leave room and go back", "Salir de la sala y volver" },
        ["Client_RoomsSection"] = new[] { "SALAS NA REDE", "ROOMS ON THE NETWORK", "SALAS EN LA RED" },
        ["Client_RoomsTitle"] = new[] { "Salas na rede atual", "Rooms on this network", "Salas en la red actual" },
        ["Client_Refresh"] = new[] { "Atualizar", "Refresh", "Actualizar" },
        ["Client_IpSection"] = new[] { "CONEXÃO POR IP", "CONNECT BY IP", "CONEXIÓN POR IP" },
        ["Client_IpTitle"] = new[] { "Ou entre por IP", "Or join by IP", "O entra por IP" },
        ["Client_IpPlaceholder"] = new[] { "IP da sala (ex.: 192.168.0.10)", "Room IP (e.g. 192.168.0.10)", "IP de la sala (ej.: 192.168.0.10)" },
        ["Client_Connect"] = new[] { "Conectar", "Connect", "Conectar" },
        ["Client_RoomHasPassword"] = new[] { "Esta sala tem senha.", "This room has a password.", "Esta sala tiene contraseña." },
        ["Client_PasswordPlaceholder"] = new[] { "Senha da sala", "Room password", "Contraseña de la sala" },
        ["Client_Enter"] = new[] { "Entrar", "Join", "Entrar" },
        ["Client_ChooseRoom"] = new[] { "Escolha uma sala para entrar.", "Choose a room to join.", "Elige una sala para entrar." },
        ["Client_StartError"] = new[] { "Erro ao iniciar o modo cliente.", "Error starting client mode.", "Error al iniciar el modo cliente." },
        ["Client_Searching"] = new[] { "Procurando salas...", "Searching for rooms...", "Buscando salas..." },
        ["Client_ScanError"] = new[] { "Erro ao procurar salas.", "Error searching for rooms.", "Error al buscar salas." },
        ["Client_NoRooms"] = new[] { "Nenhuma sala encontrada na rede.", "No rooms found on the network.", "No se encontraron salas en la red." },
        ["Client_TypeIp"] = new[]
        {
            "Digite o IP da sala ou dê um duplo clique em uma sala da lista.",
            "Type the room IP or double-click a room in the list.",
            "Escribe la IP de la sala o haz doble clic en una sala de la lista.",
        },
        ["Client_IncompatibleRoom"] = new[]
        {
            "Esta sala usa uma versão incompatível do LANShare.",
            "This room uses an incompatible version of LANShare.",
            "Esta sala usa una versión incompatible de LANShare.",
        },
        ["Client_ConnectError"] = new[] { "Erro ao conectar.", "Error connecting.", "Error al conectar." },
        ["Client_ConnectingTo"] = new[] { "Conectando a {0}...", "Connecting to {0}...", "Conectando a {0}..." },
        ["Client_PasswordSendError"] = new[] { "Erro ao enviar a senha.", "Error sending the password.", "Error al enviar la contraseña." },
        ["Client_CheckingPassword"] = new[] { "Verificando a senha...", "Checking the password...", "Verificando la contraseña..." },
        ["Client_ProtectedRoom"] = new[] { "Sala protegida", "Protected room", "Sala protegida" },
        ["Client_WrongPassword"] = new[] { "Senha incorreta. Tente novamente.", "Wrong password. Try again.", "Contraseña incorrecta. Inténtalo de nuevo." },
        ["Client_AttemptsLeft"] = new[] { "Tentativas restantes: {0}.", "Attempts left: {0}.", "Intentos restantes: {0}." },
        ["Client_LastAttempt"] = new[]
        {
            "Última tentativa: se errar, só dá para entrar numa sala nova.",
            "Last attempt: if it fails, you can only join a new room.",
            "Último intento: si fallas, solo podrás entrar en una sala nueva.",
        },
        ["Client_WaitingStream"] = new[] { "Conectado. Aguardando a transmissão do Host.", "Connected. Waiting for the Host's stream.", "Conectado. Esperando la transmisión del Host." },
        ["Client_KickedDefault"] = new[] { "Você foi removido pelo Host.", "You were removed by the Host.", "El Host te ha expulsado de la sala." },
        ["Client_VideoError"] = new[] { "Erro no vídeo.", "Video error.", "Error de vídeo." },
        ["Client_AudioError"] = new[] { "Erro no som da transmissão.", "Stream audio error.", "Error en el sonido de la transmisión." },

        // ── Volume (botão sobre o vídeo) ──
        ["Volume_Tooltip"] = new[] { "Volume da transmissão", "Stream volume", "Volumen de la transmisión" },
        ["Volume_Mute"] = new[] { "Silenciar", "Mute", "Silenciar" },
        ["Volume_Unmute"] = new[] { "Ativar som", "Unmute", "Activar sonido" },
        ["Client_Rejected"] = new[] { "Entrada recusada: {0}", "Join refused: {0}", "Entrada rechazada: {0}" },
        ["Client_ConnectFailed"] = new[] { "Não foi possível conectar.", "Could not connect.", "No se pudo conectar." },
        ["Client_DisconnectedReason"] = new[] { "Desconectado: {0}", "Disconnected: {0}", "Desconectado: {0}" },

        // ── Efeitos sonoros (soundboard) ──
        ["Sfx_Title"] = new[] { "Efeitos sonoros", "Sound effects", "Efectos de sonido" },
        ["Sfx_Add"] = new[] { "Adicionar som", "Add sound", "Añadir sonido" },
        ["Sfx_Empty"] = new[]
        {
            "Nenhum som ainda. Clique em Adicionar som ou arraste um arquivo para cá.",
            "No sounds yet. Click Add sound or drag a file here.",
            "Todavía no hay sonidos. Haz clic en Añadir sonido o arrastra un archivo aquí.",
        },
        ["Sfx_AddTitle"] = new[] { "Adicionar som", "Add sound", "Añadir sonido" },
        ["Sfx_ClickToChoose"] = new[] { "Clique para escolher um som", "Click to choose a sound", "Haz clic para elegir un sonido" },
        ["Sfx_OrDrag"] = new[] { "ou arraste o arquivo para cá", "or drag the file here", "o arrastra el archivo aquí" },
        ["Sfx_Formats"] = new[] { "MP3, WAV ou OGG · até 10 segundos", "MP3, WAV or OGG · up to 10 seconds", "MP3, WAV u OGG · hasta 10 segundos" },
        ["Sfx_Checking"] = new[] { "Verificando o arquivo...", "Checking the file...", "Comprobando el archivo..." },
        ["Sfx_ChooseAnother"] = new[] { "Escolher outro arquivo", "Choose another file", "Elegir otro archivo" },
        ["Sfx_Preview"] = new[] { "Ouvir", "Preview", "Escuchar" },
        ["Sfx_Duration"] = new[] { "{0:F1} s", "{0:F1} s", "{0:F1} s" },
        ["Sfx_NameLabel"] = new[] { "Nome do som", "Sound name", "Nombre del sonido" },
        ["Sfx_NameHint"] = new[]
        {
            "Dica: cole um emoji no nome (ex.: Quack 🦆).",
            "Tip: paste an emoji into the name (e.g. Quack 🦆).",
            "Consejo: pega un emoji en el nombre (ej.: Quack 🦆).",
        },
        ["Sfx_VolumeTooltip"] = new[] { "Volume dos efeitos sonoros", "Sound effects volume", "Volumen de los efectos de sonido" },
        ["Sfx_PlayLocal"] = new[] { "Ouvir só para mim", "Play only for me", "Escuchar solo yo" },
        ["Sfx_Rename"] = new[] { "Renomear", "Rename", "Cambiar nombre" },
        ["Sfx_Remove"] = new[] { "Remover", "Remove", "Quitar" },
        ["Sfx_RenamePlaceholder"] = new[] { "Nome do som", "Sound name", "Nombre del sonido" },
        ["Sfx_FileType"] = new[] { "Sons", "Sounds", "Sonidos" },
        ["Sfx_PickerTitle"] = new[] { "Escolha um som (até 10 segundos)", "Choose a sound (up to 10 seconds)", "Elige un sonido (hasta 10 segundos)" },
        ["Sfx_DefaultName"] = new[] { "Som", "Sound", "Sonido" },
        ["Sfx_TooLong"] = new[]
        {
            "Esse som tem {0:F1} s. O máximo é 10 segundos.",
            "This sound is {0:F1} s long. The maximum is 10 seconds.",
            "Este sonido dura {0:F1} s. El máximo es 10 segundos.",
        },
        ["Sfx_TooBig"] = new[] { "O arquivo é grande demais (máximo de 4 MB).", "The file is too large (4 MB max).", "El archivo es demasiado grande (máximo 4 MB)." },
        ["Sfx_Unsupported"] = new[] { "Formato não suportado. Use MP3, WAV ou OGG.", "Unsupported format. Use MP3, WAV or OGG.", "Formato no compatible. Usa MP3, WAV u OGG." },
        ["Sfx_OpenError"] = new[]
        {
            "Não foi possível abrir esse som. Use MP3, WAV ou OGG.",
            "Could not open this sound. Use MP3, WAV or OGG.",
            "No se pudo abrir este sonido. Usa MP3, WAV u OGG.",
        },
        ["Sfx_EmptySound"] = new[] { "Esse arquivo não tem som.", "This file has no sound.", "Este archivo no tiene sonido." },
        ["Sfx_SaveError"] = new[] { "Não foi possível salvar o som: {0}", "Could not save the sound: {0}", "No se pudo guardar el sonido: {0}" },
        ["Sfx_RemoveError"] = new[] { "Não foi possível remover o som: {0}", "Could not remove the sound: {0}", "No se pudo quitar el sonido: {0}" },
        ["Sfx_PlayError"] = new[] { "Não foi possível tocar o som: {0}", "Could not play the sound: {0}", "No se pudo reproducir el sonido: {0}" },
        ["Sfx_SendError"] = new[] { "O som não foi enviado para a sala: {0}", "The sound was not sent to the room: {0}", "El sonido no se envió a la sala: {0}" },
        ["Sfx_NoOutput"] = new[] { "Nenhuma saída de áudio encontrada neste PC.", "No audio output found on this PC.", "No se encontró ninguna salida de audio en este PC." },

        // ── Cartões de sala ──
        ["Room_DefaultName"] = new[] { "Sala", "Room", "Sala" },
        ["Room_Users"] = new[] { "{0} na sala", "{0} in the room", "{0} en la sala" },
        ["Room_UsersMax"] = new[] { "{0}/{1} na sala", "{0}/{1} in the room", "{0}/{1} en la sala" },
        ["Room_WithPassword"] = new[] { "com senha", "password protected", "con contraseña" },
        ["Room_Incompatible"] = new[] { "versão incompatível", "incompatible version", "versión incompatible" },

        // ── Escolha do que transmitir ──
        ["Picker_MonitorsTab"] = new[] { "Monitores inteiros", "Entire monitors", "Monitores completos" },
        ["Picker_WindowsTab"] = new[] { "Janela específica", "Specific window", "Ventana específica" },
        ["Picker_NoMonitors"] = new[] { "Nenhum monitor encontrado.", "No monitors found.", "No se encontró ningún monitor." },
        ["Picker_NoWindows"] = new[] { "Nenhuma janela aberta para transmitir.", "No open windows to stream.", "No hay ventanas abiertas para transmitir." },
        ["Picker_MonitorN"] = new[] { "Monitor {0}", "Monitor {0}", "Monitor {0}" },
        ["Picker_WindowDefault"] = new[] { "Janela", "Window", "Ventana" },
        ["Picker_Primary"] = new[] { "Principal", "Primary", "Principal" },
        ["Picker_Minimized"] = new[] { "Minimizada", "Minimized", "Minimizada" },
        ["Picker_AudioTooltip"] = new[] { "Transmissão de som", "Stream audio", "Transmisión de sonido" },

        // ── Avatar ──
        ["Avatar_ChangeTooltip"] = new[] { "Alterar avatar", "Change avatar", "Cambiar avatar" },
        ["Avatar_Title"] = new[] { "Alterar avatar", "Change avatar", "Cambiar avatar" },
        ["Avatar_ClickToChoose"] = new[] { "Clique para escolher uma imagem", "Click to choose an image", "Haz clic para elegir una imagen" },
        ["Avatar_OrDrag"] = new[] { "ou arraste ela para cá", "or drag it here", "o arrástrala aquí" },
        ["Avatar_ChooseAnother"] = new[] { "Escolher outra imagem", "Choose another image", "Elegir otra imagen" },
        ["Avatar_Remove"] = new[] { "Remover avatar", "Remove avatar", "Quitar avatar" },
        ["Avatar_FileType"] = new[] { "Imagens", "Images", "Imágenes" },
        ["Avatar_PickerTitle"] = new[] { "Escolha uma imagem para o avatar", "Choose an image for your avatar", "Elige una imagen para el avatar" },
        ["Avatar_NoGif"] = new[]
        {
            "GIF não é aceito como avatar. Use PNG, JPG, BMP ou WEBP.",
            "GIF is not accepted as an avatar. Use PNG, JPG, BMP or WEBP.",
            "GIF no se acepta como avatar. Usa PNG, JPG, BMP o WEBP.",
        },
        ["Avatar_TooSmall"] = new[] { "Essa imagem é pequena demais.", "This image is too small.", "Esta imagen es demasiado pequeña." },
        ["Avatar_OpenError"] = new[]
        {
            "Não foi possível abrir essa imagem. Use PNG, JPG, BMP ou WEBP.",
            "Could not open this image. Use PNG, JPG, BMP or WEBP.",
            "No se pudo abrir esta imagen. Usa PNG, JPG, BMP o WEBP.",
        },
        ["Avatar_SaveError"] = new[] { "Não foi possível salvar o avatar: {0}", "Could not save the avatar: {0}", "No se pudo guardar el avatar: {0}" },
        ["Avatar_RemoveError"] = new[] { "Não foi possível remover o avatar: {0}", "Could not remove the avatar: {0}", "No se pudo quitar el avatar: {0}" },

        // ── Configurações ──
        ["Settings_Title"] = new[] { "Configurações", "Settings", "Configuración" },
        ["Settings_CloseTooltip"] = new[] { "Fechar (Esc)", "Close (Esc)", "Cerrar (Esc)" },
        ["Settings_Shortcuts"] = new[] { "Atalhos", "Shortcuts", "Atajos" },
        ["Settings_Fullscreen"] = new[] { "Tela cheia", "Fullscreen", "Pantalla completa" },
        ["Settings_ShortcutHint"] = new[]
        {
            "Clique e pressione uma tecla. Esc deixa sem atalho.",
            "Click and press a key. Esc leaves it without a shortcut.",
            "Haz clic y pulsa una tecla. Esc lo deja sin atajo.",
        },
        ["Settings_PressKey"] = new[] { "Pressione uma tecla...", "Press a key...", "Pulsa una tecla..." },
        ["Settings_StreamPrefs"] = new[] { "Preferências de transmissão", "Stream preferences", "Preferencias de transmisión" },
        ["Settings_DefaultResolution"] = new[] { "Resolução padrão", "Default resolution", "Resolución predeterminada" },
        ["Settings_DefaultFps"] = new[] { "FPS padrão", "Default FPS", "FPS predeterminados" },
        ["Settings_StreamHint"] = new[]
        {
            "Já vem selecionado ao abrir o app. Dá para mudar na lateral antes de cada transmissão.",
            "Selected when the app opens. You can change it on the side before each stream.",
            "Viene seleccionado al abrir la app. Puedes cambiarlo en el lateral antes de cada transmisión.",
        },
        ["Settings_AudioNotifications"] = new[] { "Áudio & Notificações", "Audio & Notifications", "Audio y notificaciones" },
        ["Settings_AudioOutput"] = new[] { "Saída do áudio das transmissões", "Stream audio output", "Salida de audio de las transmisiones" },
        ["Settings_WindowsDefault"] = new[] { "Padrão do Windows", "Windows default", "Predeterminado de Windows" },
        ["Settings_WindowsDefaultNamed"] = new[] { "Padrão do Windows ({0})", "Windows default ({0})", "Predeterminado de Windows ({0})" },
        ["Settings_AudioOutputHint"] = new[]
        {
            "Por onde sai o som das transmissões que você assiste. O padrão do Windows acompanha o sistema se ele mudar.",
            "Where the sound of the streams you watch comes out. Windows default follows the system if it changes.",
            "Por dónde sale el sonido de las transmisiones que ves. El predeterminado de Windows sigue al sistema si cambia.",
        },
        ["Settings_AudioDeviceMissing"] = new[]
        {
            "O dispositivo escolhido não está conectado. Enquanto isso, o som sai pelo padrão do Windows.",
            "The chosen device is not connected. Meanwhile, the sound comes out of the Windows default.",
            "El dispositivo elegido no está conectado. Mientras tanto, el sonido sale por el predeterminado de Windows.",
        },
        ["Settings_AudioDevicesError"] = new[]
        {
            "Não foi possível listar os dispositivos de áudio. O som sai pelo padrão do Windows.",
            "Could not list the audio devices. The sound comes out of the Windows default.",
            "No se pudieron listar los dispositivos de audio. El sonido sale por el predeterminado de Windows.",
        },
        ["Settings_NotificationSounds"] = new[] { "Sons de notificação", "Notification sounds", "Sonidos de notificación" },
        ["Settings_SoundJoinLeave"] = new[] { "Quando um usuário entra ou sai", "When a user joins or leaves", "Cuando un usuario entra o sale" },
        ["Settings_SoundStream"] = new[] { "Quando a transmissão começa", "When the stream starts", "Cuando empieza la transmisión" },
        ["Settings_ExcludedApps"] = new[] { "Apps que não transmitem som", "Apps excluded from stream audio", "Apps que no transmiten sonido" },
        ["Settings_ExcludedAppsHint"] = new[]
        {
            "Ao transmitir um monitor inteiro, o som dos apps ligados aqui fica de fora (ideal para chamadas). Ao transmitir uma janela, só o som dela vai.",
            "When streaming an entire monitor, the sound of the apps turned on here is left out (ideal for calls). When streaming a window, only its sound goes.",
            "Al transmitir un monitor completo, el sonido de las apps activadas aquí queda fuera (ideal para llamadas). Al transmitir una ventana, solo va su sonido.",
        },
        ["Settings_AddAudioApp"] = new[] { "Adicionar app", "Add app", "Añadir app" },
        ["Settings_BrowseExe"] = new[] { "Selecionar diretório", "Select directory", "Seleccionar directorio" },
        ["Settings_AudioAppsTitle"] = new[] { "Apps com som abertos agora", "Apps with sound open now", "Apps con sonido abiertas ahora" },
        ["Settings_AudioAppsLoading"] = new[] { "Procurando apps...", "Searching for apps...", "Buscando apps..." },
        ["Settings_AudioAppsEmpty"] = new[]
        {
            "Nenhum app com som aberto agora. Abra o app (ou toque algo nele) e tente de novo, ou use Selecionar diretório.",
            "No apps with sound open right now. Open the app (or play something in it) and try again, or use Select directory.",
            "No hay apps con sonido abiertas ahora. Abre la app (o reproduce algo en ella) e inténtalo de nuevo, o usa Seleccionar directorio.",
        },
        ["Settings_AudioAppsError"] = new[] { "Não foi possível listar os apps: {0}", "Could not list the apps: {0}", "No se pudieron listar las apps: {0}" },
        ["Settings_AppPlayingNow"] = new[] { "tocando agora", "playing now", "sonando ahora" },
        ["Settings_AppInList"] = new[] { "já está na lista", "already in the list", "ya está en la lista" },
        ["Settings_RemoveApp"] = new[] { "Remover da lista", "Remove from the list", "Quitar de la lista" },
        ["Settings_ExeFileType"] = new[] { "Programas", "Programs", "Programas" },
        ["Settings_ExePickerTitle"] = new[] { "Escolha o programa", "Choose the program", "Elige el programa" },
        ["Settings_Connection"] = new[] { "Conexão", "Connection", "Conexión" },
        ["Settings_Port"] = new[] { "Porta da sala (UDP)", "Room port (UDP)", "Puerto de la sala (UDP)" },
        ["Settings_PortDefault"] = new[] { "Padrão", "Default", "Predeterminado" },
        ["Settings_PortHint"] = new[]
        {
            "Usa esta porta e as 9 seguintes ({0}). Vale ao abrir a próxima sala ou transmissão. Fora da porta padrão, quem entra pelo IP digita ip:porta.",
            "Uses this port and the next 9 ({0}). Applies to the next room or stream you open. With a non-default port, people joining by IP type ip:port.",
            "Usa este puerto y los 9 siguientes ({0}). Se aplica a la próxima sala o transmisión. Con un puerto no predeterminado, quien entra por IP escribe ip:puerto.",
        },
        ["Settings_PortInvalid"] = new[]
        {
            "Porta inválida. Use de 1024 a 65526, sem incluir a 47801 (descoberta de salas).",
            "Invalid port. Use 1024 to 65526, without including 47801 (room discovery).",
            "Puerto no válido. Usa de 1024 a 65526, sin incluir el 47801 (descubrimiento de salas).",
        },
        ["Settings_Firewall"] = new[] { "Liberar no Firewall do Windows", "Allow in Windows Firewall", "Permitir en el Firewall de Windows" },
        ["Settings_FirewallHint"] = new[]
        {
            "Cria uma regra que libera conexões de entrada só para o LANShare (redes privadas e públicas). O Windows pede confirmação de administrador.",
            "Creates a rule that allows incoming connections only for LANShare (private and public networks). Windows asks for administrator confirmation.",
            "Crea una regla que permite conexiones entrantes solo para LANShare (redes privadas y públicas). Windows pide confirmación de administrador.",
        },
        ["Settings_FirewallOk"] = new[] { "Regra do LANShare ativa no Firewall.", "LANShare rule active in the firewall.", "Regla de LANShare activa en el firewall." },
        ["Settings_FirewallMissing"] = new[] { "Ainda não há regra do LANShare no Firewall.", "There is no LANShare rule in the firewall yet.", "Todavía no hay una regla de LANShare en el firewall." },
        ["Settings_FirewallFailed"] = new[] { "Não foi possível criar a regra.", "Could not create the rule.", "No se pudo crear la regla." },
        ["Settings_FirewallCancelled"] = new[] { "Cancelado (o Windows não deu permissão).", "Cancelled (Windows did not grant permission).", "Cancelado (Windows no dio permiso)." },
        ["Host_Ipv6Header"] = new[] { "Conexão direta (IPv6, sem VPN)", "Direct connection (IPv6, no VPN)", "Conexión directa (IPv6, sin VPN)" },
        ["Host_Ipv6Copy"] = new[] { "Copiar IP", "Copy IP", "Copiar IP" },
        ["Create_Title"] = new[] { "Criar sala", "Create room", "Crear sala" },
        ["Create_Subtitle"] = new[] { "Nova sala", "New room", "Nueva sala" },
        ["Room_Leave"] = new[] { "Sair da sala", "Leave the room", "Salir de la sala" },
        ["Room_CloseRoom"] = new[] { "Fechar a sala", "Close the room", "Cerrar la sala" },
        ["Host_ModeLan"] = new[] { "Conexão via LAN", "LAN connection", "Conexión por LAN" },
        ["Host_ModeIpv6"] = new[] { "Conexão IPv6", "IPv6 connection", "Conexión IPv6" },
        ["Host_NoIpv6"] = new[]
        {
            "Este PC não tem IPv6 público: a sala abriu, mas ninguém de fora da rede consegue entrar por IPv6. Use a conexão via LAN (rede local ou VPN).",
            "This PC has no public IPv6: the room is open, but nobody outside the network can join over IPv6. Use the LAN connection (local network or VPN).",
            "Este PC no tiene IPv6 público: la sala se abrió, pero nadie fuera de la red puede entrar por IPv6. Usa la conexión por LAN (red local o VPN).",
        },
        ["Host_InternetWarning"] = new[]
        {
            "⚠ Esta sala pode ser acessada pela internet (se o roteador liberar as portas). Compartilhe o endereço só com pessoas de confiança.",
            "⚠ This room can be reached from the internet (if the router allows the ports). Share the address only with people you trust.",
            "⚠ Esta sala puede ser accesible desde internet (si el router permite los puertos). Comparte la dirección solo con personas de confianza.",
        },
        ["Host_InternetWarningNoPassword"] = new[]
        {
            "⚠ Sala sem senha e possivelmente acessível pela internet: quem tiver o seu IPv6 pode entrar. Feche a sala e defina uma senha.",
            "⚠ Room without a password and possibly reachable from the internet: anyone with your IPv6 can join. Close the room and set a password.",
            "⚠ Sala sin contraseña y posiblemente accesible desde internet: quien tenga tu IPv6 puede entrar. Cierra la sala y pon una contraseña.",
        },
        ["Host_Ipv6Copied"] = new[] { "Copiado!", "Copied!", "¡Copiado!" },
        ["Host_Ipv6Hint"] = new[]
        {
            "Copia o seu endereço IPv6 (ele não aparece na tela). Para quem está fora da sua rede: a pessoa cola este endereço no campo de IP. O seu roteador precisa liberar as portas UDP {0} para este PC.",
            "Copies your IPv6 address (it is not shown on screen). For people outside your network: they paste this address into the IP field. Your router must allow UDP ports {0} for this PC.",
            "Copia tu dirección IPv6 (no se muestra en pantalla). Para quien está fuera de tu red: pega esta dirección en el campo de IP. Tu router debe permitir los puertos UDP {0} para este PC.",
        },
        ["Settings_Updates"] = new[] { "Atualizações", "Updates", "Actualizaciones" },
        ["Settings_AutoUpdate"] = new[] { "Verificar atualizações automaticamente", "Check for updates automatically", "Buscar actualizaciones automáticamente" },
        ["Settings_AutoUpdateHint"] = new[]
        {
            "Procura ao abrir o app. Desligado, só procura quando você clicar em Verificar agora.",
            "Checks when the app opens. When off, it only checks when you click Check now.",
            "Busca al abrir la app. Desactivado, solo busca cuando hagas clic en Buscar ahora.",
        },
        ["Settings_CheckNow"] = new[] { "Verificar agora", "Check now", "Buscar ahora" },
        ["Settings_Language"] = new[] { "Idioma", "Language", "Idioma" },
        ["Settings_LanguageHint"] = new[]
        {
            "O novo idioma é aplicado depois de reiniciar o LANShare.",
            "The new language is applied after restarting LANShare.",
            "El nuevo idioma se aplica después de reiniciar LANShare.",
        },
        ["Settings_RestartPending"] = new[]
        {
            "Reinicie o LANShare para aplicar o novo idioma.",
            "Restart LANShare to apply the new language.",
            "Reinicia LANShare para aplicar el nuevo idioma.",
        },
        ["Settings_RestartNow"] = new[] { "Reiniciar agora", "Restart now", "Reiniciar ahora" },
        ["Settings_RestartBlocked"] = new[]
        {
            "Feche a sala ou desconecte antes de reiniciar.",
            "Close the room or disconnect before restarting.",
            "Cierra la sala o desconéctate antes de reiniciar.",
        },
        ["Settings_RestartFailed"] = new[] { "Não foi possível reiniciar: {0}", "Could not restart: {0}", "No se pudo reiniciar: {0}" },
        ["Key_None"] = new[] { "Nenhuma", "None", "Ninguna" },
        ["Key_Space"] = new[] { "Espaço", "Space", "Espacio" },

        // ── Atualizações ──
        ["Update_AvailableTitle"] = new[] { "Nova versão disponível", "New version available", "Nueva versión disponible" },
        ["Update_Later"] = new[] { "Depois", "Later", "Después" },
        ["Update_Now"] = new[] { "Atualizar", "Update", "Actualizar" },
        ["Update_Install"] = new[] { "Instalar", "Install", "Instalar" },
        ["Update_Notes"] = new[] { "Ver novidades", "See what's new", "Ver novedades" },
        ["Update_Updated"] = new[] { "LANShare atualizado para {0}.", "LANShare updated to {0}.", "LANShare actualizado a {0}." },
        ["Update_NewVersionNotify"] = new[] { "Nova versão disponível: {0}.", "New version available: {0}.", "Nueva versión disponible: {0}." },
        ["Update_Checking"] = new[] { "Verificando...", "Checking...", "Buscando..." },
        ["Update_AlreadyChecking"] = new[]
        {
            "Já existe uma verificação em andamento. Tente de novo em instantes.",
            "A check is already in progress. Try again in a moment.",
            "Ya hay una búsqueda en curso. Inténtalo de nuevo en un momento.",
        },
        ["Update_AvailableSeeSidebar"] = new[]
        {
            "Nova versão disponível: {0}. Veja o aviso na lateral.",
            "New version available: {0}. See the notice on the side.",
            "Nueva versión disponible: {0}. Mira el aviso en el lateral.",
        },
        ["Update_UpToDate"] = new[] { "Você está na versão mais recente ({0}).", "You are on the latest version ({0}).", "Tienes la versión más reciente ({0})." },
        ["Update_CheckFailed"] = new[] { "Não foi possível verificar: {0}", "Could not check: {0}", "No se pudo buscar: {0}" },
        ["Update_ReadyTitle"] = new[] { "Pronto para instalar", "Ready to install", "Lista para instalar" },
        ["Update_ReadyText"] = new[] { "{0} já foi baixada. O LANShare vai reiniciar.", "{0} has been downloaded. LANShare will restart.", "{0} ya se descargó. LANShare se reiniciará." },
        ["Update_AvailableText"] = new[] { "{0} está disponível. Você usa {1}.", "{0} is available. You are using {1}.", "{0} está disponible. Usas {1}." },
        ["Update_Blocked"] = new[] { "Feche a sala ou desconecte para atualizar.", "Close the room or disconnect to update.", "Cierra la sala o desconéctate para actualizar." },
        ["Update_OnlyPublished"] = new[]
        {
            "A instalação automática só funciona no LANShare.exe publicado. Abrindo a página da versão.",
            "Automatic install only works with the published LANShare.exe. Opening the release page.",
            "La instalación automática solo funciona con el LANShare.exe publicado. Abriendo la página de la versión.",
        },
        ["Update_Downloading"] = new[] { "Baixando {0}...", "Downloading {0}...", "Descargando {0}..." },
        ["Update_StartingDownload"] = new[] { "Iniciando o download...", "Starting the download...", "Iniciando la descarga..." },
        ["Update_ProgressOf"] = new[] { "{0} de {1} ({2}%)", "{0} of {1} ({2}%)", "{0} de {1} ({2}%)" },
        ["Update_Downloaded"] = new[] { "{0} baixados", "{0} downloaded", "{0} descargados" },
        ["Update_DownloadFailed"] = new[] { "Falha no download: {0}", "Download failed: {0}", "Fallo en la descarga: {0}" },
        ["Update_Installing"] = new[] { "Instalando...", "Installing...", "Instalando..." },
        ["Update_WillRestart"] = new[] { "O LANShare vai reiniciar.", "LANShare will restart.", "LANShare se reiniciará." },
        ["Update_InstallFailed"] = new[] { "Falha ao instalar: {0}", "Install failed: {0}", "Fallo al instalar: {0}" },

        ["UpdateErr_NoStable"] = new[] { "Nenhuma versão estável publicada no GitHub ainda.", "No stable version published on GitHub yet.", "Todavía no hay ninguna versión estable publicada en GitHub." },
        ["UpdateErr_RateLimit"] = new[] { "Limite de consultas ao GitHub atingido. Tente mais tarde.", "GitHub request limit reached. Try again later.", "Se alcanzó el límite de consultas a GitHub. Inténtalo más tarde." },
        ["UpdateErr_HttpStatus"] = new[] { "O GitHub respondeu com erro {0}.", "GitHub replied with error {0}.", "GitHub respondió con el error {0}." },
        ["UpdateErr_BadTag"] = new[] { "A última versão do GitHub tem uma tag inválida.", "The latest GitHub release has an invalid tag.", "La última versión de GitHub tiene una etiqueta no válida." },
        ["UpdateErr_Timeout"] = new[] { "O GitHub demorou demais para responder.", "GitHub took too long to respond.", "GitHub tardó demasiado en responder." },
        ["UpdateErr_NoConnection"] = new[] { "Sem conexão com o GitHub.", "No connection to GitHub.", "Sin conexión con GitHub." },
        ["UpdateErr_BadResponse"] = new[] { "Resposta inválida do GitHub.", "Invalid response from GitHub.", "Respuesta no válida de GitHub." },
        ["UpdateErr_NoAsset"] = new[] { "Esta versão não tem o LANShare.exe para baixar.", "This version has no LANShare.exe to download.", "Esta versión no tiene el LANShare.exe para descargar." },
        ["UpdateErr_ExeNotFound"] = new[] { "Não foi possível localizar o LANShare.exe.", "Could not find LANShare.exe.", "No se pudo encontrar LANShare.exe." },
        ["UpdateErr_NoPermissionReplace"] = new[] { "Sem permissão para substituir o LANShare.exe nesta pasta.", "No permission to replace LANShare.exe in this folder.", "Sin permiso para reemplazar LANShare.exe en esta carpeta." },
        ["UpdateErr_ReplaceFailed"] = new[] { "Não foi possível substituir o LANShare.exe: {0}", "Could not replace LANShare.exe: {0}", "No se pudo reemplazar LANShare.exe: {0}" },
        ["UpdateErr_NotStarted"] = new[]
        {
            "A versão nova foi instalada, mas não abriu sozinha. Abra o LANShare de novo.",
            "The new version was installed but did not start on its own. Open LANShare again.",
            "La nueva versión se instaló, pero no se abrió sola. Abre LANShare de nuevo.",
        },
        ["UpdateErr_Incomplete"] = new[] { "O arquivo baixado está incompleto.", "The downloaded file is incomplete.", "El archivo descargado está incompleto." },
        ["UpdateErr_HashMismatch"] = new[] { "O arquivo baixado está corrompido (hash diferente).", "The downloaded file is corrupted (hash mismatch).", "El archivo descargado está dañado (hash distinto)." },
        ["UpdateErr_NotExe"] = new[] { "O arquivo baixado não é um programa válido.", "The downloaded file is not a valid program.", "El archivo descargado no es un programa válido." },
        ["UpdateErr_DownloadTimeout"] = new[] { "O download demorou demais.", "The download took too long.", "La descarga tardó demasiado." },
        ["UpdateErr_NoPermissionWrite"] = new[] { "Sem permissão para gravar na pasta do LANShare.", "No permission to write to the LANShare folder.", "Sin permiso para escribir en la carpeta de LANShare." },
        ["UpdateErr_SaveFailed"] = new[] { "Erro ao salvar o arquivo: {0}", "Error saving the file: {0}", "Error al guardar el archivo: {0}" },
    };
}

/// Texto traduzido dentro do XAML: Text="{l:Tr Settings_Title}".
/// Lido uma vez ao montar a tela (por isso trocar o idioma pede reinício).
public sealed class TrExtension : MarkupExtension
{
    public TrExtension() { }

    public TrExtension(string key) => Key = key;

    public string Key { get; set; } = "";

    public override object ProvideValue(IServiceProvider serviceProvider) => Loc.T(Key);
}

