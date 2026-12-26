# Draws assets\app.ico (sun and cloud on a sky tile). Run it only to change
# the icon:  powershell -ExecutionPolicy Bypass -File assets\make-icon.ps1
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System; using System.IO; using System.Drawing; using System.Drawing.Drawing2D; using System.Drawing.Imaging;
public static class AppIcon {
  static GraphicsPath Tile(float x, float y, float w, float r) {
    var p = new GraphicsPath(); float d = 2 * r;
    p.AddArc(x, y, d, d, 180, 90); p.AddArc(x + w - d, y, d, d, 270, 90);
    p.AddArc(x + w - d, y + w - d, d, d, 0, 90); p.AddArc(x, y + w - d, d, d, 90, 90);
    p.CloseFigure(); return p;
  }
  // On a 256 grid. Small sizes get less margin and no sun rays.
  static Bitmap Master(bool small) {
    var b = new Bitmap(1024, 1024, PixelFormat.Format32bppArgb);
    using (var g = Graphics.FromImage(b)) {
      g.SmoothingMode = SmoothingMode.AntiAlias; g.PixelOffsetMode = PixelOffsetMode.HighQuality; g.ScaleTransform(4, 4);
      float m = small ? 2 : 12;
      using (var tile = Tile(m, m, 256 - 2 * m, small ? 50 : 54))
      using (var sky = new LinearGradientBrush(new RectangleF(0, 0, 256, 256), Color.FromArgb(70, 160, 255), Color.FromArgb(24, 72, 190), 90f)) {
        g.FillPath(sky, tile);
        if (!small) using (var rim = new Pen(Color.FromArgb(90, 255, 255, 255), 3)) using (var inner = Tile(m + 2, m + 2, 252 - 2 * m, 52)) g.DrawPath(rim, inner);
      }
      float sx = small ? 164 : 160, sy = small ? 92 : 98, sr = small ? 50 : 38;
      using (var gold = new SolidBrush(Color.FromArgb(255, 205, 60))) {
        g.FillEllipse(gold, sx - sr, sy - sr, 2 * sr, 2 * sr);
        if (!small) using (var ray = new Pen(gold, 11)) {
          ray.StartCap = ray.EndCap = LineCap.Round;
          for (int i = 0; i < 8; i++) { double a = i * Math.PI / 4; float c = (float)Math.Cos(a), s = (float)Math.Sin(a); g.DrawLine(ray, sx + c * 53, sy + s * 53, sx + c * 65, sy + s * 65); }
        }
      }
      if (small) { g.TranslateTransform(-14, -18); g.ScaleTransform(1.12f, 1.12f); }
      using (var cloud = new GraphicsPath(FillMode.Winding)) {
        cloud.AddEllipse(42, 134, 68, 68); cloud.AddEllipse(74, 98, 88, 88); cloud.AddEllipse(136, 128, 74, 74);
        cloud.AddRectangle(new RectangleF(76, 150, 97, 52));
        using (var white = new LinearGradientBrush(new RectangleF(0, 90, 256, 120), Color.White, Color.FromArgb(222, 234, 250), 90f)) g.FillPath(white, cloud);
      }
    }
    return b;
  }
  public static void Write(string ico, string preview) {
    int[] sizes = { 16, 20, 24, 30, 32, 36, 40, 48, 64, 96, 128, 256 };
    var images = new byte[sizes.Length][];
    using (var big = Master(false)) using (var little = Master(true)) using (var sheet = new Bitmap(890, 280)) using (var sg = Graphics.FromImage(sheet)) {
      sg.Clear(Color.FromArgb(82, 62, 130)); int at = 8;
      for (int i = 0; i < sizes.Length; i++) {
        int n = sizes[i];
        using (var b = new Bitmap(n, n, PixelFormat.Format32bppArgb)) {
          var from = n <= 32 ? little : big;
          // Box filter: exact average of the covered master pixels.
          var data = from.LockBits(new Rectangle(0, 0, 1024, 1024), ImageLockMode.ReadOnly, PixelFormat.Format32bppPArgb);
          var px = new int[1024 * 1024]; System.Runtime.InteropServices.Marshal.Copy(data.Scan0, px, 0, px.Length); from.UnlockBits(data);
          for (int y = 0; y < n; y++) for (int x = 0; x < n; x++) {
            long a = 0, r = 0, gr = 0, bl = 0, c = 0;
            for (int v = y * 1024 / n; v < (y + 1) * 1024 / n; v++) for (int u = x * 1024 / n; u < (x + 1) * 1024 / n; u++) { int p = px[v * 1024 + u]; a += (p >> 24) & 255; r += (p >> 16) & 255; gr += (p >> 8) & 255; bl += p & 255; c++; }
            b.SetPixel(x, y, a == 0 ? Color.Transparent : Color.FromArgb((int)(a / c), (int)Math.Min(255, r * 255 / a), (int)Math.Min(255, gr * 255 / a), (int)Math.Min(255, bl * 255 / a)));
          }
          sg.DrawImage(b, at, 12, n, n); at += n + 8;
          var s = new MemoryStream();
          if (n == 256) b.Save(s, ImageFormat.Png);
          else {
            var w = new BinaryWriter(s); w.Write(40); w.Write(n); w.Write(2 * n); w.Write((short)1); w.Write((short)32); w.Write(new byte[24]);
            for (int y = n - 1; y >= 0; y--) for (int x = 0; x < n; x++) w.Write(b.GetPixel(x, y).ToArgb());
            w.Write(new byte[(n + 31) / 32 * 4 * n]);
          }
          images[i] = s.ToArray();
        }
      }
      if (preview != "") sheet.Save(preview);
    }
    using (var w = new BinaryWriter(File.Create(ico))) {
      w.Write((short)0); w.Write((short)1); w.Write((short)sizes.Length); int offset = 6 + 16 * sizes.Length;
      for (int i = 0; i < sizes.Length; i++) { w.Write((byte)sizes[i]); w.Write((byte)sizes[i]); w.Write((short)0); w.Write((short)1); w.Write((short)32); w.Write(images[i].Length); w.Write(offset); offset += images[i].Length; }
      foreach (var image in images) w.Write(image);
    }
  }
}
'@
[AppIcon]::Write((Join-Path $PSScriptRoot 'app.ico'), "$env:ICON_PREVIEW")
