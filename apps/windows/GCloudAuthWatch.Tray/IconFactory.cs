using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;

namespace GCloudAuthWatch.Tray;

internal static class IconFactory
{
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool DestroyIcon(IntPtr hIcon);

    public static Icon CreateStatusIcon(HealthState? state, bool isBusy)
    {
        Color accent = isBusy
            ? Color.FromArgb(59, 130, 246)
            : state switch
            {
                HealthState.Valid => Color.FromArgb(34, 197, 94),
                HealthState.ExpiringSoon => Color.FromArgb(245, 158, 11),
                HealthState.Expired => Color.FromArgb(239, 68, 68),
                _ => Color.FromArgb(156, 163, 175),
            };

        using var bmp = new Bitmap(32, 32);
        using (var g = Graphics.FromImage(bmp))
        {
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.Clear(Color.Transparent);

            // Cloud body
            using var cloudBrush = new SolidBrush(Color.FromArgb(240, 244, 248));
            using var cloudBorder = new Pen(Color.FromArgb(100, 116, 139), 1.5f);
            using var path = new GraphicsPath();
            path.AddArc(3, 12, 10, 10, 90, 180);
            path.AddArc(7, 6, 12, 12, 180, 160);
            path.AddArc(16, 9, 11, 11, 200, 160);
            path.CloseFigure();

            g.FillPath(cloudBrush, path);
            g.DrawPath(cloudBorder, path);

            // Status indicator badge (bottom-right)
            var badgeRect = new Rectangle(18, 18, 12, 12);
            using var ringBrush = new SolidBrush(Color.FromArgb(24, 24, 27));
            g.FillEllipse(ringBrush, 16, 16, 15, 15);

            using var badgeBrush = new SolidBrush(accent);
            g.FillEllipse(badgeBrush, badgeRect);
        }

        IntPtr hIcon = bmp.GetHicon();
        try
        {
            using var temp = Icon.FromHandle(hIcon);
            return (Icon)temp.Clone();
        }
        finally
        {
            DestroyIcon(hIcon);
        }
    }
}
