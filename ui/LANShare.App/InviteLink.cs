using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Microsoft.Win32;

namespace LANShare.App;

/// Um convite: os endereços do Host (o app tenta o da mesma rede primeiro), o nome da sala e se
/// ela tem senha. A senha NUNCA vai no link: quem entra digita, como em qualquer sala protegida.
internal sealed class Invite
{
    /// Versão do formato do convite.
    [JsonPropertyName("v")] public int Version { get; set; } = 1;

    /// "ip:porta" de cada placa de rede do Host (LAN, Radmin, Hamachi) e o IPv6, se houver.
    [JsonPropertyName("a")] public List<string> Addresses { get; set; } = new();

    /// Nome do Host (aparece ao abrir o convite).
    [JsonPropertyName("h")] public string? HostName { get; set; }

    [JsonPropertyName("p")] public bool HasPassword { get; set; }
}

/// Links de convite: `lanshare://join/<código>`. O código é o convite em JSON, em base64url
/// (os endereços não ficam à vista no meio de um chat).
/// Também entende `https://lanshareapp.com/join#<código>`, para quando a página do site existir.
internal static class InviteLink
{
    private const string Scheme = "lanshare";
    private const string Prefix = "lanshare://join/";

    /// Convite que abriu o app (o Windows passa o link como argumento). A janela lê ao abrir.
    public static string? Pending { get; set; }

    public static string Create(Invite invite)
    {
        var json = JsonSerializer.SerializeToUtf8Bytes(invite);
        var code = Convert.ToBase64String(json).TrimEnd('=').Replace('+', '-').Replace('/', '_');
        return Prefix + code;
    }

    /// Parece um convite? (Para o campo de IP aceitar um link colado.)
    public static bool LooksLikeInvite(string? text) =>
        text is not null
        && (text.Trim().StartsWith(Scheme + "://", StringComparison.OrdinalIgnoreCase)
            || text.Contains("lanshareapp.com/join", StringComparison.OrdinalIgnoreCase));

    /// Lê um convite. Null = link quebrado ou de outro formato.
    public static Invite? Parse(string? text)
    {
        if (!LooksLikeInvite(text)) return null;

        // O código é o que vem depois do último "/" ou "#" (com ou sem "/" no fim)
        var trimmed = text!.Trim().TrimEnd('/');
        var cut = Math.Max(trimmed.LastIndexOf('/'), trimmed.LastIndexOf('#'));
        var code = cut >= 0 ? trimmed[(cut + 1)..] : trimmed;
        if (code.Length == 0 || code.Length > 4096) return null;

        try
        {
            var base64 = code.Replace('-', '+').Replace('_', '/');
            base64 = base64.PadRight(base64.Length + (4 - base64.Length % 4) % 4, '=');
            var invite = JsonSerializer.Deserialize<Invite>(Encoding.UTF8.GetString(Convert.FromBase64String(base64)));
            if (invite is null) return null;

            invite.Addresses = invite.Addresses
                .Where(a => !string.IsNullOrWhiteSpace(a) && a.Length <= 64)
                .Take(16)
                .ToList();
            return invite.Addresses.Count > 0 ? invite : null;
        }
        catch (Exception ex) when (ex is FormatException or JsonException or ArgumentException)
        {
            return null;
        }
    }

    /// Registra o `lanshare://` no Windows para este usuário (sem administrador): clicar num
    /// convite abre este LANShare. Roda a cada abertura (se o exe mudou de pasta, acompanha).
    public static void RegisterProtocol()
    {
        if (!OperatingSystem.IsWindows() || Environment.ProcessPath is not { } exe) return;

        try
        {
            using var key = Registry.CurrentUser.CreateSubKey($@"Software\Classes\{Scheme}");
            key.SetValue("", "URL:LANShare");
            key.SetValue("URL Protocol", "");

            using var icon = key.CreateSubKey("DefaultIcon");
            icon.SetValue("", $"\"{exe}\",0");

            using var command = key.CreateSubKey(@"shell\open\command");
            command.SetValue("", $"\"{exe}\" \"%1\"");
        }
        catch (Exception)
        {
            // Sem permissão no registro: o convite continua funcionando colado no campo de IP
        }
    }
}
