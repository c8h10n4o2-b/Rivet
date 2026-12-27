# SPDX-License-Identifier: MPL-2.0
# Run through qualify.ps1 -UpdatesOnly using the cargo test executable.
# Only the #[cfg(test)] build can serve this simulated release.
function Assert-Badge($owner) {
    $button=[Probe]::Owned($owner,'Button')
    Assert-Result ($button -ne 0) 'Missing update button'
    $frame=New-Object 'Probe+RECT'
    $pill=New-Object 'Probe+RECT'
    [void][Probe]::GetWindowRect($owner,[ref]$frame)
    [void][Probe]::GetWindowRect($button,[ref]$pill)
    Write-Host "Frame $(Get-RivetRect $owner) badge $(Get-RivetRect $button)"
    $scale=($pill.r-$pill.x)/112
    $gap=($frame.r-$pill.r)/$scale
    if([Probe]::IsZoomed($owner)){Assert-Result ($pill.y -ge $frame.y+8*$scale) 'Clipped maximised badge'}
    Assert-Result ($gap -ge 135 -and $gap -lt 185 -and $pill.y -ge $frame.y -and $pill.b -le $frame.y+50*$scale) 'Badge outside the caption'
    return $button
}
function Start-UpdateTest {
    $saved=$env:RIVET_QA_UPDATES
    try {
        $env:RIVET_QA_UPDATES=$small
        $script:procR=Start-Process -FilePath "$base\rivet.exe" -ArgumentList '--ignored update_review_fixture --test-threads=1' -WindowStyle Hidden -PassThru
    } finally { $env:RIVET_QA_UPDATES=$saved }
    for($i=0;$i -lt 80;$i++){
        $script:h=[Probe]::Find($procR.Id,0)
        if($h -ne 0 -or $procR.HasExited){break}
        Start-Sleep -Milliseconds 50
    }
    Assert-Result ($h -ne 0) 'No fixture window. Supply the cargo test executable.'
    [void][Probe]::ShowWindow($h,5)
    Start-Sleep -Milliseconds 700
}
Start-UpdateTest
[void][Probe]::MoveWindow($h,140,90,950,600,$true)
Start-Sleep -Milliseconds 250
$button=Assert-Badge $h
Assert-Result ([Probe]::Owned($h,'#32770') -eq 0) 'Unexpected automatic dialog'
[void][Probe]::ShowWindow($h,6)
Start-Sleep -Milliseconds 350
Assert-Result (![Probe]::IsWindowVisible($button)) 'Badge stayed visible when minimised'
[void][Probe]::ShowWindow($h,3)
Start-Sleep -Milliseconds 400
$button=Assert-Badge $h
[void][Probe]::ShowWindow($h,9)
Start-Sleep -Milliseconds 400
$button=Assert-Badge $h
[void][Probe]::PostMessage($button,513,1,655370)
[void][Probe]::PostMessage($button,514,0,655370)
Start-Sleep -Milliseconds 450
$dlg=[Probe]::Owned($h,'#32770')
Assert-Result ($dlg -ne 0) 'Click failed'
try {
    Assert-Result ([Probe]::Text([Probe]::GetDlgItem($dlg,211)) -like 'Rivet v* is available') 'Incorrect heading'
    Assert-Result ([Probe]::Text([Probe]::GetDlgItem($dlg,214)) -like '*Navigation*') 'No release notes'
    Assert-Result ([Probe]::IsWindowEnabled([Probe]::GetDlgItem($dlg,217))) 'Missing download action'
    Assert-Result ([Probe]::IsWindowEnabled([Probe]::GetDlgItem($dlg,216))) 'Missing release link'
} finally { Send-RivetCmd $dlg 2 }
Send-RivetCmd $h 40
Start-Sleep -Milliseconds 400
$other=[Probe]::Find($procR.Id,$h)
Assert-Result ($other -ne 0) 'No secondary window'
$null=Assert-Badge $other
[void][Probe]::PostMessage($other,16,0,0)
Start-Sleep -Milliseconds 300
Send-RivetCmd $h 66
$dlg=[Probe]::Dialog($procR.Id)
Assert-Result ($dlg -ne 0) 'Missing User Preferences'
$auto=[Probe]::GetDlgItem($dlg,127)
Assert-Result ([Probe]::SendMessage($auto,240,0,0) -eq 1) 'Checks disabled by default'
[void][Probe]::SendMessage($auto,245,0,0)
Send-RivetCmd $dlg 1
Close-RivetTest
Start-UpdateTest
Assert-Result ([Probe]::Owned($h,'Button') -eq 0) 'Opt-out lost on restart'
Send-RivetCmd $h 69
Start-Sleep -Milliseconds 350
$dlg=[Probe]::Owned($h,'#32770')
Assert-Result ($dlg -ne 0) 'No manual check'
try {
    Assert-Result ([Probe]::Text([Probe]::GetDlgItem($dlg,211)) -like '*is available') 'Manual check failed'
} finally { Send-RivetCmd $dlg 2 }
Close-RivetTest
'Update notification, review, secondary window, opt-out and manual check passed'
