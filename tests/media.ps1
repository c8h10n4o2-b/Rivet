# SPDX-License-Identifier: MPL-2.0
# Run from qualify.ps1 -MediaOnly with a fresh portable profile.
# Use silent synthetic waveforms. No user files, sound or clipboard changes.
$folder=Join-Path $base 'Playback'
New-Item -ItemType Directory $folder |Out-Null
$wav=Join-Path $folder 'Audio.wav'
$invalid=Join-Path $folder 'Broken.mp4'
[IO.File]::WriteAllBytes($invalid,[byte[]](1,2,3,4))
$writer=[IO.BinaryWriter]::new([IO.File]::Open($wav,'CreateNew','Write'))
try{
 $count=20*44100*2
 $writer.Write([Text.Encoding]::ASCII.GetBytes('RIFF'))
 $writer.Write([int](36+$count))
 $writer.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt '))
 $writer.Write([int]16)
 $writer.Write([int16]1)
 $writer.Write([int16]1)
 $writer.Write([int]44100)
 $writer.Write([int]88200)
 $writer.Write([int16]2)
 $writer.Write([int16]16)
 $writer.Write([Text.Encoding]::ASCII.GetBytes('data'))
 $writer.Write([int]$count)
 $writer.Write([byte[]]::new($count))
}finally{$writer.Dispose()}

function Get-PanelText($id){[Probe]::Text([Probe]::GetDlgItem($h,$id))}
function Invoke-Button($id){[void][Probe]::SendMessage([Probe]::GetDlgItem($h,$id),245,0,0);Start-Sleep -Milliseconds 150}
function Wait-PanelText($id,$pattern,$limit=5500){
 $clock=[Diagnostics.Stopwatch]::StartNew()
 do{
  Start-Sleep -Milliseconds 35
  $value=Get-PanelText $id
  if($value -match $pattern){return}
 }while($clock.ElapsedMilliseconds -lt $limit)
 throw "Expected $pattern in control $id, observed $value. Pane $(Get-PanelText 35)"
}
function Test-Release($file){
 $clock=[Diagnostics.Stopwatch]::StartNew()
 while($true){
  try{$stream=[IO.File]::Open($file,'Open','ReadWrite','None');$stream.Dispose();break}
  catch{if($clock.ElapsedMilliseconds -gt 2200){throw};Start-Sleep -Milliseconds 50}
 }
}
function Select-Media($key){[void][Probe]::PostMessage([Probe]::GetDlgItem($h,24),256,$key,0)}
Start-RivetTest $folder
Send-RivetCmd $h 48
Select-Media 36
Start-Sleep -Milliseconds 850
Assert-Result ((Get-PanelText 35) -match 'press Play') 'Auto-play should default to off'
Test-Release $wav
Invoke-Button 39
Wait-PanelText 39 '^Unmute$'
Invoke-Button 43
Wait-PanelText 41 '^0:0[1-9] / 0:20'
Invoke-Button 37
Wait-PanelText 35 'Paused'
Start-Sleep -Milliseconds 350
$time=Get-PanelText 41
Start-Sleep -Milliseconds 1100
Assert-Result ((Get-PanelText 41) -eq $time) 'Pause advanced'
$seek=[Probe]::GetDlgItem($h,40)
[void][Probe]::SendMessage($seek,1029,1,550)
[void][Probe]::PostMessage($h,276,4,$seek)
Wait-PanelText 41 '0:1[01] / 0:20'
Invoke-Button 37
Wait-PanelText 41 '0:1[2-4] / 0:20'
Invoke-Button 38
Wait-PanelText 35 'Stopped'
Test-Release $wav
Invoke-Button 37
Wait-PanelText 35 '^Playing$'
Close-RivetTest
Start-RivetTest ''
Select-Media 36
Wait-PanelText 41 '^0:0[1-9] / 0:20'
Assert-Result ([int][Probe]::SendMessage([Probe]::GetDlgItem($h,43),240,0,0) -eq 1) 'Lost Auto-play'
Select-Media 35
Wait-PanelText 35 'could not play|unavailable|timed out' 14500
Test-Release $wav
Select-Media 36
Wait-PanelText 35 '^Playing$'
Send-RivetCmd $h 48
Test-Release $wav
Send-RivetCmd $h 48
Wait-PanelText 35 '^Playing$'
Send-RivetCmd $h 66
$dialog=[Probe]::Dialog($procR.Id)
[void][Probe]::SendMessage([Probe]::GetDlgItem($dialog,126),245,0,0)
Send-RivetCmd $dialog 1
Wait-PanelText 35 'Preview disabled'
Test-Release $wav
Send-RivetCmd $h 66
$dialog=[Probe]::Dialog($procR.Id)
[void][Probe]::SendMessage([Probe]::GetDlgItem($dialog,551),245,0,0)
Send-RivetCmd $dialog 1
Wait-PanelText 35 '^Playing$'
Invoke-Button 43
Select-Media 35
Start-Sleep -Milliseconds 800
Assert-Result ((Get-PanelText 35) -match 'press Play') 'Auto-play was not turned off'
Test-Release $wav
Close-RivetTest
"Verified manual and automatic playback, mute control, pause, seek, stop, restart, failure, exclusions and release"
