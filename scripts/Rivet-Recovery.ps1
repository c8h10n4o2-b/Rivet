#Requires -Version 7.2
# SPDX-License-Identifier: MPL-2.0
# Only encrypted backups leave memory. Pending passwords are user-protected
# until verified in a separate vault. A recovery never replaces a live key.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('Prepare','Test','Restore','Store')][string]$Action,
    [switch]$ReleaseOnly,
    [string]$Directory,
    [string]$Destination,
    [string]$Bitwarden,
    [uri]$Server
)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot -Parent
. "$PSScriptRoot\signing-common.ps1"
if(!$Directory){$Directory=Join-Path $vault 'recovery'}
$roles=if($ReleaseOnly){'release'}else{'release','root'}
if($Action -eq 'Prepare'){
    [void][IO.Directory]::CreateDirectory($Directory)
    if(!$ReleaseOnly -and (Test-Path -LiteralPath "$root\src\root-public.bin")){throw 'Root already initialised. Refusing to replace it.'}
    foreach($role in $roles){
        if(Test-Path -LiteralPath "$Directory\$role.p8e"){throw 'Backup already exists. Refusing to replace it.'}
        if(Test-Path -LiteralPath "$vault\$role.pending.dpapi"){throw 'Password already staged.'}
    }
    foreach($role in $roles){
        $key=if($role -eq 'release'){Open-ReleaseKey}else{[Security.Cryptography.ECDsaCng]::new(256)}
        $random=[Security.Cryptography.RandomNumberGenerator]::GetBytes(32)
        $password=[Text.Encoding]::ASCII.GetBytes([Convert]::ToBase64String($random))
        [Array]::Clear($random)
        try {
            $pbe=[Security.Cryptography.PbeParameters]::new('Aes256Cbc','SHA256',600000)
            $encrypted=$key.ExportEncryptedPkcs8PrivateKey($password,$pbe)
            $sealed=[Security.Cryptography.ProtectedData]::Protect($password,$null,$scope)
            $pub=$key.Key.Export($format)
            if($role -eq 'release'){Assert-PublicKey $key "$root\src\release-public.bin"}
            Write-NewFile "$vault\$role.pending.dpapi" $sealed
            Write-NewFile "$Directory\$role.p8e" $encrypted
            Write-NewFile "$Directory\$role-public.bin" $pub
            if($role -eq 'root'){Write-NewFile "$root\src\root-public.bin" $pub}
        } finally { [Array]::Clear($password);$key.Dispose() }
        $test=Open-Backup $role $Directory -Pending
        $test.Dispose()
        Write-Host "Verified encrypted $role key and signing challenge."
    }
    return
}
if($Action -eq 'Store'){
    if(!$Bitwarden -or !$env:BW_SESSION -or !$Server -or $Server.Scheme -ne 'https'){throw 'An unlocked Bitwarden CLI session and HTTPS server are required.'}
    $status=& $Bitwarden status --nointeraction 2>$null | ConvertFrom-Json
    if($LASTEXITCODE -or $status.serverUrl.TrimEnd('/') -cne $Server.AbsoluteUri.TrimEnd('/') -or $status.status -ne 'unlocked'){throw 'Unexpected vault or locked session.'}
    foreach($role in $roles){
        $pending="$vault\$role.pending.dpapi"
        $marker="$vault\$role.stored"
        if(!(Test-Path -LiteralPath $pending)){
            if(Test-Path -LiteralPath $marker){continue}
            throw "No staged $role recovery password."
        }
        $key=Open-Backup $role $Directory -Pending
        $key.Dispose()
        $fingerprint=(Get-FileHash "$root\src\$role-public.bin").Hash
        $name="Project Rivet - $role key recovery ($($fingerprint.Substring(0,12)))"
        $password=Read-Pending $role
        try {
            $value=[Text.Encoding]::ASCII.GetString($password)
            $idFile="$vault\$role.vault-id"
            if(!(Test-Path -LiteralPath $idFile)){
                $entry=@{type=1;name=$name;login=@{username="Rivet $role";password=$value;uris=@()};notes="Password for the encrypted $role.p8e recovery file. Public key SHA-256 $fingerprint"}
                $encoded=[Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes(($entry|ConvertTo-Json -Compress -Depth 6)))
                $created=$encoded | & $Bitwarden create item --nointeraction 2>$null
                if($LASTEXITCODE){throw 'Vault entry creation failed.'}
                $id=($created|ConvertFrom-Json).id
                if(!$id -or ![guid]::TryParse($id,[ref]([guid]::Empty))){throw 'No item ID returned.'}
                Write-NewFile $idFile ([Text.Encoding]::ASCII.GetBytes($id))
            }
            $id=[guid]::Parse([IO.File]::ReadAllText($idFile))
            & $Bitwarden sync --nointeraction *> $null
            if($LASTEXITCODE){throw 'Sync failed.'}
            $item=& $Bitwarden get item $id --nointeraction 2>$null | ConvertFrom-Json
            if($LASTEXITCODE -or $item.name -cne $name -or $item.login.password -cne $value){throw 'Vault read-back failed.'}
            if(!(Test-Path -LiteralPath $marker)){Write-NewFile $marker ([Text.Encoding]::ASCII.GetBytes($fingerprint))}
            if([IO.File]::ReadAllText($marker) -cne $fingerprint){throw 'Vault marker mismatch.'}
            Remove-Item -LiteralPath $pending -ErrorAction Stop
            Write-Host "Verified $name in the vault."
        } finally { [Array]::Clear($password);$encoded=$entry=$created=$item=$value=$null }
    }
    return
}
foreach($role in $roles){
    if($Action -eq 'Restore' -and $role -eq 'root'){continue}
    $key=Open-Backup $role $Directory
    try {
        if($Action -eq 'Restore'){
            if(!$Destination){$Destination=$vault}
            [void][IO.Directory]::CreateDirectory($Destination)
            $raw=$key.ExportPkcs8PrivateKey()
            try {Write-NewFile "$Destination\release.dpapi" ([Security.Cryptography.ProtectedData]::Protect($raw,$null,$scope))}
            finally {[Array]::Clear($raw)}
        }
        Write-Host "Verified $role key."
    } finally {$key.Dispose()}
}
