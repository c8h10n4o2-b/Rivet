# SPDX-License-Identifier: MPL-2.0
# Run through tests/qualify.ps1 -LaunchOnly. Never change the user's folder associations.
function Assert-RivetTabs([int]$Count,[string]$Address) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $n=[int][Probe]::SendMessage([Probe]::GetDlgItem($h,23),4868,0,0)
        $active=[int][Probe]::SendMessage([Probe]::GetDlgItem($h,23),4875,0,0)
        $actual=[Probe]::Text([Probe]::GetDlgItem($h,21))
        if($n -eq $Count -and $active -eq ($Count-1) -and $actual -eq $Address -and ![Probe]::IsIconic($h)){break}
        Start-Sleep -Milliseconds 20
    } while($timer.ElapsedMilliseconds -lt 3000)
    Assert-Result ($n -eq $Count -and $actual -eq $Address) "Expected $Count tabs at $Address, got $n at $actual"
    Assert-Result ($active -eq ($Count-1)) "Wrong active tab $active"
    Assert-Result (![Probe]::IsIconic($h)) 'Window stayed minimised'
    Assert-Result ([Probe]::Find($procR.Id,$h) -eq 0) 'Extra window in primary process'
}
function Open-RivetTab([string]$Argument) {
    $p=Start-Process -FilePath "$base\rivet.exe" -ArgumentList ('--portable "' + $Argument + '"') -PassThru -WindowStyle Hidden
    if(!$p.WaitForExit(5200)){
        $other=[Probe]::Find($p.Id,0)
        if($other -ne 0){[void][Probe]::PostMessage($other,16,0,0)}
        if(!$p.WaitForExit(2000) -and $p.Path -eq "$base\rivet.exe"){$p.Kill()}
        throw "Launch created another instance for $Argument"
    }
    Assert-Result ($p.ExitCode -eq 0) "Forwarder exited with $($p.ExitCode)"
}
$folder=(New-Item -ItemType Directory -Path "$base\Desktop folder Ω").FullName
Start-RivetTest '--this-pc'
Assert-RivetTabs 1 'This PC'
Close-RivetTest
Start-RivetTest $small
Assert-RivetTabs 1 $small
[void][Probe]::ShowWindow($h,6)
Open-RivetTab ($folder + '\.')
Assert-RivetTabs 2 $folder
Open-RivetTab '--this-pc'
Assert-RivetTabs 3 'This PC'
Open-RivetTab '--this-pc'
Assert-RivetTabs 4 'This PC'
$timer=[Diagnostics.Stopwatch]::StartNew()
while([Probe]::Text($bar) -notmatch 'This PC' -and $timer.ElapsedMilliseconds -lt 5000){Start-Sleep -Milliseconds 25}
$list=[Probe]::GetDlgItem($h,24)
$drives=[int][Probe]::SendMessage($list,4100,0,0)
Assert-Result ($drives -gt 0 -and [Probe]::Text($bar) -match 'This PC') 'Drive list missing'
Assert-Result (![Probe]::IsWindowEnabled([Probe]::GetDlgItem($h,15))) 'Recursive search available at This PC'
Send-RivetCmd $h 12
Assert-RivetTabs 4 'This PC'
Send-RivetCmd $h 56
Assert-Result (![Probe]::IsWindowVisible([Probe]::GetDlgItem($h,28))) 'New folder allowed in This PC'
Open-RivetTab $large
Assert-RivetTabs 5 $large
Close-RivetTest
Start-RivetTest '--this-pc'
Assert-RivetTabs 6 'This PC'
Close-RivetTest
Start-RivetTest ''
Assert-RivetTabs 6 'This PC'
Send-RivetCmd $h 18
Assert-RivetTabs 5 $large
Close-RivetTest
"Verified external folder, minimised window, repeated Win+E target, $drives drive(s), tab restore and cold launch."
