# SPDX-License-Identifier: MPL-2.0
# Exercise only the copy of the binary and synthetic data created below.
param([Parameter(Mandatory)][string]$Exe,[switch]$MediaOnly,[switch]$ThemeOnly,[switch]$UpdatesOnly,[switch]$LaunchOnly,[switch]$MenuOnly,[ValidateSet("Success","Rollback","Reject","Cancel","Locked","BadManifest")][string]$InstallTest)
$qaRoot=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\fixtures'))
$base=Join-Path $qaRoot ("Rivet-QA-"+[guid]::NewGuid())
$small=Join-Path $base 'Small'
$large=Join-Path $base 'Large'
$ErrorActionPreference='Stop'
Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class Probe {
[DllImport("user32")] public static extern int GetMenuItemCount(IntPtr menu);
[DllImport("user32",CharSet=CharSet.Unicode)] public static extern int GetMenuString(IntPtr menu,int pos,StringBuilder label,int len,int flags);
[DllImport("user32")] public static extern IntPtr GetSubMenu(IntPtr menu,int pos);
[DllImport("user32")] public static extern int GetMenuState(IntPtr menu,int pos,int flags);
[DllImport("user32")] public static extern IntPtr GetWindow(IntPtr h,int relation);
[DllImport("user32")] public static extern bool IsWindowEnabled(IntPtr h);
public static IntPtr Owned(IntPtr owner,string cls){
 IntPtr h=IntPtr.Zero;
 while((h=FindWindowEx(IntPtr.Zero,h,cls,null))!=IntPtr.Zero)
  if(GetWindow(h,4)==owner && IsWindowVisible(h))return h;
 return IntPtr.Zero;
}
[DllImport("user32")] public static extern bool PrintWindow(IntPtr h,IntPtr dc,int flags);
[DllImport("user32")] public static extern bool IsWindowVisible(IntPtr h);
[StructLayout(LayoutKind.Sequential)] public struct ComboInfo {public int size; public RECT item,button;public int state; public IntPtr combo,edit,list;}
[DllImport("user32")] public static extern bool GetComboBoxInfo(IntPtr h,ref ComboInfo info);
public static IntPtr Popup(int pid,IntPtr except){
 int p; IntPtr h=IntPtr.Zero;
 while((h=FindWindowEx(IntPtr.Zero,h,"#32768",null))!=IntPtr.Zero){
  GetWindowThreadProcessId(h,out p);
  if(p==pid && h!=except && IsWindowVisible(h))return h;
 }
 return IntPtr.Zero;
}
public static IntPtr Dialog(int id){IntPtr h=IntPtr.Zero;int p;while((h=FindWindowEx(IntPtr.Zero,h,"#32770","User Preferences"))!=IntPtr.Zero){GetWindowThreadProcessId(h,out p);if(p==id)return h;}return IntPtr.Zero;}
[DllImport("kernel32.dll",SetLastError=true)]static extern bool K32GetProcessMemoryInfo(IntPtr h, [Out] ulong[] buffers, int cb);
public static ulong PrivateWS(IntPtr h){ulong[] a=new ulong[12];if(!K32GetProcessMemoryInfo(h,a,96))throw new System.ComponentModel.Win32Exception();return a[10];}
[DllImport("user32")] public static extern bool IsZoomed(IntPtr h);
[DllImport("user32")] public static extern bool IsIconic(IntPtr h);
[DllImport("user32")]public static extern IntPtr GetDlgItem(IntPtr h,int i);
[DllImport("user32")]public static extern IntPtr FindWindowEx(IntPtr p, IntPtr prev,string cls,string title);
[DllImport("user32")]public static extern int GetWindowThreadProcessId(IntPtr h,out int p);
[DllImport("user32")]public static extern bool GetWindowRect(IntPtr h, out RECT r);
[DllImport("user32")]public static extern bool MoveWindow(IntPtr h,int x,int y,int w,int height,bool repaint);
[DllImport("user32")]public static extern bool ShowWindow(IntPtr h,int cmd);
[DllImport("user32")]public static extern bool PostMessage(IntPtr h,int m,IntPtr w,IntPtr l);
[DllImport("user32",CharSet=CharSet.Unicode,SetLastError=true)]static extern IntPtr SendMessageTimeout(IntPtr h,int m,IntPtr w,IntPtr l,uint flags,uint ms,out IntPtr result);
public static IntPtr SendMessage(IntPtr h,int m,IntPtr w,IntPtr l){
 IntPtr result;
 if (SendMessageTimeout(h,m,w,l,2,5000,out result)==IntPtr.Zero) throw new TimeoutException("Window did not answer message "+m);
 return result;
}
[DllImport("user32",CharSet=CharSet.Unicode,EntryPoint="SendMessageW")]public static extern IntPtr Write(IntPtr h,int m,IntPtr w,string l);
[DllImport("user32",CharSet=CharSet.Unicode,EntryPoint="SendMessageW")]public static extern IntPtr Read(IntPtr h,int m,IntPtr w,StringBuilder l);
[StructLayout(LayoutKind.Sequential)]public struct RECT { public int x,y,r,b; }
public static string Text(IntPtr h){var s=new StringBuilder(2048); Read(h,13,2048,s); return s.ToString();}
public static IntPtr Find(int id,IntPtr except){IntPtr h=IntPtr.Zero;int p;while((h=FindWindowEx(IntPtr.Zero,h,"Rivet.Main.1",null))!=IntPtr.Zero){GetWindowThreadProcessId(h,out p);if(p==id&&h!=except)return h;}return IntPtr.Zero;}
}
"@
function Get-RivetRect($h){$r=New-Object 'Probe+RECT'; [void][Probe]::GetWindowRect($h,[ref]$r); "$($r.x),$($r.y),$($r.r-$r.x),$($r.b-$r.y)"}
function Start-RivetTest($params){
$timer=[Diagnostics.Stopwatch]::StartNew()
$p=Start-Process -FilePath "$base\rivet.exe" -ArgumentList $(if($params){"--portable `"$params`""}else{"--portable"}) -PassThru -WindowStyle Hidden
do{$h=[Probe]::Find($p.Id,0);if($h -eq 0){Start-Sleep -Milliseconds 5}}while(($h -eq 0) -and !$p.HasExited -and $timer.ElapsedMilliseconds -lt 5000)
if (($h -eq 0)){throw "No window exit $($p.ExitCode) main $($p.MainWindowTitle)"}
$first=$timer.Elapsed.TotalMilliseconds;[void][Probe]::ShowWindow($h,5)
$bar=[Probe]::GetDlgItem($h,26)
do{Start-Sleep -Milliseconds 5; $bar=[Probe]::GetDlgItem($h,26);$s=[Probe]::Text($bar)}while($s -notmatch 'Folder|This PC|inaccessible' -and $timer.ElapsedMilliseconds -lt 5000)
"HWND $h first $first ms ready $($timer.Elapsed.TotalMilliseconds) ms; $s" | Write-Host
$script:ready=$timer.Elapsed.TotalMilliseconds;$script:procR=$p;$script:h=$h;$script:bar=$bar
}
function Send-RivetCmd($h,$id){[void][Probe]::PostMessage($h,273,$id,0); Start-Sleep -Milliseconds 240}
function Close-RivetTest{[void][Probe]::PostMessage($h,16,0,0);if(!$procR.WaitForExit(2500)){throw 'Close failed'}; "exit $($procR.ExitCode)"}




function Assert-Result($ok,$why){if(!$ok){throw $why}}
function Wait-RivetPopup([IntPtr]$except) {
 $timer=[Diagnostics.Stopwatch]::StartNew()
 do {
  $popup=[Probe]::Popup($procR.Id,$except)
  if($popup -ne 0){return $popup}
  Start-Sleep -Milliseconds 30
 } while($timer.ElapsedMilliseconds -lt 3000)
 throw "Missing popup in fixture process $($procR.Id)"
}
function Measure-Filter($text,$pattern) {
 $q=[Probe]::GetDlgItem($h,22)
 $list=[Probe]::GetDlgItem($h,24)
 $sw=[Diagnostics.Stopwatch]::StartNew()
 [void][Probe]::Write($q,12,0,$text)
 $initial=-1;$max=0.0
 do{
  $t=$sw.Elapsed.TotalMilliseconds
  $n=[int][Probe]::SendMessage($list,4100,0,0)
  $s=[Probe]::Text($bar)
  $max=[Math]::Max($max,($sw.Elapsed.TotalMilliseconds-$t))

  if($n -gt 0 -and $n -lt 20000 -and $initial -lt 0){$initial=$sw.Elapsed.TotalMilliseconds}
  if($s -match $pattern -and $n -eq 200){break}
  [Threading.Thread]::Sleep(1)
 }while($sw.ElapsedMilliseconds -lt 5000)
 Assert-Result ($n -eq 200 -and $s -match $pattern) "Unexpected $s"
 "Filter $text first nonempty observation $initial ms; complete $($sw.Elapsed.TotalMilliseconds) ms; max poll $max ms; $s"
}
New-Item -ItemType Directory -Force -Path $qaRoot | Out-Null
New-Item -ItemType Directory -Path $base,$small,$large | Out-Null
Copy-Item -LiteralPath $Exe -Destination "$base\rivet.exe"
try{
 if($InstallTest){. "$PSScriptRoot\install.ps1";return}
 if($UpdatesOnly){. "$PSScriptRoot\updates.ps1";return}
 if($ThemeOnly){. "$PSScriptRoot\theme.ps1";return}
 if($LaunchOnly){. "$PSScriptRoot\launch.ps1";return}
 if($MenuOnly){. "$PSScriptRoot\menu.ps1";return}
 if($MediaOnly){. "$PSScriptRoot\media.ps1";return}
 Write-Host 'Preparing synthetic fixtures'
 # A synthetic Internet-zone file must be rejected before Office receives it.
 [IO.File]::WriteAllText("$small\0.docx",'test')
 [IO.File]::WriteAllText("$small\0.docx:Zone.Identifier","[ZoneTransfer]`r`nZoneId=3`r`n")
 foreach($i in 1..3){[IO.File]::WriteAllText("$small\$i.txt",'abc')}
 Write-Host 'Testing primary, secondary, lock and restart'
 Start-RivetTest $small
 Send-RivetCmd $h 134
 $about=[Probe]::Owned($h,'#32770')
 Assert-Result ($about -ne 0 -and [Probe]::Text($about) -eq 'About Rivet') 'Missing About dialog'
 try {
  $version=(Get-Item -LiteralPath "$base\rivet.exe").VersionInfo.ProductVersion
  Assert-Result ([Probe]::Text([Probe]::GetDlgItem($about,221)) -ceq "https://github.com/c8h10n4o2-b/Rivet/tree/v$version") 'Incorrect source URL'
  foreach($page in @(@(223,'LICENSE'),@(224,'THIRD-PARTY-NOTICES.txt'),@(223,'LICENSE'))){
   Send-RivetCmd $about $page[0]
   $expected=[IO.File]::ReadAllText((Join-Path $PSScriptRoot "..\$($page[1])")).ReplaceLineEndings()
   $content=[Text.StringBuilder]::new($expected.Length+2)
   [void][Probe]::Read([Probe]::GetDlgItem($about,222),13,$content.Capacity,$content)
   Assert-Result ($content.ToString() -ceq $expected) "Incomplete embedded $($page[1])"
  }
 } finally { Send-RivetCmd $about 2 }
 Write-Host 'Verified source link, MPL and third-party notices'
 $address=[Probe]::GetDlgItem($h,21)
 $tree=[Probe]::GetDlgItem($h,25)
 $here=[Probe]::SendMessage($tree,4362,9,0)
 $above=[Probe]::SendMessage($tree,4362,3,$here)
 Assert-Result ($here -ne 0 -and $above -ne 0) 'Initial folder was not revealed in tree'
 Send-RivetCmd $h 12
 Assert-Result ([Probe]::Text($address) -eq $base) 'Up navigation'
 Assert-Result ([Probe]::SendMessage($tree,4362,9,0) -eq $above) 'Tree did not follow Up'
 foreach($step in @(@(24,1,$small),@(25,2,$base),@(22,1,$small))){
  [void][Probe]::PostMessage([Probe]::GetDlgItem($h,$step[0]),0x20c,($step[1] -shl 16),0)
  Start-Sleep -Milliseconds 160
  Assert-Result ([Probe]::Text($address) -eq $step[2]) "Mouse navigation over control $($step[0])"
  $expected=if($step[2] -eq $small){$here}else{$above}
  Assert-Result ([Probe]::SendMessage($tree,4362,9,0) -eq $expected) 'Tree did not follow mouse navigation'
 }
 Write-Host 'Verified initial folder, Up and mouse history against native tree selection'
 Send-RivetCmd $h 49
 # Select the synthetic favourite and drive the native popup using its keyboard menu.
 $tree=[Probe]::GetDlgItem($h,25)
 $root=[Probe]::SendMessage($tree,4362,0,0)
 $fav=[Probe]::SendMessage($tree,4362,4,$root)
 Assert-Result ($fav -ne 0) 'Favourite missing from the sidebar'
 [void][Probe]::SendMessage($tree,4363,9,$fav)
 foreach($letter in 73,67){
  [void][Probe]::PostMessage($tree,256,93,0)
  try {
   $menu=Wait-RivetPopup 0
   [void][Probe]::PostMessage($h,256,$letter,0)
   $null=Wait-RivetPopup $menu
   # Icon then Colour. Home + Down selects Home and Blue respectively.
   foreach($key in 36,40,13){[void][Probe]::PostMessage($h,256,$key,0)}
   $timer=[Diagnostics.Stopwatch]::StartNew()
   while([Probe]::Popup($procR.Id,0) -ne 0 -and $timer.ElapsedMilliseconds -lt 3000){Start-Sleep -Milliseconds 30}
   Assert-Result ([Probe]::Popup($procR.Id,0) -eq 0) 'Favourite menu stayed open'
  } finally { [void][Probe]::PostMessage($h,31,0,0) }
  Start-Sleep -Milliseconds 150
 }
 Send-RivetCmd $h 30
 Assert-Result ([Probe]::GetDlgItem($h,1005) -ne 0) 'Missing Quick Launch button'
 Send-RivetCmd $h 66
 $dialog=[Probe]::Dialog($procR.Id)
 Assert-Result ($dialog -ne 0) 'Preferences missing'
 function Click-Type($id) {
  $control=[Probe]::GetDlgItem($dialog,$id)
  Assert-Result ($control -ne 0) "Missing preview control $id"
  [void][Probe]::SendMessage($control,245,0,0)
 }
 function Check-Type($id,$expected) {
  $control=[Probe]::GetDlgItem($dialog,$id)
  Assert-Result ($control -ne 0 -and [int][Probe]::SendMessage($control,240,0,0) -eq $expected) "Preview control $id expected $expected"
 }
 Check-Type 117 1
 Click-Type 117
 foreach($id in 300..305){Check-Type $id 0}
 Check-Type 118 1
 Click-Type 300
 Check-Type 117 2
 Click-Type 117
 Check-Type 117 1
 Click-Type 122
 foreach($id in 117,118,119,120,125,126){Check-Type $id 0}
 Click-Type 121
 foreach($id in 117,118,119,120,125,126){Check-Type $id 1}
 Click-Type 123
 Check-Type 117 0
 foreach($id in 118,119,120,125,126){Check-Type $id 1}
 # Exclude JPG independently of JPEG. This must survive a restart.
 Click-Type 350
 Check-Type 118 2
 Check-Type 351 1
 [void][Probe]::SendMessage([Probe]::GetDlgItem($dialog,114),334,4,0)
 Send-RivetCmd $dialog 1
 $saved=Get-Content "$base\rivet.json" -Raw | ConvertFrom-Json
 Assert-Result ($saved.preferences.size -eq 32 -and $saved.shortcuts.Count -eq 6 -and $saved.favourites.Count -eq 1) 'Preferences not saved'
 Assert-Result ($saved.favourites[0].icon -eq 1 -and $saved.favourites[0].color -eq 0xdc8439) "Favourite appearance not saved, icon $($saved.favourites[0].icon), colour $($saved.favourites[0].color)"
 Assert-Result ($saved.shortcuts[5].icon -eq 0) 'Favourite changed the pinned shortcut'
 [void][Probe]::MoveWindow($h,120,90,936,612,$true)
 Start-Sleep -Milliseconds 125
 $divider=[Probe]::GetDlgItem($h,32)
 function Get-TreeWidth{[int]((Get-RivetRect ([Probe]::GetDlgItem($h,25))).Split(',')[2])}
 $initialWidth=Get-TreeWidth
 Assert-Result ($divider -ne 0) 'Missing folder browser divider'
 [void][Probe]::PostMessage($divider,513,1,655364)
 [void][Probe]::PostMessage($divider,514,0,655494)
 Start-Sleep -Milliseconds 125
 $dragWidth=Get-TreeWidth
 Assert-Result ([Math]::Abs($dragWidth-$initialWidth-130) -le 1) "Divider drag $initialWidth -> $dragWidth"
 # Open the native View menu. Home chooses Extra large, Down chooses Large.
 $list=[Probe]::GetDlgItem($h,24)
 Send-RivetCmd $h 33
 Start-Sleep -Milliseconds 350
 foreach($key in 36,40,13){[void][Probe]::PostMessage($h,256,$key,0)}
 Start-Sleep -Milliseconds 350
 [void][Probe]::PostMessage($h,31,0,0)
 Start-Sleep -Milliseconds 150
 $nativeView=[int][Probe]::SendMessage($list,4239,0,0)
 Assert-Result ($nativeView -eq 0) "View menu did not switch to icons, mode $nativeView"
 Send-RivetCmd $h 105
 # Ctrl+wheel is delivered as two high-resolution half detents.
 $rect=(Get-RivetRect $list).Split(',')
 $point=(([int]$rect[1]+36) -shl 16) + [int]$rect[0]+30
 foreach($expected in 1,3){
  [void][Probe]::PostMessage($list,522,((60 -shl 16)+8),$point)
  Start-Sleep -Milliseconds 120
  Assert-Result ([int][Probe]::SendMessage($list,4239,0,0) -eq $expected) 'Ctrl+wheel high-resolution input'
 }
 [void][Probe]::PostMessage($list,522,((-120 -shl 16)+8),$point)
 Start-Sleep -Milliseconds 120
 Assert-Result ([int][Probe]::SendMessage($list,4239,0,0) -eq 1) 'Ctrl+wheel reverse'
 [void][Probe]::PostMessage($list,256,35,0)
 Send-RivetCmd $h 68
 Assert-Result ([Probe]::Text([Probe]::GetDlgItem($h,27)) -match '3.txt') 'Details selection'
 Send-RivetCmd $h 48
 Start-Sleep -Milliseconds 450
 Assert-Result ([Probe]::Text([Probe]::GetDlgItem($h,36)) -eq 'abc') 'Missing text preview'
 # Check that preference changes from a temporary window affect both panes.
 Send-RivetCmd $h 40
 $peer=[Probe]::Find($procR.Id,$h)
 Assert-Result ($peer -ne 0) 'Missing preview test window'
 [void][Probe]::PostMessage([Probe]::GetDlgItem($peer,24),256,35,0)
 Start-Sleep -Milliseconds 520
 Assert-Result ([Probe]::Text([Probe]::GetDlgItem($peer,36)) -eq 'abc') 'Missing secondary preview'
 Send-RivetCmd $peer 66
 $dialog=[Probe]::Dialog($procR.Id)
 Click-Type 400
 Send-RivetCmd $dialog 1
 foreach($window in $h,$peer){
  Assert-Result ([Probe]::Text([Probe]::GetDlgItem($window,35)) -match 'Preview disabled') 'TXT exclusion not applied'
  Assert-Result ([Probe]::Text([Probe]::GetDlgItem($window,36)) -eq '') 'Stale text after exclusion'
 }
 Send-RivetCmd $h 66
 $dialog=[Probe]::Dialog($procR.Id)
 Click-Type 121
 Send-RivetCmd $dialog 2
 Assert-Result ([Probe]::Text([Probe]::GetDlgItem($h,35)) -match 'Preview disabled') 'Cancel applied unwanted changes'
 Send-RivetCmd $h 66
 $dialog=[Probe]::Dialog($procR.Id)
 Check-Type 400 0
 Click-Type 400
 Send-RivetCmd $dialog 1
 Start-Sleep -Milliseconds 350
 foreach($window in $h,$peer){
  Assert-Result ([Probe]::Text([Probe]::GetDlgItem($window,36)) -eq 'abc') 'Re-enabling did not resume preview'
 }
 [void][Probe]::PostMessage($peer,16,0,0)
 Start-Sleep -Milliseconds 250
 "Verified group controls, presets, Cancel and live previews across two windows"
 [void][Probe]::PostMessage($list,256,36,0)
 Start-Sleep -Milliseconds 600
 $picture=[Probe]::GetDlgItem($h,35)
 Assert-Result ([Probe]::Text($picture) -match 'Office previews are turned off') 'Office preference ignored'
 Assert-Result ([Probe]::Text([Probe]::GetDlgItem($h,27)) -match '0.docx') 'Missing fallback metadata'
 $splitter=[Probe]::GetDlgItem($h,34)
 function Get-PaneWidth{[int]((Get-RivetRect ([Probe]::GetDlgItem($h,27))).Split(',')[2])}
 $firstWidth=Get-PaneWidth
 [void][Probe]::PostMessage($splitter,513,1,655364)
 [void][Probe]::PostMessage($splitter,514,0,655434)
 Start-Sleep -Milliseconds 125
 $paneWidth=Get-PaneWidth
 Assert-Result ([Math]::Abs($firstWidth-$paneWidth-70) -le 1) "Pane drag $firstWidth -> $paneWidth"
 Send-RivetCmd $h 106
 Send-RivetCmd $h 44
 Send-RivetCmd $h 45
 Send-RivetCmd $h 17
 Send-RivetCmd $h 40
 $child=[Probe]::Find($procR.Id,$h)
 Assert-Result ($child -ne 0) 'Secondary missing'
 [void][Probe]::MoveWindow($child,200,210,780,500,$true)
 [void][Probe]::PostMessage($child,16,0,0)
 [void][Probe]::MoveWindow($h,350,300,820,540,$true)
 Close-RivetTest
 Start-RivetTest ''
 Assert-Result ((Get-RivetRect $h) -eq '120,90,936,612') 'Geometry mismatch'
 Assert-Result ((Get-TreeWidth) -eq $dragWidth) 'Folder width lost on restart'
 Assert-Result ((Get-PaneWidth) -eq $paneWidth) 'Preview width lost on restart'
 Assert-Result ([int][Probe]::SendMessage([Probe]::GetDlgItem($h,24),4239,0,0) -eq 0) 'Tile layout lost on restart'
 [void][Probe]::PostMessage([Probe]::GetDlgItem($h,34),515,1,655364)
 Start-Sleep -Milliseconds 125
 Assert-Result ((Get-PaneWidth) -eq $firstWidth) 'Preview divider reset'
 "View menu, Ctrl+wheel, preview and pane restore $firstWidth -> $paneWidth -> $(Get-PaneWidth)"
 Send-RivetCmd $h 105
 Send-RivetCmd $h 48
 [void][Probe]::PostMessage([Probe]::GetDlgItem($h,32),515,1,655364)
 Start-Sleep -Milliseconds 125
 Assert-Result ((Get-TreeWidth) -eq $initialWidth) 'Double-click did not reset folder width'
 "Folder browser drag, restore and reset $initialWidth -> $dragWidth -> $(Get-TreeWidth)"
 Assert-Result ([int][Probe]::SendMessage([Probe]::GetDlgItem($h,23),4868,0,0) -eq 2) 'Tab count mismatch'
 Assert-Result ([Probe]::GetDlgItem($h,1005) -ne 0) 'Shortcut not restored'
 Send-RivetCmd $h 66
 $dialog=[Probe]::Dialog($procR.Id)
 Assert-Result ($dialog -ne 0) 'Preferences missing after restart'
 $selected=[int][Probe]::SendMessage([Probe]::GetDlgItem($dialog,114),327,0,0)
 Assert-Result ([int][Probe]::SendMessage([Probe]::GetDlgItem($dialog,117),240,0,0) -eq 0) 'Office preference lost on restart'
 Check-Type 350 0
 Check-Type 351 1
 Check-Type 118 2
 Send-RivetCmd $dialog 116
 foreach($id in 117,118,119,120,125,126){Check-Type $id 1}
 Send-RivetCmd $dialog 1
 Send-RivetCmd $h 48
 $list=[Probe]::GetDlgItem($h,24)
 [void][Probe]::PostMessage($list,256,36,0)
 $picture=[Probe]::GetDlgItem($h,35)
 $timeout=[Diagnostics.Stopwatch]::StartNew()
 do{Start-Sleep -Milliseconds 25;$note=[Probe]::Text($picture)}while($note -notmatch 'origin|unavailable or disabled' -and $timeout.ElapsedMilliseconds -lt 3500)
 Assert-Result ($note -match 'origin|unavailable or disabled') "Internet file fallback $note"
 "Office preference, restart, metadata and Internet file fallback verified ($note)"
 [void][Probe]::PostMessage($list,256,35,0)
 Start-Sleep -Milliseconds 350
 Assert-Result ([Probe]::Text([Probe]::GetDlgItem($h,36)) -eq 'abc') 'Stale Office preview'
 Send-RivetCmd $h 48
 Assert-Result ($selected -eq 4) 'Toolbar size not restored'
 Send-RivetCmd $h 45
 [void][Probe]::ShowWindow($h,3)
 Close-RivetTest
 Start-RivetTest ''
 Assert-Result ([Probe]::IsZoomed($h)) 'Maximised state lost'
 $restored=Get-Content "$base\rivet.json" -Raw | ConvertFrom-Json
 Assert-Result ($restored.favourites[0].icon -eq 1 -and $restored.favourites[0].color -eq 0xdc8439) 'Favourite appearance lost on restart'
 [void][Probe]::ShowWindow($h,9)
 Close-RivetTest
 foreach($i in 1..5){
  Start-RivetTest $small
  if($i -eq 5){
   Start-Sleep -Milliseconds 500
   $procR.Refresh()
   "Private working set $([Probe]::PrivateWS($procR.Handle)) B; total $($procR.WorkingSet64) B; private commit $($procR.PrivateMemorySize64) B"
   $cpu=$procR.TotalProcessorTime
   Start-Sleep -Seconds 5
   $procR.Refresh()
   "Idle CPU over 5 seconds: $(($procR.TotalProcessorTime-$cpu).TotalMilliseconds) ms"
  }
  Close-RivetTest
 }
 for($i=0;$i -lt 20000;$i++){
  $prefix=if($i%100 -eq 0){'needle'}else{'sample'}
  [IO.File]::WriteAllText("$large\$prefix-$i.txt",'fixture')
 }
 Start-RivetTest $large
 Assert-Result ([Probe]::Text($bar) -match '20000 shown') 'Enumeration count'
 "Large private working set $([Probe]::PrivateWS($procR.Handle)) B"
 foreach($mode in 100,101,102,103,104,106,107,105){
  Write-Host "Testing 20000 rows in view $mode"
  Send-RivetCmd $h $mode
  Assert-Result ([int][Probe]::SendMessage([Probe]::GetDlgItem($h,24),4100,0,0) -eq 20000) "Virtual row count in mode $mode"
 }
 Measure-Filter 'needle' '^200 shown.*Folder'
 [void][Probe]::Write([Probe]::GetDlgItem($h,22),12,0,'')
 Start-Sleep -Milliseconds 400
 Send-RivetCmd $h 15
 Measure-Filter 'needle*.txt' '^200 shown.*20000 checked\s'
 Close-RivetTest
}finally{
 if($procR -and !$procR.HasExited){
  [void][Probe]::PostMessage($h,31,0,0)
  [void][Probe]::PostMessage($h,16,0,0)
  if(!$procR.WaitForExit(3000) -and $procR.Path -eq "$base\rivet.exe"){
   $procR.Kill()
   [void]$procR.WaitForExit(2000)
  }
 }
 if((Split-Path $base -Parent) -eq $qaRoot -and (Split-Path $base -Leaf) -match '^Rivet-QA-[0-9a-f-]{36}$'){
  Remove-Item -LiteralPath $base -Recurse -Force
 }
}
