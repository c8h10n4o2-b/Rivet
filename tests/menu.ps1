# SPDX-License-Identifier: MPL-2.0
# Run via qualify.ps1 -MenuOnly. Extraction is limited to the disposable ZIP.
function Read-RivetMenu($popup) {
    $menu=[Probe]::SendMessage($popup,0x1e1,0,0)
    $count=[Probe]::GetMenuItemCount($menu)
    Assert-Result ($count -gt 0) 'Missing menu items'
    for($i=0;$i -lt $count;$i++){
        $s=[Text.StringBuilder]::new(512)
        [void][Probe]::GetMenuString($menu,$i,$s,512,0x400)
        [pscustomobject]@{Index=$i;Label=$s.ToString().Replace('&','');Sub=[Probe]::GetSubMenu($menu,$i);State=[Probe]::GetMenuState($menu,$i,0x400)}
    }
}
function Select-RivetMenuItem($popup,$item){
    [void][Probe]::PostMessage($h,256,36,0)
    Start-Sleep -Milliseconds 100
    for($n=0;$n -le $item.Index;$n++){
        $current=Read-RivetMenu $popup | Where-Object { $_.State -band 0x80 }
        if($current.Index -eq $item.Index -and $current.Label -ceq $item.Label){ return }
        [void][Probe]::PostMessage($h,256,40,0)
        Start-Sleep -Milliseconds 60
    }
    throw "Failed to select $($item.Label)"
}
function Open-RivetMenu {
    Send-RivetCmd $h 60
    [void][Probe]::PostMessage([Probe]::GetDlgItem($h,24),256,93,0)
    $popup=Wait-RivetPopup 0
    $items=@(Read-RivetMenu $popup)
    Write-Host ($items.Label -join ' | ')
    Assert-Result ($items.Count -gt 4 -and ($items.Label -match '^Copy path').Count) 'Missing shell or Rivet commands'
    $items
}
function Close-RivetMenu {
    [void][Probe]::PostMessage($h,31,0,0)
    Start-Sleep -Milliseconds 200
    Assert-Result ([Probe]::Popup($procR.Id,0) -eq 0) 'Menu stayed open'
}
[IO.File]::WriteAllText("$large\test.txt",'fixture')
[IO.Compression.ZipFile]::CreateFromDirectory($large,"$small\Rivet QA.zip")
Start-RivetTest $small
Send-RivetCmd $h 105
$list=[Probe]::GetDlgItem($h,24)
function Send-RivetRightClick([int]$y){
    $point=($y -shl 16) -bor 54
    [void][Probe]::PostMessage($list,0x204,2,$point)
    [void][Probe]::PostMessage($list,0x205,0,$point)
    Read-RivetMenu (Wait-RivetPopup 0)
}
$header=[Probe]::SendMessage($list,0x101f,0,0)
$rect=New-Object 'Probe+RECT'
[void][Probe]::GetWindowRect($header,[ref]$rect)
$clicked=@(Send-RivetRightClick ($rect.b-$rect.y+8))
Assert-Result ($clicked.Label -match '^Copy path' -and $clicked.Count -gt 4) 'Right-click did not select the ZIP'
Close-RivetMenu
$empty=@(Send-RivetRightClick ($rect.b-$rect.y+110))
Assert-Result ($empty.Label -match '^New folder' -and !($empty.Label -match '^Copy path')) 'Background targeted a stale selection'
Close-RivetMenu
$items=@(Open-RivetMenu)
Assert-Result (!($items.Label -match 'new Rivet tab|Open folder in new tab')) 'Folder action on archive'
$zip=$items | Where-Object {$_.Label -match '7-Zip' -and $_.Sub -ne 0} | Select-Object -First 1
if($zip){
    $parent=[Probe]::Popup($procR.Id,0)
    Select-RivetMenuItem $parent $zip
    [void][Probe]::PostMessage($h,256,39,0)
    $child=Wait-RivetPopup $parent
    $children=@(Read-RivetMenu $child)
    Write-Host ($children.Label -join ' | ')
    Assert-Result ($children.Count -gt 1) 'Empty 7-Zip submenu'
    $extract=$children | Where-Object Label -CEQ 'Extract Here' | Select-Object -First 1
    if($extract){
        Select-RivetMenuItem $child $extract
        [void][Probe]::PostMessage($h,256,13,0)
        $timer=[Diagnostics.Stopwatch]::StartNew()
        while(!(Test-Path "$small\test.txt") -and $timer.ElapsedMilliseconds -lt 8000){Start-Sleep -Milliseconds 100}
        Assert-Result ([IO.File]::ReadAllText("$small\test.txt") -ceq 'fixture') 'Incorrect extracted contents'
        Write-Host 'Verified 7-Zip Extract Here'
    }
}
Close-RivetMenu
[IO.File]::Copy("$small\Rivet QA.zip","$small\Second.zip")
Send-RivetCmd $h 13
$items=@(Open-RivetMenu)
Assert-Result ($items.Label -match 'Rename selection in Rivet') 'Missing multi-selection menu'
Close-RivetMenu
Close-RivetTest
$folders=New-Item -ItemType Directory -Path "$base\Folders"
$null=New-Item -ItemType Directory -Path "$folders\Subfolder"
Start-RivetTest $folders.FullName
$items=@(Open-RivetMenu)
Assert-Result ($items.Label -contains 'Open in new Rivet tab') 'Missing Rivet tab command'
Close-RivetMenu
Close-RivetTest
