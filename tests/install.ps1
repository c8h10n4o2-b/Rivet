# SPDX-License-Identifier: MPL-2.0
# Used by qualify.ps1 with ONLY the offline fixture built by build-update.ps1.
$fixture=Join-Path (Split-Path $PSScriptRoot -Parent) 'target\update-test'
$bin="$base\rivet.exe"
Assert-Result ((Get-FileHash $bin).Hash -eq (Get-FileHash "$fixture\old\Rivet.exe").Hash) 'Wrong installer fixture'
$oldHash=(Get-FileHash $bin).Hash
$feed="$base\feed"
Copy-Item -LiteralPath "$fixture\feed" -Destination $feed -Recurse
if($InstallTest -eq 'Reject'){
    $bytes=[IO.File]::ReadAllBytes("$feed\Rivet.exe")
    $bytes[0]=$bytes[0] -bxor 1
    [IO.File]::WriteAllBytes("$feed\Rivet.exe",$bytes)
}
if($InstallTest -eq 'BadManifest'){
    [IO.File]::AppendAllText("$feed\Rivet-manifest.json",' ')
}
if($InstallTest -eq 'Rollback'){[IO.File]::WriteAllText("$feed\fail",'1')}
function Get-TestInstance {
    Get-Process -Name Rivet -ErrorAction SilentlyContinue | Where-Object {$_.Path -eq $bin}
}
$guard=$null
$saved=$env:RIVET_FIXTURE_FEED
try {
    $env:RIVET_FIXTURE_FEED=$feed
    Start-RivetTest $small
    Send-RivetCmd $h 43
    Send-RivetCmd $h 40
    $other=[Probe]::Find($procR.Id,0)
    if($other -eq $h){$other=[Probe]::Find($procR.Id,$h)}
    Assert-Result ($other -ne 0) 'No secondary window'
    [void][Probe]::MoveWindow($other,220,120,860,530,$true)
    $secondRect=Get-RivetRect $other
    $primaryRect=Get-RivetRect $h
    $tabs=[Probe]::SendMessage([Probe]::GetDlgItem($h,23),4868,0,0).ToInt32()
    Assert-Result ($tabs -eq 2) "Expected two tabs, got $tabs"
    if($InstallTest -eq 'Locked'){$guard=[IO.File]::Open($bin,'Open','Read','Read')}
    Send-RivetCmd $h 69
    $dlg=[Probe]::Owned($h,'#32770')
    Assert-Result ($dlg -ne 0) 'No update review'
    $update=[Probe]::GetDlgItem($dlg,217)
    if($InstallTest -eq 'BadManifest'){
        for($i=0;$i -lt 70;$i++){
            $why=[Probe]::Text([Probe]::GetDlgItem($dlg,214))
            if($why -like '*signature is invalid*'){break}
            Start-Sleep -Milliseconds 100
        }
        Assert-Result ($why -like '*signature is invalid*' -and ![Probe]::IsWindowEnabled($update)) 'Manifest tampering not blocked'
        Send-RivetCmd $dlg 2
        Write-Host 'PASS invalid manifest rejected before install'
        return
    }
    for($i=0;$i -lt 50 -and ![Probe]::IsWindowEnabled($update);$i++){Start-Sleep -Milliseconds 100}
    Assert-Result ([Probe]::IsWindowEnabled($update)) ([Probe]::Text([Probe]::GetDlgItem($dlg,215)))
    Assert-Result ([Probe]::Text([Probe]::GetDlgItem($dlg,214)) -eq 'Signed test release with rotated key') 'Unauthenticated notes'
    [void][Probe]::PostMessage($update,245,0,0)
    if($InstallTest -eq 'Cancel'){Start-Sleep -Milliseconds 120;Send-RivetCmd $dlg 2}
    if($InstallTest -in 'Reject','Cancel'){
        Start-Sleep -Milliseconds 2100
        if($InstallTest -eq 'Reject'){
            for($i=0;$i -lt 60 -and ![Probe]::IsWindowEnabled([Probe]::GetDlgItem($dlg,216));$i++){Start-Sleep -Milliseconds 100}
        }
        Assert-Result (!$procR.HasExited -and (Get-FileHash $bin).Hash -eq $oldHash) 'Original build changed'
        if($InstallTest -eq 'Reject'){
            $why=[Probe]::Text([Probe]::GetDlgItem($dlg,215))
            Assert-Result ($why -like '*signature is invalid*') $why
            Send-RivetCmd $dlg 2
        }
        Write-Host "PASS $InstallTest"
        return
    }
    if(!$procR.WaitForExit(9000)){
        $status=[Probe]::Text([Probe]::GetDlgItem($dlg,215))
        throw "Original process did not exit. $status"
    }
    $expected=if($InstallTest -eq 'Success'){(Get-FileHash "$feed\Rivet.exe").Hash}else{$oldHash}
    $h1=0
    for($i=0;$i -lt 350;$i++){
        Start-Sleep -Milliseconds 120
        $new=Get-TestInstance | Select-Object -First 1
        if(!$new){continue}
        $h1=[Probe]::Find($new.Id,0)
        if($h1 -ne 0 -and [Probe]::IsWindowVisible($h1)){break}
    }
    Assert-Result ($h1 -ne 0) 'New session did not open'
    Start-Sleep -Milliseconds 450
    $h2=[Probe]::Find($new.Id,$h1)
    Assert-Result ($h2 -ne 0) 'Second window did not reopen'
    if((Get-RivetRect $h1) -eq $secondRect){$h1,$h2=$h2,$h1}
    if($InstallTest -ne 'Success'){
        $notice=[Probe]::Owned($h1,'#32770')
        Assert-Result ($notice -ne 0) 'Missing rollback notification'
        Send-RivetCmd $notice 1
    }
    Assert-Result ((Get-FileHash $bin).Hash -eq $expected) 'Wrong installed bytes'
    Assert-Result ((Get-RivetRect $h1) -eq $primaryRect -and (Get-RivetRect $h2) -eq $secondRect) 'Window geometry mismatch'
    Assert-Result ([Probe]::SendMessage([Probe]::GetDlgItem($h1,23),4868,0,0).ToInt32() -eq 2) 'Tabs did not survive'
    Assert-Result ([Probe]::Text([Probe]::GetDlgItem($h1,21)) -eq $small) 'Original location lost'
    Assert-Result (!(Get-ChildItem -LiteralPath $base -Directory -Filter '.rivet-update-*')) 'Staging files remained'
    Write-Host "PASS $InstallTest with two windows, tabs, geometry and stage cleanup"
} finally {
    $env:RIVET_FIXTURE_FEED=$saved
    if($guard){$guard.Dispose()}
    foreach($p in Get-TestInstance){
        $window=[Probe]::Find($p.Id,0)
        $other=[Probe]::Find($p.Id,$window)
        foreach($win in $window,$other){
            if($win -eq 0){continue}
            $d=[Probe]::Owned($win,'#32770')
            if($d -ne 0){[void][Probe]::PostMessage($d,16,0,0)}
            [void][Probe]::PostMessage($win,16,0,0)
        }
        if(!$p.WaitForExit(3000)){throw 'Fixture shutdown failed'}
    }
}
