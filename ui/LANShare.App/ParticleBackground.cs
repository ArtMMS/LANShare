using System.Diagnostics;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Media;
using Avalonia.Threading;

namespace LANShare.App;

/// Fundo animado das telas fora da sala: pontos azuis desfocados flutuando devagar
/// (três camadas: bolhas grandes e bem apagadas ao fundo, médias e pontinhos nítidos na frente).
/// Só anima quando está visível e a janela pode animar (AnimationGate): minimizada ou
/// totalmente coberta, para; ao voltar, continua de onde estava.
public sealed class ParticleBackground : Control
{
    private const int FramesPerSecond = 60;

    private sealed class Particle
    {
        /// Posição em fração da tela (0 a 1).
        public double X, Y;
        /// Velocidade em pixels por segundo.
        public double Vx, Vy;
        public double Radius;
        public IImmutableBrush Brush = null!;
    }

    private readonly List<Particle> _particles = new();
    private readonly DispatcherTimer _timer;
    private readonly Stopwatch _clock = new();
    private TimeSpan _lastTick;
    private bool _attached;

    private static readonly IImmutableBrush Base = new LinearGradientBrush
    {
        StartPoint = new RelativePoint(0, 0, RelativeUnit.Relative),
        EndPoint = new RelativePoint(0, 1, RelativeUnit.Relative),
        GradientStops =
        {
            new GradientStop(Color.Parse("#0B1424"), 0),
            new GradientStop(Color.Parse("#070C16"), 1),
        },
    }.ToImmutable();

    private static readonly IImmutableBrush Glow = new RadialGradientBrush
    {
        GradientStops =
        {
            new GradientStop(Color.Parse("#22305A9A"), 0),
            new GradientStop(Color.Parse("#00305A9A"), 1),
        },
    }.ToImmutable();

    public ParticleBackground()
    {
        IsHitTestVisible = false;
        ClipToBounds = true;

        var random = new Random();
        AddLayer(random, count: 14, minRadius: 45, maxRadius: 120, minAlpha: 0.08, maxAlpha: 0.20, speed: 6, sharp: false);
        AddLayer(random, count: 45, minRadius: 6, maxRadius: 16, minAlpha: 0.25, maxAlpha: 0.55, speed: 12, sharp: false);
        AddLayer(random, count: 90, minRadius: 1.5, maxRadius: 4, minAlpha: 0.55, maxAlpha: 0.95, speed: 18, sharp: true);

        _timer = new DispatcherTimer(DispatcherPriority.Render)
        {
            Interval = TimeSpan.FromMilliseconds(1000.0 / FramesPerSecond),
        };
        _timer.Tick += (_, _) => Step();
    }

    private void AddLayer(Random random, int count, double minRadius, double maxRadius,
        double minAlpha, double maxAlpha, double speed, bool sharp)
    {
        for (var i = 0; i < count; i++)
        {
            var alpha = minAlpha + random.NextDouble() * (maxAlpha - minAlpha);
            // Azul, uns mais claros que outros
            var color = Color.FromArgb(
                (byte)(alpha * 255),
                (byte)random.Next(40, 90),
                (byte)random.Next(130, 180),
                255);
            var angle = random.NextDouble() * Math.PI * 2;
            var velocity = speed * (0.4 + random.NextDouble() * 0.6);

            _particles.Add(new Particle
            {
                X = random.NextDouble(),
                Y = random.NextDouble(),
                Vx = Math.Cos(angle) * velocity,
                Vy = Math.Sin(angle) * velocity - speed * 0.3, // sobem um pouco, como poeira no ar
                Radius = minRadius + random.NextDouble() * (maxRadius - minRadius),
                Brush = new RadialGradientBrush
                {
                    GradientStops =
                    {
                        new GradientStop(color, 0),
                        // Nítidos: miolo cheio e borda curta. Desfocados: somem aos poucos
                        new GradientStop(color, sharp ? 0.6 : 0.15),
                        new GradientStop(Color.FromArgb(0, color.R, color.G, color.B), 1),
                    },
                }.ToImmutable(),
            });
        }
    }

    protected override void OnAttachedToVisualTree(VisualTreeAttachmentEventArgs e)
    {
        base.OnAttachedToVisualTree(e);
        _attached = true;
        if (AnimationGate.Shared is { } gate) gate.Changed += UpdateRunning;
        UpdateRunning();
    }

    protected override void OnDetachedFromVisualTree(VisualTreeAttachmentEventArgs e)
    {
        base.OnDetachedFromVisualTree(e);
        _attached = false;
        if (AnimationGate.Shared is { } gate) gate.Changed -= UpdateRunning;
        UpdateRunning();
    }

    protected override void OnPropertyChanged(AvaloniaPropertyChangedEventArgs change)
    {
        base.OnPropertyChanged(change);
        if (change.Property == IsVisibleProperty) UpdateRunning();
    }

    /// Liga ou desliga o relógio da animação (sem pular: ao voltar, segue de onde parou).
    private void UpdateRunning()
    {
        var run = _attached && IsVisible && (AnimationGate.Shared?.CanAnimate ?? true);
        if (run == _timer.IsEnabled) return;

        if (run)
        {
            _clock.Restart();
            _lastTick = TimeSpan.Zero;
            _timer.Start();
        }
        else
        {
            _timer.Stop();
            _clock.Stop();
        }
    }

    private void Step()
    {
        var now = _clock.Elapsed;
        var dt = Math.Min((now - _lastTick).TotalSeconds, 0.1); // travou um pouco: não dá saltos
        _lastTick = now;

        var width = Math.Max(Bounds.Width, 1);
        var height = Math.Max(Bounds.Height, 1);
        foreach (var p in _particles)
        {
            p.X += p.Vx * dt / width;
            p.Y += p.Vy * dt / height;

            // Saiu por um lado, volta pelo outro (com folga do tamanho dela, sem "pipocar")
            var marginX = p.Radius / width;
            var marginY = p.Radius / height;
            if (p.X < -marginX) p.X = 1 + marginX;
            else if (p.X > 1 + marginX) p.X = -marginX;
            if (p.Y < -marginY) p.Y = 1 + marginY;
            else if (p.Y > 1 + marginY) p.Y = -marginY;
        }

        InvalidateVisual();
    }

    public override void Render(DrawingContext context)
    {
        var bounds = new Rect(Bounds.Size);
        context.FillRectangle(Base, bounds);

        // Um brilho azul bem leve no meio
        var center = bounds.Center;
        var glowRadius = Math.Max(bounds.Width, bounds.Height) * 0.6;
        context.DrawEllipse(Glow, null, center, glowRadius, glowRadius * 0.7);

        foreach (var p in _particles)
        {
            var position = new Point(p.X * bounds.Width, p.Y * bounds.Height);
            context.DrawEllipse(p.Brush, null, position, p.Radius, p.Radius);
        }
    }
}
