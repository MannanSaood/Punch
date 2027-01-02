# What `pair.ts` cannot do from inside a page. Only for the process that it names.
param([string]$do, [int]$id)
Add-Type @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class W {
  delegate bool Each(IntPtr w, IntPtr l);
  [DllImport("user32")] static extern bool EnumWindows(Each e, IntPtr l);
  [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint p);
  [DllImport("user32")] static extern bool IsWindowVisible(IntPtr w);
  [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr w, StringBuilder t, int n);
  [DllImport("user32")] public static extern bool PostMessage(IntPtr w, uint m, IntPtr a, IntPtr b);
  [DllImport("user32")] public static extern bool ShowWindow(IntPtr w, int how);
  [DllImport("user32")] public static extern bool SetForegroundWindow(IntPtr w);
  [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32")] public static extern int GetWindowLong(IntPtr w, int i);
  [DllImport("user32")] public static extern bool RegisterHotKey(IntPtr w, int i, uint m, uint k);
  [DllImport("user32")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
  public static List<KeyValuePair<IntPtr, string>> Of(int id) {
    var all = new List<KeyValuePair<IntPtr, string>>();
    EnumWindows((w, l) => { uint p; GetWindowThreadProcessId(w, out p);
      if (p == id && IsWindowVisible(w)) { var t = new StringBuilder(200); GetWindowText(w, t, 200); if (t.Length > 0) all.Add(new KeyValuePair<IntPtr, string>(w, t.ToString())); }
      return true; }, IntPtr.Zero);
    return all;
  }
}
'@
switch ($do) {
  # Title and whether it stays above others.
  'list' { [W]::Of($id) | ForEach-Object { "$($_.Value)|$(([W]::GetWindowLong($_.Key, -20) -band 8) -ne 0)" } }
  # Like the cross in the corner.
  'close' { [W]::Of($id) | Where-Object { $_.Value -eq 'Punch' } | ForEach-Object { [void][W]::PostMessage($_.Key, 0x10, 0, 0) } }
  'close-phone' { [W]::Of($id) | Where-Object { $_.Value -eq 'Box' } | ForEach-Object { [void][W]::PostMessage($_.Key, 0x10, 0, 0) } }
  'close-sign' { [W]::Of($id) | Where-Object { $_.Value -like 'Someone*' } | ForEach-Object { [void][W]::PostMessage($_.Key, 0x10, 0, 0) } }
  'hide-sign' { [W]::Of($id) | Where-Object { $_.Value -like 'Someone*' } | ForEach-Object { [void][W]::ShowWindow($_.Key, 0) } }
  # Windows only allows this after a key was pressed. Alt does nothing here.
  'front' {
    [W]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero)
    $all = [W]::Of($id) | Where-Object { $_.Value -eq 'Punch' }
    $all | ForEach-Object { [void][W]::ShowWindow($_.Key, 9); [void][W]::SetForegroundWindow($_.Key) }
    [W]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 300
    "$([W]::GetForegroundWindow() -eq @($all)[0].Key)"
  }
  'close-question' { [W]::Of($id) | Where-Object { $_.Value -eq 'Punch asks you' } | ForEach-Object { [void][W]::PostMessage($_.Key, 0x10, 0, 0) } }
  # Another program that has Ctrl+Alt+K, until it is ended.
  'take' { if ([W]::RegisterHotKey([IntPtr]::Zero, 1, 3, 0x4B)) { 'taken' } else { 'busy' }; Start-Sleep 120 }
  'press-clipboard' { foreach ($k in 0x11, 0x12, 0x10, 0x56) { [W]::keybd_event($k, 0, 0, [UIntPtr]::Zero) }; foreach ($k in 0x56, 0x10, 0x12, 0x11) { [W]::keybd_event($k, 0, 2, [UIntPtr]::Zero) } }
  'press' { foreach ($k in 0x11, 0x12, 0x4B) { [W]::keybd_event($k, 0, 0, [UIntPtr]::Zero) }; foreach ($k in 0x4B, 0x12, 0x11) { [W]::keybd_event($k, 0, 2, [UIntPtr]::Zero) } }
}
