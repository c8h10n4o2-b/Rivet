#Requires -Version 7.2
# SPDX-License-Identifier: MPL-2.0
# Run with the encrypted root backup on a trusted maintainer system.
[CmdletBinding()]
param([switch]$Bootstrap,[string]$Directory,[string]$Output,[string]$ReleasePublic,[ValidateRange(1,366)][int]$Days=365)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot -Parent
. "$PSScriptRoot\signing-common.ps1"
if(!$Directory){$Directory=Join-Path $vault 'recovery'}
if(!$ReleasePublic){$ReleasePublic=Join-Path $root 'src\release-public.bin'}
$previous=Join-Path $root 'trust'
$version=1
if($Bootstrap){
    if(Test-Path "$previous\Rivet-trust.json"){throw 'Trust already established.'}
    if(!$Output){$Output=$previous}
} else {
    if(!$Output){throw 'Specify a fresh destination to review before replacing the trust record.'}
    $old=[IO.File]::ReadAllBytes("$previous\Rivet-trust.json")
    Assert-Record "$root\src\root-public.bin" 'trust' $old ([IO.File]::ReadAllBytes("$previous\Rivet-trust.sig"))
    $version=1+[long]([Text.Encoding]::UTF8.GetString($old)|ConvertFrom-Json).epoch
}
$pub=[IO.File]::ReadAllBytes($ReleasePublic)
$check=[Security.Cryptography.CngKey]::Import($pub,$format)
try {if($check.Algorithm.Algorithm -ne 'ECDSA_P256'){throw 'Expected a P-256 release key.'}} finally {$check.Dispose()}
$now=[DateTimeOffset]::UtcNow
$record=[ordered]@{schema=1;repository='c8h10n4o2-b/Rivet';epoch=$version;issued=$now.ToUnixTimeSeconds();expires=$now.AddDays($Days).ToUnixTimeSeconds();key=[Convert]::ToHexString($pub)}
$bytes=[Text.Encoding]::UTF8.GetBytes(($record|ConvertTo-Json -Compress))
$key=Open-Backup 'root' $Directory -Pending:$Bootstrap
try {$signature=Sign-Record $key 'trust' $bytes} finally {$key.Dispose()}
Assert-Record "$root\src\root-public.bin" 'trust' $bytes $signature
[void][IO.Directory]::CreateDirectory($Output)
Write-NewFile "$Output\Rivet-trust.json" $bytes
Write-NewFile "$Output\Rivet-trust.sig" $signature
"Signed trust epoch $version, valid through $($now.AddDays($Days).ToString('u'))"
