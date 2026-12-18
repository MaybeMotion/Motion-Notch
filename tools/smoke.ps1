param([string]$Exe="$PSScriptRoot\..\target\release\MotionNotch.exe")
$ErrorActionPreference="Stop"
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class NotchTest {
[DllImport("user32.dll")]public static extern bool ClientToScreen(IntPtr h,[In,Out]int[] xy);
[DllImport("user32.dll")]public static extern int GetWindowRgnBox(IntPtr h, [Out]int[] r);
[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h, [Out]int[] r);
[DllImport("user32.dll")]public static extern bool PostMessageW(IntPtr h,uint m,IntPtr w,IntPtr l);
[DllImport("user32.dll")]public static extern uint GetDpiForWindow(IntPtr h);
}
"@
$p=Start-Process $Exe -PassThru -WindowStyle Hidden -RedirectStandardError "$env:TEMP\MotionNotch-smoke.log"
try {
Start-Sleep -Seconds 2
$p.Refresh()
$h=$p.MainWindowHandle
if (!$h){throw "No window. Check for another running copy."}
$r=[int[]]::new(4)
[void][NotchTest]::GetWindowRect($h,$r)
"Window $r DPI $([NotchTest]::GetDpiForWindow($h))"
$cpu=$p.CPU
Start-Sleep -Seconds 5
$p.Refresh()
"Working set MiB $([math]::Round($p.WorkingSet64/1MB,2)) private MiB $([math]::Round($p.PrivateMemorySize64/1MB,2)) CPU seconds in 5s $($p.CPU-$cpu)"
foreach($i in 0..2){
if($i){[void][NotchTest]::PostMessageW($h,0x312,32,0);Start-Sleep -Milliseconds 900}
$window=[int[]]::new(4)
$origin=[int[]]::new(2)
if(![NotchTest]::GetWindowRect($h,$window) -or ![NotchTest]::ClientToScreen($h,$origin)){throw "Cannot inspect window origin"}
if($origin[1] -ne $window[1]){throw "Unexpected top frame offset $($origin[1]-$window[1]) px"}
"Top frame offset $($origin[1]-$window[1]) px"
$kind=[NotchTest]::GetWindowRgnBox($h,$r)
"Region $i kind $kind bounds $r"
if($kind -lt 2){throw "No visible region"}
if($i -eq 0){$small=$r[3]-$r[1]}
if($i -eq 1 -and ($r[3]-$r[1]) -le $small){throw "Did not expand"}
if($i -eq 2 -and [math]::Abs(($r[3]-$r[1])-$small) -gt 2){throw "Did not collapse"}
}
} finally {if(!$p.HasExited){[void]$p.CloseMainWindow();if(!$p.WaitForExit(2000)){Stop-Process -Id $p.Id}};Get-Content "$env:TEMP\MotionNotch-smoke.log" -First 8}

