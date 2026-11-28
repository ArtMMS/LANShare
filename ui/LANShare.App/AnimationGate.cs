using System.Runtime.InteropServices;
using Avalonia.Controls;
using Avalonia.Threading;

namespace LANShare.App;

/// Diz se as animações (fundo de partículas, radar) podem rodar.
/// - Janela visível, mesmo sem foco (atrás de outra janela menor, noutro monitor): roda.
/// - Minimizada: para na hora.
/// - Totalmente coberta por outras janelas (nenhum pedaço dela aparece): para.
/// - Voltou a aparecer qualquer pedaço: continua de onde parou.
internal sealed class AnimationGate
{
    /// O da janela principal (só há uma).
    public static AnimationGate? Shared { get; private set; }

    /// De quanto em quanto tempo confere se a janela ficou coberta.
    private static readonly TimeSpan CheckInterval = TimeSpan.FromMilliseconds(400);

    private readonly Window _window;

    public bool CanAnimate { get; private set; } = true;

    /// `CanAnimate` mudou.
    public event Action? Changed;

    private AnimationGate(Window window)
    {
        _window = window;
        window.PropertyChanged += (_, e) =>
        {
            if (e.Property == Window.WindowStateProperty) Update(); // minimizar para na hora
        };

        var timer = new DispatcherTimer { Interval = CheckInterval };
        timer.Tick += (_, _) => Update();
        timer.Start();
    }

    public static void Attach(Window window) => Shared ??= new AnimationGate(window);

    private void Update()
    {
        var can = _window.WindowState != WindowState.Minimized && !IsOccluded();
        if (can == CanAnimate) return;
        CanAnimate = can;
        Changed?.Invoke();
    }

    /// A janela está escondida atrás de outras (ou noutra área de trabalho virtual)?
    private bool IsOccluded()
    {
        if (!OperatingSystem.IsWindows()) return false;
        if (_window.TryGetPlatformHandle()?.Handle is not { } hwnd || hwnd == IntPtr.Zero) return false;

        try
        {
            // Noutra área de trabalho virtual: ninguém vê
            if (IsCloaked(hwnd)) return true;
            if (!TryGetBounds(hwnd, out var mine)) return false;

            var visible = CreateRectRgn(mine.Left, mine.Top, mine.Right, mine.Bottom);
            try
            {
                GetWindowThreadProcessId(hwnd, out var myProcess);

                // As janelas acima desta, da mais próxima até a do topo
                var other = GetWindow(hwnd, GwHwndPrev);
                for (var guard = 0; other != IntPtr.Zero && guard < 1000; guard++)
                {
                    if (CoversOthers(other, myProcess) && TryGetBounds(other, out var r))
                    {
                        var cover = CreateRectRgn(r.Left, r.Top, r.Right, r.Bottom);
                        var result = CombineRgn(visible, visible, cover, RgnDiff);
                        DeleteObject(cover);
                        if (result == NullRegion) return true; // não sobrou nenhum pedaço visível
                    }
                    other = GetWindow(other, GwHwndPrev);
                }
                return false;
            }
            finally
            {
                DeleteObject(visible);
            }
        }
        catch (Exception)
        {
            return false; // na dúvida, anima
        }
    }

    /// Essa janela tapa o que está atrás dela? (Visível, aberta, não é sobreposição transparente.)
    private static bool CoversOthers(IntPtr hwnd, uint myProcess)
    {
        if (!IsWindowVisible(hwnd) || IsIconic(hwnd) || IsCloaked(hwnd)) return false;

        var exStyle = GetWindowLong(hwnd, GwlExStyle);
        // Sobreposições que deixam o clique passar (FPS, gravadores) e janelas-ferramenta não tapam
        if ((exStyle & (WsExTransparent | WsExToolWindow)) != 0) return false;

        // Menus e dicas do próprio LANShare não contam
        GetWindowThreadProcessId(hwnd, out var process);
        return process != myProcess;
    }

    private static bool IsCloaked(IntPtr hwnd) =>
        DwmGetWindowAttribute(hwnd, DwmwaCloaked, out int cloaked, sizeof(int)) == 0 && cloaked != 0;

    /// Retângulo da janela sem a sombra (o DWM sabe o tamanho visível de verdade).
    private static bool TryGetBounds(IntPtr hwnd, out Rect rect)
    {
        if (DwmGetWindowAttribute(hwnd, DwmwaExtendedFrameBounds, out rect, Marshal.SizeOf<Rect>()) != 0
            && !GetWindowRect(hwnd, out rect))
        {
            return false;
        }
        return rect.Right > rect.Left && rect.Bottom > rect.Top;
    }

    // ── Win32 ──

    private const uint GwHwndPrev = 3;
    private const int GwlExStyle = -20;
    private const int WsExTransparent = 0x20;
    private const int WsExToolWindow = 0x80;
    private const int DwmwaExtendedFrameBounds = 9;
    private const int DwmwaCloaked = 14;
    private const int RgnDiff = 4;
    private const int NullRegion = 1;

    [StructLayout(LayoutKind.Sequential)]
    private struct Rect
    {
        public int Left, Top, Right, Bottom;
    }

    [DllImport("user32.dll")]
    private static extern IntPtr GetWindow(IntPtr hwnd, uint cmd);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsWindowVisible(IntPtr hwnd);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsIconic(IntPtr hwnd);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);

    [DllImport("user32.dll", EntryPoint = "GetWindowLongW")]
    private static extern int GetWindowLong(IntPtr hwnd, int index);

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint processId);

    [DllImport("dwmapi.dll")]
    private static extern int DwmGetWindowAttribute(IntPtr hwnd, int attribute, out int value, int size);

    [DllImport("dwmapi.dll")]
    private static extern int DwmGetWindowAttribute(IntPtr hwnd, int attribute, out Rect value, int size);

    [DllImport("gdi32.dll")]
    private static extern IntPtr CreateRectRgn(int left, int top, int right, int bottom);

    [DllImport("gdi32.dll")]
    private static extern int CombineRgn(IntPtr dest, IntPtr src1, IntPtr src2, int mode);

    [DllImport("gdi32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool DeleteObject(IntPtr obj);
}
