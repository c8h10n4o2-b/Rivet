#Requires -Version 7.2
# SPDX-License-Identifier: MPL-2.0
# Wrap the verified executable without modifying the updater's signed assets.
param(
    [Parameter(Mandatory)][string]$Package,
    [Parameter(Mandatory)][string]$Icon,
    [string]$Compiler='ISCC.exe',
    [ValidatePattern('^[0-9a-fA-F]{40}$')][string]$CertificateThumbprint
)
$ErrorActionPreference='Stop'
. "$PSScriptRoot\authenticode.ps1"
$root=Split-Path $PSScriptRoot -Parent
$folder=(Get-Item -LiteralPath $Package).FullName
$exe=Get-Item -LiteralPath "$folder\Rivet.exe"
$iconFile=(Get-Item -LiteralPath $Icon).FullName
$setup="$folder\RivetSetup.exe"
$checksums="$folder\SHA256SUMS.txt"
if((Test-Path -LiteralPath $setup) -or (Select-String -LiteralPath $checksums -SimpleMatch 'RivetSetup.exe')){
    throw 'Choose a fresh release package to preserve the previous installer.'
}
& "$PSScriptRoot\sign-release.ps1" -Exe $exe.FullName -VerifyOnly
$version=$exe.VersionInfo.ProductVersion
$manifest=Get-Content -LiteralPath "$folder\Rivet-manifest.json" -Raw | ConvertFrom-Json
if($manifest.tag -cne "v$version" -or $manifest.sha256 -ne (Get-FileHash -LiteralPath $exe.FullName).Hash){
    throw 'The installer payload does not match the release manifest.'
}
$options=@('--no-ide-signtools','--quiet',"--define=IconFile=$iconFile","--define=Payload=$($exe.FullName)")
$signed=$PSBoundParameters.ContainsKey('CertificateThumbprint')
if($signed){
    $signer=Get-RivetSigner $CertificateThumbprint
    Assert-RivetPublisher $signer $exe.FullName
}
$script="$PSScriptRoot\Rivet.iss"
$lab=(New-Item -ItemType Directory -Path "$root\target\setup-$([guid]::NewGuid().ToString('N'))").FullName
& $Compiler @options "--output-dir=$lab" "--define=Version=$version" --define=SmokeTest $script
if($LASTEXITCODE){throw 'Test installer compilation failed.'}
& "$root\tests\installer.ps1" -Lab $lab -ExpectedHash $manifest.sha256

if($signed){
    # Inno signs the uninstaller and Setup, including temporary Setup copies.
    $command='$q'+$signer.Tool.Replace('$','$$')+'$q '+($signer.Arguments -join ' ')+' $f'
    $options+=@('--define=SignWindows',"--signtool=RivetPublisher=$command")
}
& $Compiler @options "--output-dir=$folder" "--define=Version=$version" $script
if($LASTEXITCODE){throw 'Rivet Setup compilation failed.'}
if($signed){Assert-RivetPublisher $signer $setup}
if((Get-Item -LiteralPath $setup).VersionInfo.FileVersionRaw -ne [version]"$version.0"){
    throw 'Unexpected installer version.'
}
$digest=(Get-FileHash -LiteralPath $setup).Hash.ToLowerInvariant()
[IO.File]::AppendAllText($checksums,"$digest  RivetSetup.exe"+[Environment]::NewLine)
"Built $setup (SHA-256 $digest)"
