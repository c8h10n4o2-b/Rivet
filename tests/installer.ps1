#Requires -Version 7.2
# SPDX-License-Identifier: MPL-2.0
# Run only the isolated build. Its program and shortcut folders are under {src}.
param([Parameter(Mandatory)][string]$Lab,[Parameter(Mandatory)][string]$ExpectedHash)
$ErrorActionPreference='Stop'
$app="$Lab\Programs\Rivet"
$exe="$app\Rivet.exe"
$helper="$app\RivetShortcut.exe"
$start="$Lab\Start\Rivet.lnk"
$desktop="$Lab\Desktop\Rivet.lnk"
$setup="$Lab\TestSetup.exe"
function Invoke-SetupTest($File,$Name,$Options='',[switch]$Reject) {
    $log="$Lab\$Name.log"
    $arguments="/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /LOG=""$log"" $Options"
    $process=Start-Process -FilePath $File -ArgumentList $arguments -WindowStyle Hidden -PassThru -Wait
    if(($process.ExitCode -ne 0) -ne $Reject.IsPresent){throw "Unexpected exit $($process.ExitCode). See $log"}
}
function Assert-Installed {
    if((Get-FileHash -LiteralPath $exe).Hash -ne $ExpectedHash){throw 'Installed binary differs from signed release.'}
    if((Get-FileHash -LiteralPath $helper).Hash -ne $ExpectedHash){throw 'Shortcut helper differs from signed release.'}
    if($shell.CreateShortcut($start).TargetPath -ne $exe){throw 'Wrong Start menu shortcut.'}
}
$shell=New-Object -ComObject WScript.Shell
Invoke-SetupTest $setup 'install'
Assert-Installed
function Assert-Actions($Name,$Expected) {
    $requests=Select-String -LiteralPath "$Lab\$Name.log" -Pattern 'Rivet integration request: ([\w-]+)' |
        ForEach-Object { $_.Matches[0].Groups[1].Value }
    if(($requests -join ',') -cne $Expected){ throw "Wrong integration choices for $Name." }
}
Assert-Actions 'install' ''
# The isolated copy has no installation or sign-in entry. It must refuse to listen.
$probe=Start-Process -FilePath $helper -ArgumentList '--rivet-win-e' -PassThru -WindowStyle Hidden
if(!$probe.WaitForExit(5000)){
    $probe.Kill()
    throw 'Unregistered shortcut helper failed to exit.'
}
if($probe.ExitCode -ne 1){throw 'Unexpected exit code from unregistered shortcut helper.'}
if(Test-Path -LiteralPath $desktop){throw 'Desktop shortcut must be opt-in.'}
[IO.File]::WriteAllText("$app\keep.txt",'user data')
Invoke-SetupTest $setup 'folders' '/TASKS=folders'
Assert-Actions 'folders' 'folders'
Invoke-SetupTest $setup 'hotkey' '/TASKS=wine'
Assert-Actions 'hotkey' 'win-e'
Invoke-SetupTest $setup 'reinstall' '/TASKS=desktopicon,folders,wine'
Assert-Actions 'reinstall' 'folders,win-e'
Assert-Installed
if($shell.CreateShortcut($desktop).TargetPath -ne $exe){throw 'Wrong desktop shortcut.'}
Invoke-SetupTest $setup 'upgrade'
Assert-Actions 'upgrade' ''
[IO.File]::WriteAllText("$app\Rivet.portable",'')
Invoke-SetupTest $setup 'portable' -Reject
Assert-Installed
Remove-Item -LiteralPath "$app\Rivet.portable"
# Simulate a newer program installed by the in-app updater.
Copy-Item -LiteralPath "$env:SystemRoot\System32\whoami.exe" -Destination $exe -Force
$newer=(Get-FileHash -LiteralPath $exe).Hash
Invoke-SetupTest $setup 'downgrade' -Reject
if((Get-FileHash -LiteralPath $exe).Hash -ne $newer){throw 'Setup overwrote a newer version.'}
Invoke-SetupTest "$app\unins000.exe" 'uninstall'
foreach($file in $exe,$helper,$start,$desktop){
    if(Test-Path -LiteralPath $file){throw "Uninstall left $file behind."}
}
if([IO.File]::ReadAllText("$app\keep.txt") -cne 'user data'){throw 'Uninstall changed unrelated files.'}
Remove-Item -LiteralPath $setup,"$app\keep.txt"
"Verified isolated installation, shortcuts, reinstall, portable and downgrade guards, and uninstall. Logs in $Lab"
