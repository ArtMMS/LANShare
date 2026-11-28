using System.Runtime.InteropServices;
using System.Text.Json;

namespace LANShare.App;

/// Funções exportadas pela biblioteca do Rust (crates/lanshare-ffi → lanshare_ffi.dll).
internal static class NativeMethods
{
    private const string Library = "lanshare_ffi";

    [DllImport(Library, EntryPoint = "lanshare_version", CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_version();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern void lanshare_free_string(IntPtr text);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern int lanshare_set_language(IntPtr code);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern int lanshare_set_room_port(uint port);

    // ── Configurações ──

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_settings_get_username();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_settings_set_username(IntPtr name);

    // ── Host ──

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_host_start(IntPtr configJson);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_host_poll_event();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_host_users();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_host_kick(ulong id);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_host_set_avatar(IntPtr pngBase64);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern void lanshare_host_stop();

    // ── Monitores e janelas (não precisam de sala: Host e Client usam) ──

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_host_monitors();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern int lanshare_host_monitor_thumbnail(
        uint index, byte[] buffer, UIntPtr capacity,
        out uint width, out uint height, out uint sourceWidth, out uint sourceHeight);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_host_windows();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern int lanshare_host_window_thumbnail(
        ulong id, byte[] buffer, UIntPtr capacity,
        out uint width, out uint height, out uint sourceWidth, out uint sourceHeight);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern int lanshare_host_window_icon(ulong id, byte[] buffer, UIntPtr capacity);

    // ── Client ──

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_client_start();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_client_scan();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_client_connect(IntPtr address);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_client_connect_resume(IntPtr address, IntPtr token);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_client_connect_invite(IntPtr addressesJson);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_host_transfer(ulong id);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_client_submit_password(IntPtr password);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_client_set_avatar(IntPtr pngBase64);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern int lanshare_client_disconnect();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_client_poll_event();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern void lanshare_client_stop();

    // ── Transmitir (modo ativo: Host ou Client) ──

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_stream_start(uint height, uint fps, int monitor);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_stream_start_window(uint height, uint fps, ulong id);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_stream_switch_monitor(int monitor);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_stream_switch_window(ulong id);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_stream_set_audio(int enabled);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern int lanshare_stream_stop();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern int lanshare_stream_is_active();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern int lanshare_stream_preview(byte[] buffer, UIntPtr capacity, out uint width, out uint height);

    // ── Câmera (modo ativo: Host ou Client) ──

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_camera_devices();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_camera_start(IntPtr deviceId, uint height, uint fps);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern int lanshare_camera_stop();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern int lanshare_camera_is_active();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern int lanshare_camera_preview(byte[] buffer, UIntPtr capacity, out uint width, out uint height);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_camera_modes(IntPtr deviceId);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_camera_test_start(IntPtr deviceId, uint height, uint fps);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern int lanshare_camera_test_frame(byte[] buffer, UIntPtr capacity, out uint width, out uint height);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern void lanshare_camera_test_stop();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern int lanshare_camera_frame(ulong userId, byte[] buffer, UIntPtr capacity, out uint width, out uint height);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_watch_kind(ulong userId, int kind);

    // ── Assistir (modo ativo: Host ou Client) ──

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_watch(ulong userId);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern void lanshare_watch_stop();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern long lanshare_watch_current();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern int lanshare_watch_frame(byte[] buffer, UIntPtr capacity, out uint width, out uint height);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_set_audio_output(IntPtr deviceId);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_set_volume(uint percent, int muted);

    // ── Áudio ──

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_audio_output_devices();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_audio_apps();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_set_audio_exclusions(IntPtr exesJson);

    // ── Efeitos sonoros ──

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_host_play_sfx(IntPtr name, float[] pcm, UIntPtr len);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern long lanshare_host_take_sfx(ulong sfxId, float[] buffer, UIntPtr capacity);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr lanshare_client_play_sfx(IntPtr name, float[] pcm, UIntPtr len);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern long lanshare_client_take_sfx(ulong sfxId, float[] buffer, UIntPtr capacity);

    /// Versão do motor Rust. O texto vem de memória estática do Rust, então não se libera.
    public static string GetVersion() =>
        Marshal.PtrToStringUTF8(lanshare_version()) ?? "?";

    /// Idioma das mensagens do motor ("pt", "en" ou "es"). False se o Rust não aceitou o código.
    public static bool SetLanguage(string code)
    {
        var ptr = Marshal.StringToCoTaskMemUTF8(code);
        try { return lanshare_set_language(ptr) != 0; }
        finally { Marshal.FreeCoTaskMem(ptr); }
    }

    /// Porta da sala deste PC (as transmissões usam as 9 seguintes). false = porta inválida
    /// (o motor continua com a anterior).
    public static bool SetRoomPort(int port) =>
        port is > 0 and <= 65535 && lanshare_set_room_port((uint)port) != 0;

    /// Lê um texto alocado pelo Rust e o libera. Null se o ponteiro for nulo.
    private static string? TakeString(IntPtr ptr)
    {
        if (ptr == IntPtr.Zero) return null;
        try { return Marshal.PtrToStringUTF8(ptr); }
        finally { lanshare_free_string(ptr); }
    }

    /// Interpreta {"ok":true} / {"ok":false,"error":".."}.
    private static (bool Ok, string? Error) ParseReply(IntPtr ptr)
    {
        var json = TakeString(ptr) ?? "{}";
        using var doc = JsonDocument.Parse(json);
        var ok = doc.RootElement.TryGetProperty("ok", out var o) && o.GetBoolean();
        var error = doc.RootElement.TryGetProperty("error", out var e) ? e.GetString() : null;
        return (ok, error);
    }

    /// Passa um texto (UTF-8) ao Rust, chama a função e interpreta a resposta.
    private static (bool Ok, string? Error) CallWithString(string text, Func<IntPtr, IntPtr> call)
    {
        var ptr = Marshal.StringToCoTaskMemUTF8(text);
        try { return ParseReply(call(ptr)); }
        finally { Marshal.FreeCoTaskMem(ptr); }
    }

    /// Copia uma imagem do Rust (prévia ou transmissão assistida) e lê o tamanho dela.
    private static bool ReadFrame(
        Func<byte[], UIntPtr, (int Result, uint Width, uint Height)> read,
        byte[] buffer, out int width, out int height)
    {
        var (result, w, h) = read(buffer, (UIntPtr)buffer.Length);
        width = (int)w;
        height = (int)h;
        return result != 0;
    }

    // ───────────── Configurações ─────────────

    /// Nome de usuário salvo, ou null na primeira abertura.
    public static string? GetUsername()
    {
        var json = TakeString(lanshare_settings_get_username());
        if (json is null) return null;

        using var doc = JsonDocument.Parse(json);
        return doc.RootElement.TryGetProperty("username", out var u) && u.ValueKind == JsonValueKind.String
            ? u.GetString()
            : null;
    }

    /// Salva o nome. Em caso de sucesso devolve o nome já limpo pelo Rust.
    public static (bool Ok, string? Username, string? Error) SetUsername(string? name)
    {
        var ptr = Marshal.StringToCoTaskMemUTF8(name ?? "");
        try
        {
            var json = TakeString(lanshare_settings_set_username(ptr)) ?? "{}";
            using var doc = JsonDocument.Parse(json);
            var root = doc.RootElement;
            var ok = root.TryGetProperty("ok", out var o) && o.GetBoolean();
            var username = root.TryGetProperty("username", out var u) ? u.GetString() : null;
            var error = root.TryGetProperty("error", out var e) ? e.GetString() : null;
            return (ok, username, error);
        }
        finally { Marshal.FreeCoTaskMem(ptr); }
    }

    // ───────────── Host ─────────────

    /// `ipv6`: true = conexão IPv6 (direto pela internet); false = via LAN (só IPv4: rede local e VPN).
    public static (bool Ok, string? Error) HostStart(string? password, int? maxClients, string? roomName, bool ipv6)
    {
        var json = JsonSerializer.Serialize(new Dictionary<string, object?>
        {
            ["password"] = string.IsNullOrEmpty(password) ? null : password,
            ["max_clients"] = maxClients,
            ["room_name"] = string.IsNullOrWhiteSpace(roomName) ? null : roomName,
            ["ipv6"] = ipv6,
        });
        return CallWithString(json, lanshare_host_start);
    }

    /// Próximo evento do Host (JSON) ou null se não há nenhum.
    /// Inclui os eventos da transmissão que o Host assiste (watch_started, video_stats...).
    public static JsonDocument? HostPollEvent()
    {
        var json = TakeString(lanshare_host_poll_event());
        return json is null ? null : JsonDocument.Parse(json);
    }

    public static JsonDocument HostUsers() =>
        JsonDocument.Parse(TakeString(lanshare_host_users()) ?? "[]");

    public static (bool Ok, string? Error) HostKick(ulong id) => ParseReply(lanshare_host_kick(id));

    /// Avatar do Host (PNG em base64; null = sem avatar), enviado a todos na sala.
    public static (bool Ok, string? Error) HostSetAvatar(string? pngBase64) =>
        CallWithString(pngBase64 ?? "", lanshare_host_set_avatar);

    public static void HostStop() => lanshare_host_stop();

    // ───────────── Monitores e janelas ─────────────

    /// Tamanho máximo da miniatura de monitor/janela (igual ao THUMB_MAX do monitors.rs).
    public const int ThumbnailMaxWidth = 400;
    public const int ThumbnailMaxHeight = 240;
    public const int ThumbnailBufferSize = ThumbnailMaxWidth * ThumbnailMaxHeight * 4;

    /// Lado do ícone de janela (igual ao ICON_SIZE do app_windows.rs).
    public const int WindowIconSize = 32;
    public const int WindowIconBufferSize = WindowIconSize * WindowIconSize * 4;

    /// Monitores do computador (principal primeiro): index, name, model, width, height, primary.
    /// Não precisa da sala aberta (o Client também usa).
    public static JsonDocument HostMonitors() =>
        JsonDocument.Parse(TakeString(lanshare_host_monitors()) ?? "[]");

    /// Tira uma foto reduzida do monitor. Demora uma fração de segundo: chame fora da thread da interface.
    public static bool HostMonitorThumbnail(
        int index, byte[] buffer, out int width, out int height, out int sourceWidth, out int sourceHeight)
    {
        var ok = lanshare_host_monitor_thumbnail(
            (uint)index, buffer, (UIntPtr)buffer.Length,
            out var w, out var h, out var sw, out var sh) != 0;
        width = (int)w;
        height = (int)h;
        sourceWidth = (int)sw;
        sourceHeight = (int)sh;
        return ok;
    }

    /// Janelas que dá para transmitir (a mais recente primeiro): id, title, minimized.
    /// Não precisa da sala aberta (o Client também usa).
    public static JsonDocument HostWindows() =>
        JsonDocument.Parse(TakeString(lanshare_host_windows()) ?? "[]");

    /// Tira uma foto reduzida da janela. Demora uma fração de segundo: chame fora da thread da interface.
    public static bool HostWindowThumbnail(
        ulong id, byte[] buffer, out int width, out int height, out int sourceWidth, out int sourceHeight)
    {
        var ok = lanshare_host_window_thumbnail(
            id, buffer, (UIntPtr)buffer.Length,
            out var w, out var h, out var sw, out var sh) != 0;
        width = (int)w;
        height = (int)h;
        sourceWidth = (int)sw;
        sourceHeight = (int)sh;
        return ok;
    }

    /// Ícone da janela (32x32 BGRA, alfa pré-multiplicado). False se a janela não tem ícone.
    public static bool HostWindowIcon(ulong id, byte[] buffer) =>
        lanshare_host_window_icon(id, buffer, (UIntPtr)buffer.Length) != 0;

    // ───────────── Client ─────────────

    public static (bool Ok, string? Error) ClientStart() => ParseReply(lanshare_client_start());

    public static (bool Ok, string? Error) ClientScan() => ParseReply(lanshare_client_scan());

    public static (bool Ok, string? Error) ClientConnect(string address) =>
        CallWithString(address, lanshare_client_connect);

    /// Entra na sala de um novo Host com o ingresso de volta (sem senha; tenta por alguns segundos).
    public static (bool Ok, string? Error) ClientConnectResume(string address, string token)
    {
        var addressPtr = Marshal.StringToCoTaskMemUTF8(address);
        var tokenPtr = Marshal.StringToCoTaskMemUTF8(token);
        try { return ParseReply(lanshare_client_connect_resume(addressPtr, tokenPtr)); }
        finally
        {
            Marshal.FreeCoTaskMem(addressPtr);
            Marshal.FreeCoTaskMem(tokenPtr);
        }
    }

    /// Entra numa sala por convite: todos os endereços do Host (o motor tenta o da mesma rede primeiro).
    public static (bool Ok, string? Error) ClientConnectInvite(IEnumerable<string> addresses) =>
        CallWithString(JsonSerializer.Serialize(addresses), lanshare_client_connect_invite);

    /// Abre a sala com a configuração já em JSON (a que veio no evento "become_host").
    public static (bool Ok, string? Error) HostStartJson(string configJson) =>
        CallWithString(configJson, lanshare_host_start);

    /// Passa a sala para `id`. Devolve onde fica a sala nova e o ingresso para voltar a ela.
    public static (bool Ok, string? Error, string? Address, string? Token) HostTransfer(ulong id)
    {
        using var doc = JsonDocument.Parse(TakeString(lanshare_host_transfer(id)) ?? "{}");
        var root = doc.RootElement;
        if (root.TryGetProperty("ok", out var ok) && ok.ValueKind == JsonValueKind.True)
            return (true, null, root.GetProperty("address").GetString(), root.GetProperty("token").GetString());
        return (false, root.TryGetProperty("error", out var e) ? e.GetString() : null, null, null);
    }

    public static (bool Ok, string? Error) ClientSubmitPassword(string password) =>
        CallWithString(password, lanshare_client_submit_password);

    /// O meu avatar (PNG em base64; null = sem avatar), enviado ao Host ao entrar numa sala.
    public static (bool Ok, string? Error) ClientSetAvatar(string? pngBase64) =>
        CallWithString(pngBase64 ?? "", lanshare_client_set_avatar);

    public static bool ClientDisconnect() => lanshare_client_disconnect() != 0;

    /// Próximo evento do Client (JSON) ou null se não há nenhum.
    public static JsonDocument? ClientPollEvent()
    {
        var json = TakeString(lanshare_client_poll_event());
        return json is null ? null : JsonDocument.Parse(json);
    }

    public static void ClientStop() => lanshare_client_stop();

    // ───────────── Transmitir (modo ativo: Host ou Client) ─────────────

    /// Tamanho máximo da imagem (2560x1440, 4 bytes por pixel BGRA).
    public const int PreviewMaxWidth = 2560;
    public const int PreviewMaxHeight = 1440;
    public const int PreviewBufferSize = PreviewMaxWidth * PreviewMaxHeight * 4;

    /// Começa a transmitir um monitor (o "index" da lista; negativo = principal) e avisa a sala.
    /// Para de assistir o que estava vendo.
    public static (bool Ok, string? Error) StreamStartMonitor(uint height, uint fps, int monitor) =>
        ParseReply(lanshare_stream_start(height, fps, monitor));

    /// Começa a transmitir uma janela (o "id" da lista de janelas) e avisa a sala.
    public static (bool Ok, string? Error) StreamStartWindow(uint height, uint fps, ulong id) =>
        ParseReply(lanshare_stream_start_window(height, fps, id));

    /// Troca a transmissão em andamento para outro monitor, sem parar.
    public static (bool Ok, string? Error) StreamSwitchMonitor(int monitor) =>
        ParseReply(lanshare_stream_switch_monitor(monitor));

    /// Troca a transmissão em andamento para uma janela, sem parar.
    public static (bool Ok, string? Error) StreamSwitchWindow(ulong id) =>
        ParseReply(lanshare_stream_switch_window(id));

    /// Liga ou desliga o som da minha transmissão (botão 🔊 do seletor).
    /// Vale para a próxima transmissão e, se já estiver transmitindo, muda na hora.
    public static (bool Ok, string? Error) StreamSetAudio(bool enabled) =>
        ParseReply(lanshare_stream_set_audio(enabled ? 1 : 0));

    /// Para a minha transmissão. False se não estava transmitindo.
    public static bool StreamStop() => lanshare_stream_stop() != 0;

    /// Estou transmitindo?
    public static bool StreamIsActive() => lanshare_stream_is_active() != 0;

    /// Copia a prévia da minha transmissão para `buffer`. False se não há prévia nova.
    public static bool StreamPreview(byte[] buffer, out int width, out int height) =>
        ReadFrame((b, c) => (lanshare_stream_preview(b, c, out var w, out var h), w, h), buffer, out width, out height);

    // ───────────── Câmera (modo ativo: Host ou Client) ─────────────

    /// Liga a minha câmera e avisa a sala. `deviceId` null = a primeira câmera do PC;
    /// `height` até 2160 e `fps` até 60 (a câmera usa o mais perto que tiver). Leva até ~1 s.
    public static (bool Ok, string? Error) CameraStart(string? deviceId, uint height, uint fps) =>
        CallWithString(deviceId ?? "", ptr => lanshare_camera_start(ptr, height, fps));

    /// Desliga a minha câmera. False se ela já estava desligada.
    public static bool CameraStop() => lanshare_camera_stop() != 0;

    /// A minha câmera está ligada?
    public static bool CameraIsActive() => lanshare_camera_is_active() != 0;

    /// Copia a prévia da minha câmera (até 720p) para `buffer`. False se não há imagem nova.
    public static bool CameraPreview(byte[] buffer, out int width, out int height) =>
        ReadFrame((b, c) => (lanshare_camera_preview(b, c, out var w, out var h), w, h), buffer, out width, out height);

    /// Copia a imagem mais recente (720p) da câmera de alguém da sala. False se não há imagem nova.
    public static bool CameraFrame(ulong userId, byte[] buffer, out int width, out int height) =>
        ReadFrame((b, c) => (lanshare_camera_frame(userId, b, c, out var w, out var h), w, h), buffer, out width, out height);

    /// As câmeras do PC. Chame fora da thread da interface.
    public static (List<CameraDeviceInfo> Cameras, string? Error) CameraDevices()
    {
        using var doc = JsonDocument.Parse(TakeString(lanshare_camera_devices()) ?? "{}");
        var root = doc.RootElement;
        var cameras = new List<CameraDeviceInfo>();

        if (!(root.TryGetProperty("ok", out var ok) && ok.GetBoolean()))
            return (cameras, root.TryGetProperty("error", out var e) ? e.GetString() ?? "?" : "?");

        if (root.TryGetProperty("cameras", out var list) && list.ValueKind == JsonValueKind.Array)
        {
            foreach (var c in list.EnumerateArray())
            {
                var id = c.GetProperty("id").GetString();
                if (string.IsNullOrEmpty(id)) continue;
                cameras.Add(new CameraDeviceInfo(id, c.GetProperty("name").GetString() ?? id));
            }
        }
        return (cameras, null);
    }

    /// Os formatos que a câmera entrega (`deviceId` null = a primeira). Abre a câmera por um
    /// instante: chame fora da thread da interface.
    public static (List<CameraModeInfo> Modes, string? Error) CameraModes(string? deviceId)
    {
        var ptr = Marshal.StringToCoTaskMemUTF8(deviceId ?? "");
        string json;
        try { json = TakeString(lanshare_camera_modes(ptr)) ?? "{}"; }
        finally { Marshal.FreeCoTaskMem(ptr); }

        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;
        var modes = new List<CameraModeInfo>();

        if (!(root.TryGetProperty("ok", out var ok) && ok.GetBoolean()))
            return (modes, root.TryGetProperty("error", out var e) ? e.GetString() ?? "?" : "?");

        if (root.TryGetProperty("modes", out var list) && list.ValueKind == JsonValueKind.Array)
        {
            foreach (var m in list.EnumerateArray())
            {
                modes.Add(new CameraModeInfo(
                    m.GetProperty("width").GetInt32(),
                    m.GetProperty("height").GetInt32(),
                    m.GetProperty("fps").GetInt32(),
                    m.GetProperty("format").GetString() ?? ""));
            }
        }
        return (modes, null);
    }

    /// Liga a câmera só para a prévia das Configurações (troca a que estiver ligada). Leva até ~1 s.
    public static (bool Ok, string? Error) CameraTestStart(string? deviceId, uint height, uint fps) =>
        CallWithString(deviceId ?? "", ptr => lanshare_camera_test_start(ptr, height, fps));

    /// Copia a imagem mais recente da prévia das Configurações (até 360p). False se não há nova.
    public static bool CameraTestFrame(byte[] buffer, out int width, out int height) =>
        ReadFrame((b, c) => (lanshare_camera_test_frame(b, c, out var w, out var h), w, h), buffer, out width, out height);

    /// Desliga a câmera da prévia das Configurações (espera a câmera fechar: fora da thread da interface).
    public static void CameraTestStop() => lanshare_camera_test_stop();

    // ───────────── Assistir (modo ativo: Host ou Client) ─────────────

    /// Assiste a transmissão de alguém (o id da lista da sala; 0 = o Host).
    /// O andamento chega pelos eventos watch_connecting, watch_started, watch_denied, watch_failed e watch_ended.
    public static (bool Ok, string? Error) Watch(ulong userId) => ParseReply(lanshare_watch(userId));

    /// Assiste grande a tela (`camera` = false) ou a câmera (versão cheia) de alguém. Mesmos eventos de Watch.
    public static (bool Ok, string? Error) WatchKind(ulong userId, bool camera) =>
        ParseReply(lanshare_watch_kind(userId, camera ? 1 : 0));

    /// Para de assistir.
    public static void WatchStop() => lanshare_watch_stop();

    /// Quem estou assistindo (ou pedi para assistir). Null = ninguém.
    public static ulong? WatchCurrent()
    {
        var id = lanshare_watch_current();
        return id < 0 ? null : (ulong)id;
    }

    /// Copia a imagem da transmissão assistida para `buffer`. True só se for uma imagem NOVA.
    public static bool WatchFrame(byte[] buffer, out int width, out int height) =>
        ReadFrame((b, c) => (lanshare_watch_frame(b, c, out var w, out var h), w, h), buffer, out width, out height);

    /// Por onde sai o som da transmissão assistida (o Id de AudioOutputDevices; null = padrão do Windows).
    /// Vale no Host e no Client. Se já houver som tocando, ele muda de saída na hora.
    public static (bool Ok, string? Error) SetAudioOutput(string? deviceId) =>
        CallWithString(deviceId ?? "", lanshare_set_audio_output);

    /// Volume da transmissão assistida (0 a 100) e mudo. Vale no Host e no Client. Muda na hora.
    public static (bool Ok, string? Error) SetVolume(int percent, bool muted) =>
        ParseReply(lanshare_set_volume((uint)Math.Clamp(percent, 0, 100), muted ? 1 : 0));

    // ───────────── Efeitos sonoros ─────────────

    /// Maior efeito sonoro, em amostras float intercaladas (igual ao MAX_SAMPLES do sfx.rs: 10,4 s).
    public const int SfxMaxSamples = 520 * 960 * 2;

    /// Buffer reaproveitado para receber os sons (cada busca copia só o tamanho certo).
    private static readonly float[] SfxBuffer = new float[SfxMaxSamples];
    private static readonly object SfxBufferGate = new();

    /// Toca um efeito sonoro do Host para todos os Clients (PCM float, 48 kHz, estéreo).
    /// Comprime o som: chame fora da thread da interface.
    public static (bool Ok, string? Error) HostPlaySfx(string name, float[] pcm) =>
        PlaySfx(name, pcm, lanshare_host_play_sfx);

    /// Toca um efeito sonoro do Client para a sala (vai ao Host, que repassa a todos).
    /// Comprime o som: chame fora da thread da interface.
    public static (bool Ok, string? Error) ClientPlaySfx(string name, float[] pcm) =>
        PlaySfx(name, pcm, lanshare_client_play_sfx);

    /// Busca o som avisado no evento "sfx_played" (só uma vez). Null = não existe mais.
    /// Descomprime o som: chame fora da thread da interface.
    public static float[]? HostTakeSfx(ulong sfxId) => TakeSfx(sfxId, lanshare_host_take_sfx);

    /// Igual ao HostTakeSfx, para o Client.
    public static float[]? ClientTakeSfx(ulong sfxId) => TakeSfx(sfxId, lanshare_client_take_sfx);

    private static (bool Ok, string? Error) PlaySfx(
        string name, float[] pcm, Func<IntPtr, float[], UIntPtr, IntPtr> play)
    {
        var ptr = Marshal.StringToCoTaskMemUTF8(name);
        try { return ParseReply(play(ptr, pcm, (UIntPtr)pcm.Length)); }
        finally { Marshal.FreeCoTaskMem(ptr); }
    }

    private static float[]? TakeSfx(ulong sfxId, Func<ulong, float[], UIntPtr, long> take)
    {
        lock (SfxBufferGate)
        {
            var count = take(sfxId, SfxBuffer, (UIntPtr)SfxBuffer.Length);
            return count > 0 ? SfxBuffer[..(int)count] : null;
        }
    }

    // ───────────── Áudio ─────────────

    /// Saídas de áudio do PC (o padrão do Windows primeiro). Demora alguns milissegundos:
    /// chame fora da thread da interface. Em caso de erro, a lista vem vazia e Error explica.
    public static (List<AudioOutputDevice> Devices, string? Error) AudioOutputDevices()
    {
        var json = TakeString(lanshare_audio_output_devices()) ?? "{}";
        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;
        var devices = new List<AudioOutputDevice>();

        if (!(root.TryGetProperty("ok", out var ok) && ok.GetBoolean()))
        {
            var error = root.TryGetProperty("error", out var e) ? e.GetString() : null;
            return (devices, error ?? "?");
        }

        if (root.TryGetProperty("devices", out var list) && list.ValueKind == JsonValueKind.Array)
        {
            foreach (var d in list.EnumerateArray())
            {
                var id = d.GetProperty("id").GetString();
                if (string.IsNullOrEmpty(id)) continue;
                devices.Add(new AudioOutputDevice(
                    id,
                    d.GetProperty("name").GetString() ?? id,
                    d.TryGetProperty("default", out var def) && def.ValueKind == JsonValueKind.True));
            }
        }

        return (devices, null);
    }

    /// Apps com som aberto no PC (os que tocam agora primeiro). Demora alguns milissegundos:
    /// chame fora da thread da interface. Em caso de erro, a lista vem vazia e Error explica.
    public static (List<AudioApp> Apps, string? Error) AudioApps()
    {
        var json = TakeString(lanshare_audio_apps()) ?? "{}";
        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;
        var apps = new List<AudioApp>();

        if (!(root.TryGetProperty("ok", out var ok) && ok.GetBoolean()))
        {
            var error = root.TryGetProperty("error", out var e) ? e.GetString() : null;
            return (apps, error ?? "?");
        }

        if (root.TryGetProperty("apps", out var list) && list.ValueKind == JsonValueKind.Array)
        {
            foreach (var a in list.EnumerateArray())
            {
                var exe = a.GetProperty("exe").GetString();
                if (string.IsNullOrEmpty(exe)) continue;
                apps.Add(new AudioApp(
                    exe,
                    a.GetProperty("name").GetString() ?? exe,
                    a.TryGetProperty("active", out var act) && act.ValueKind == JsonValueKind.True));
            }
        }

        return (apps, null);
    }

    /// Apps que não transmitem som ao transmitir um monitor inteiro (lista de .exe).
    public static (bool Ok, string? Error) SetAudioExclusions(IEnumerable<string> exes) =>
        CallWithString(JsonSerializer.Serialize(exes.ToList()), lanshare_set_audio_exclusions);
}

/// Um app com som aberto no PC. `Exe` em minúsculas (ex.: "discord.exe"); `Active` = tocando agora.
internal sealed record AudioApp(string Exe, string Name, bool Active);

/// Uma saída de áudio do PC (alto-falantes, fones...). `Id` é o que fica salvo nas preferências.
internal sealed record AudioOutputDevice(string Id, string Name, bool IsDefault);

/// Uma câmera do PC (o Id é o que fica salvo nas preferências).
internal sealed record CameraDeviceInfo(string Id, string Name);

/// Um formato que a câmera entrega (FPS já arredondado).
internal sealed record CameraModeInfo(int Width, int Height, int Fps, string Format);


