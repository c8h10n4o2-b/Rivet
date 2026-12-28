# SPDX-License-Identifier: MPL-2.0
# Invoked by qualify.ps1 -ThemeOnly on a Windows 11 interactive desktop.
# Inspect only this isolated process. Do not save images or change Windows settings.
Add-Type -AssemblyName System.Drawing
function Assert-Palette($win,$label){
    Assert-Result ($win -ne 0) "Missing $label"
    $owner=0
    [void][Probe]::GetWindowThreadProcessId($win,[ref]$owner)
    Assert-Result ($owner -eq $procR.Id) 'Unexpected window owner'
    $r=New-Object 'Probe+RECT'
    [void][Probe]::GetWindowRect($win,[ref]$r)
    $b=New-Object Drawing.Bitmap (($r.r-$r.x),($r.b-$r.y))
    try {
        $g=[Drawing.Graphics]::FromImage($b)
        $dc=$g.GetHdc()
        try { Assert-Result ([Probe]::PrintWindow($win,$dc,2)) "Cannot inspect $label" }
        finally { $g.ReleaseHdc($dc);$g.Dispose() }
        # Sample across rows to ignore checkmarks, text and the selected item.
        $values=foreach($x in 1..9){foreach($y in 1..19){
            $b.GetPixel([int]($x*$b.Width/10),[int]($y*$b.Height/20)).G
        }}
        $median=($values|Sort-Object)[85]
        $ok=if($dark){$median -gt 0 -and $median -lt 100}else{$median -gt 180}
        Assert-Result $ok "$mode $label median $median"
        "$mode $label $median"
    } finally { $b.Dispose() }
}
function Test-MenuTheme($window,$id,$label){
    Send-RivetCmd $window $id
    try {
        $popup=[Probe]::Popup($procR.Id,0)
        Assert-Palette $popup $label
        if($id -eq 33){
            foreach($key in 36,38,39){
                [void][Probe]::PostMessage($window,256,$key,0)
                Start-Sleep -Milliseconds 160
            }
            Assert-Palette ([Probe]::Popup($procR.Id,$popup)) 'Show'
        }
    } finally {
        [void][Probe]::PostMessage($window,31,0,0)
        Start-Sleep -Milliseconds 150
    }
}
function Test-ComboTheme {
    Send-RivetCmd $h 66
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $dlg=[Probe]::Dialog($procR.Id)
        if($dlg -ne 0 -and [Probe]::IsWindowVisible($dlg)){break}
        Start-Sleep -Milliseconds 40
    } while($timer.ElapsedMilliseconds -lt 4000)
    Assert-Result ($dlg -ne 0 -and [Probe]::IsWindowVisible($dlg)) 'Missing visible Preferences'
    try {
        Assert-Palette $dlg 'Preferences'
        foreach($id in 128,129) {
            $option=[Probe]::GetDlgItem($dlg,$id)
            Assert-Result ($option -ne 0 -and [Probe]::IsWindowVisible($option) -and ![Probe]::IsWindowEnabled($option)) "Portable shell option $id must be visible and disabled"
        }
        $cb=[Probe]::GetDlgItem($dlg,114)
        $info=New-Object 'Probe+ComboInfo'
        $info.size=[Runtime.InteropServices.Marshal]::SizeOf($info)
        Assert-Result ([Probe]::GetComboBoxInfo($cb,[ref]$info)) 'Missing combo box'
        [void][Probe]::PostMessage($cb,335,1,0)
        Start-Sleep -Milliseconds 300
        Assert-Palette $info.list 'Icon sizes'
        [void][Probe]::PostMessage($cb,335,0,0)
    } finally { Send-RivetCmd $dlg 2 }
}
$systemDark=(Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize' -ErrorAction SilentlyContinue).AppsUseLightTheme -eq 0
Start-RivetTest $small
foreach($mode in 'System','Light','Dark','System again'){
    if($mode -ne 'System'){ Send-RivetCmd $h 47 }
    $dark=($mode -eq 'Dark') -or ($mode -like 'System*' -and $systemDark)
    # Simulate settings and theme notifications, including on forced modes.
    foreach($msg in 26,794){[void][Probe]::PostMessage($h,$msg,0,0)}
    Test-MenuTheme $h 33 'View'
    Test-MenuTheme $h 64 'File'
    Test-MenuTheme $h 65 'Tab'
    Test-MenuTheme $h 14 'Favourites'
    Test-MenuTheme $h 16 'Main'
    Test-ComboTheme
}
Send-RivetCmd $h 40
$peer=[Probe]::Find($procR.Id,$h)
Assert-Result ($peer -ne 0) 'Missing second window'
try {
    $mode='Light from second window'
    $dark=$false
    Send-RivetCmd $peer 47
    Test-MenuTheme $h 64 'File'
    Test-ComboTheme
    $mode='Dark from primary'
    $dark=$true
    Send-RivetCmd $h 47
    Test-MenuTheme $peer 33 'View'
} finally { [void][Probe]::PostMessage($peer,16,0,0) }
Close-RivetTest
