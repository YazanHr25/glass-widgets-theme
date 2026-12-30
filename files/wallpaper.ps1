# Sets or reads the picture of each screen. Wide screens get $Wide, upright ones $Tall.
Add-Type @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
[ComImport, Guid("B92B56A9-8B55-4E14-9A89-0199BBB6F93B"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IDW {
  void SetWallpaper([MarshalAs(UnmanagedType.LPWStr)] string m, [MarshalAs(UnmanagedType.LPWStr)] string f);
  [return: MarshalAs(UnmanagedType.LPWStr)] string GetWallpaper([MarshalAs(UnmanagedType.LPWStr)] string m);
  [return: MarshalAs(UnmanagedType.LPWStr)] string GetMonitorDevicePathAt(uint i);
  uint GetMonitorDevicePathCount();
  void GetMonitorRECT([MarshalAs(UnmanagedType.LPWStr)] string m, out WR r);
}
public struct WR { public int l, t, r, b; }
public class Screen1 { public string Id; public bool Wide; public string Picture; }
public static class Wall {
  static IDW D() { return (IDW)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("C2CF3110-460E-4fc1-B9D0-8A1C0C9CC4BD"))); }
  public static Screen1[] All() {
    var d = D(); var o = new List<Screen1>();
    for (uint i = 0; i < d.GetMonitorDevicePathCount(); i++) { var m = d.GetMonitorDevicePathAt(i); WR r;
      try { d.GetMonitorRECT(m, out r); } catch { continue; }
      if (r.r - r.l < 1) continue;
      o.Add(new Screen1 { Id = m, Wide = r.r - r.l >= r.b - r.t, Picture = d.GetWallpaper(m) }); }
    return o.ToArray(); }
  public static void Set(string id, string picture) { D().SetWallpaper(id, picture); }
}
'@
