#Requires -Version 7.2
# SPDX-License-Identifier: MPL-2.0
# Offline release signer. Only the public CNG blob belongs in source control.
[CmdletBinding(DefaultParameterSetName='Sign')]
param(
    [Parameter(Mandatory,ParameterSetName='Init')][switch]$Initialize,
    [Parameter(Mandatory,ParameterSetName='Sign')][string]$Exe,
    [Parameter(ParameterSetName='Sign')][switch]$VerifyOnly
)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot -Parent
$public=Join-Path $root 'src\release-public.bin'
$vault=Join-Path $root '.rivet-signing'
$secret=Join-Path $vault 'release.dpapi'
$scope=[Security.Cryptography.DataProtectionScope]::CurrentUser
$format=[Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob
$hash=[Security.Cryptography.HashAlgorithmName]::SHA256
$key=[Security.Cryptography.ECDsaCng]::new(256)
try {
    if($Initialize){
        if((Test-Path -LiteralPath $public) -or (Test-Path -LiteralPath $secret)){throw 'A signing key already exists. Refusing to rotate it.'}
        [void][IO.Directory]::CreateDirectory($vault)
        $raw=$key.ExportPkcs8PrivateKey()
        try { $sealed=[Security.Cryptography.ProtectedData]::Protect($raw,$null,$scope) }
        finally { [Array]::Clear($raw) }
        $stream=[IO.File]::Open($secret,'CreateNew','Write','None')
        try { $stream.Write($sealed) } finally { $stream.Dispose() }
        [IO.File]::WriteAllBytes($public,$key.Key.Export($format))
        'Initialised a Windows user-protected signing key.'
        return
    }
    $file=Get-Item -LiteralPath $Exe
    if($file.Name -ine 'Rivet.exe' -or $file.VersionInfo.ProductName -ne 'Rivet'){throw 'Expected a versioned Rivet.exe'}
    $version=$file.VersionInfo.ProductVersion
    if($version -cnotmatch '^\d+\.\d+\.\d+$'){throw 'Expected a stable product version'}
    $path=$file.FullName+'.sig'
    $data=[IO.File]::ReadAllBytes($file.FullName)
    $digest=[Security.Cryptography.SHA256]::HashData($data)
    [byte[]]$message=[Text.Encoding]::ASCII.GetBytes("Rivet/windows-x64/v1/v$version/")+$digest
    $pub=[Security.Cryptography.CngKey]::Import([IO.File]::ReadAllBytes($public),$format)
    $verifier=[Security.Cryptography.ECDsaCng]::new($pub)
    if($VerifyOnly){
        $sig=[IO.File]::ReadAllBytes($path)
    } else {
        $raw=[Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($secret),$null,$scope)
        try { $n=0; $key.ImportPkcs8PrivateKey($raw,[ref]$n) }
        finally { [Array]::Clear($raw) }
        $sig=$key.SignData($message,$hash)
    }
    if($sig.Length -ne 64 -or !$verifier.VerifyData($message,$sig,$hash)){throw 'Invalid Rivet release signature'}
    if(!$VerifyOnly){[IO.File]::WriteAllBytes($path,$sig)}
    "Verified Rivet v$version (SHA-256 $([Convert]::ToHexString($digest)))"
} finally {
    $key.Dispose()
    if($verifier){$verifier.Dispose()}
    if($pub){$pub.Dispose()}
}
