using Avalonia;

namespace LANShare.App;

internal static class Program
{
    /// Argumento de quem reinicia o app (trocar o idioma): espera o anterior fechar.
    public const string RestartedArgument = "--restarted";

    // O Avalonia exige que o ponto de entrada rode na thread principal (STA no Windows).
    [STAThread]
    public static void Main(string[] args)
    {
        var invite = args.FirstOrDefault(InviteLink.LooksLikeInvite);

        // Depois de atualizar ou reiniciar, o LANShare anterior ainda está fechando: espera ele
        var restarting = args.Any(a => a is "--updated" or RestartedArgument);
        using var instance = SingleInstance.TryAcquire(restarting ? TimeSpan.FromSeconds(15) : TimeSpan.Zero);
        if (instance is null)
        {
            // Já tem um LANShare aberto: entrega o convite (ou só traz ele para a frente) e sai
            SingleInstance.SendToRunning(invite ?? "");
            return;
        }

        InviteLink.Pending = invite;
        InviteLink.RegisterProtocol();

        // O idioma precisa estar definido antes de qualquer tela ser montada
        Loc.Init(AppPreferences.Load().Language);
        BuildAvaloniaApp().StartWithClassicDesktopLifetime(args);
    }

    public static AppBuilder BuildAvaloniaApp() =>
        AppBuilder.Configure<App>()
            .UsePlatformDetect()
            .LogToTrace();
}
