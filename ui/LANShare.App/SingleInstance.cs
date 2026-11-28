using System.IO.Pipes;
using System.Text;

namespace LANShare.App;

/// Só um LANShare aberto por usuário. Abrir de novo (por exemplo, clicando num convite) entrega
/// o link ao LANShare que já está aberto, que vem para a frente; o novo fecha na hora.
internal sealed class SingleInstance : IDisposable
{
    private static readonly string Name = $"LANShare.{Environment.UserName}";

    private readonly Mutex _mutex;

    /// Chegou um convite (ou "" = só trazer a janela para a frente). Chamado fora da thread da tela.
    public static event Action<string>? Received;

    private SingleInstance(Mutex mutex) => _mutex = mutex;

    /// Tenta ser o LANShare deste usuário. `wait`: quanto esperar o anterior fechar (depois de
    /// atualizar ou reiniciar, o antigo ainda está saindo). Null = já tem outro aberto.
    public static SingleInstance? TryAcquire(TimeSpan wait)
    {
        var mutex = new Mutex(false, $@"Local\{Name}");
        bool acquired;
        try
        {
            acquired = mutex.WaitOne(wait);
        }
        catch (AbandonedMutexException)
        {
            acquired = true; // o anterior fechou sem soltar (travou): fica com ele
        }

        if (!acquired)
        {
            mutex.Dispose();
            return null;
        }

        var instance = new SingleInstance(mutex);
        new Thread(Listen) { IsBackground = true, Name = "lanshare-single-instance" }.Start();
        return instance;
    }

    /// Manda o texto ao LANShare que já está aberto.
    public static void SendToRunning(string text)
    {
        try
        {
            using var pipe = new NamedPipeClientStream(".", Name, PipeDirection.Out);
            pipe.Connect(3000);
            var bytes = Encoding.UTF8.GetBytes(text);
            pipe.Write(bytes, 0, bytes.Length);
        }
        catch (Exception)
        {
            // O outro está fechando ou travado: não há o que fazer
        }
    }

    /// Espera mensagens dos LANShare abertos depois deste (uma por conexão).
    private static void Listen()
    {
        while (true)
        {
            try
            {
                using var pipe = new NamedPipeServerStream(Name, PipeDirection.In, 1);
                pipe.WaitForConnection();
                using var reader = new StreamReader(pipe, Encoding.UTF8);
                var text = reader.ReadToEnd();
                if (text.Length <= 8192) Received?.Invoke(text.Trim());
            }
            catch (Exception)
            {
                Thread.Sleep(500);
            }
        }
    }

    public void Dispose()
    {
        try { _mutex.ReleaseMutex(); } catch (ApplicationException) { }
        _mutex.Dispose();
    }
}
