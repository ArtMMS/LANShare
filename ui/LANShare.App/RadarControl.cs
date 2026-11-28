using System.Diagnostics;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Media;
using Avalonia.Media.Immutable;
using Avalonia.Threading;

namespace LANShare.App;

/// Radar simples da busca de salas: anéis e um feixe girando, com um rastro que vai apagando.
/// Como o fundo animado, só anima visível e com a janela à vista (AnimationGate).
public sealed class RadarControl : Control
{
    private const double SecondsPerTurn = 2.6;
    private const int TrailSteps = 24;
    private const double TrailDegrees = 70;

    private static readonly Color Accent = Color.Parse("#6FA8FF");
    private static readonly IPen RingPen = new ImmutablePen(new ImmutableSolidColorBrush(Accent, 0.28), 1.2);
    private static readonly IPen CrossPen = new ImmutablePen(new ImmutableSolidColorBrush(Accent, 0.12), 1);
    private static readonly IImmutableBrush CenterBrush = new ImmutableSolidColorBrush(Accent, 0.9);

    private readonly DispatcherTimer _timer;
    private readonly Stopwatch _clock = new();
    /// Ângulo acumulado até a última pausa (ao voltar, continua dele).
    private double _angleBeforePause;
    private bool _attached;

    public RadarControl()
    {
        IsHitTestVisible = false;
        _timer = new DispatcherTimer(DispatcherPriority.Render) { Interval = TimeSpan.FromMilliseconds(1000.0 / 40) };
        _timer.Tick += (_, _) => InvalidateVisual();
    }

    private double Angle => _angleBeforePause + _clock.Elapsed.TotalSeconds / SecondsPerTurn * 360;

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

    private void UpdateRunning()
    {
        // IsEffectivelyVisible: o radar fica dentro de painéis que somem (a lista de salas)
        var run = _attached && IsEffectivelyVisible && (AnimationGate.Shared?.CanAnimate ?? true);
        if (run == _timer.IsEnabled) return;

        if (run)
        {
            _clock.Restart();
            _timer.Start();
        }
        else
        {
            _angleBeforePause = Angle % 360;
            _clock.Reset();
            _timer.Stop();
        }
    }

    public override void Render(DrawingContext context)
    {
        var size = Math.Min(Bounds.Width, Bounds.Height);
        if (size <= 0) return;
        var center = new Point(Bounds.Width / 2, Bounds.Height / 2);
        var radius = size / 2 - 2;

        // Anéis e a cruz
        for (var ring = 1; ring <= 4; ring++)
        {
            var r = radius * ring / 4;
            context.DrawEllipse(null, RingPen, center, r, r);
        }
        context.DrawLine(CrossPen, new Point(center.X - radius, center.Y), new Point(center.X + radius, center.Y));
        context.DrawLine(CrossPen, new Point(center.X, center.Y - radius), new Point(center.X, center.Y + radius));

        // O feixe e o rastro (linhas cada vez mais apagadas atrás dele)
        var angle = Angle;
        for (var step = TrailSteps; step >= 0; step--)
        {
            var a = (angle - step * TrailDegrees / TrailSteps) * Math.PI / 180;
            var fade = 1.0 - (double)step / TrailSteps;
            var pen = new ImmutablePen(
                new ImmutableSolidColorBrush(Accent, step == 0 ? 0.85 : 0.22 * fade),
                step == 0 ? 2 : 3);
            var end = new Point(center.X + Math.Cos(a) * radius, center.Y + Math.Sin(a) * radius);
            context.DrawLine(pen, center, end);
        }

        context.DrawEllipse(CenterBrush, null, center, 3, 3);
    }
}
