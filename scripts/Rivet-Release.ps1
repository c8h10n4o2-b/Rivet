#Requires -Version 7.2
# SPDX-License-Identifier: MPL-2.0
# Local packaging only. No tagging, publication or uploads.
param(
    [Parameter(Mandatory)][string]$NotesFile,
    [string]$Output,
    [string]$Compiler='ISCC.exe',
    [ValidatePattern('^[0-9a-fA-F]{40}$')][string]$CertificateThumbprint
)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot -Parent
. "$PSScriptRoot\signing-common.ps1"
. "$PSScriptRoot\authenticode.ps1"
$publisher=@{}
if($PSBoundParameters.ContainsKey('CertificateThumbprint')){
    $signer=Get-RivetSigner $CertificateThumbprint
    $publisher.CertificateThumbprint=$signer.Thumbprint
} else {
    Write-Warning 'No Windows publisher selected. SmartScreen may flag these downloads as unrecognised.'
}
$notes=[IO.File]::ReadAllText((Resolve-Path -LiteralPath $NotesFile).Path)
function Get-SourceCommit {
    $head=git rev-parse HEAD
    if($LASTEXITCODE -or !$head){throw 'Cannot determine source commit.'}
    $dirty=git status --porcelain
    if($LASTEXITCODE -or $dirty){throw 'Commit or set aside outstanding changes before packaging.'}
    return $head
}
Push-Location $root
$saved=$env:RIVET_VERIFY_EXE
try {
    $commit=Get-SourceCommit
    $Compiler=(Get-Command $Compiler -CommandType Application -ErrorAction Stop).Source
    & "$PSScriptRoot\Rivet-Notices.ps1" -Check
    cargo test --locked --quiet
    if($LASTEXITCODE){throw 'Tests failed.'}
    $target='x86_64-pc-windows-gnullvm'
    $events=cargo build --target $target --release --locked --message-format=json | ConvertFrom-Json
    if($LASTEXITCODE){throw 'Release build failed.'}
    $build=$events | Where-Object {$_.target.name -eq 'rivet' -and $_.executable}
    $resources=$events | Where-Object {$_.reason -eq 'build-script-executed' -and $_.package_id -eq $build.package_id}
    if(!$build.executable -or !$resources.out_dir){throw 'Missing Rivet binary or build resources.'}
    $icon=Join-Path $resources.out_dir 'rivet.ico'
    if((Get-SourceCommit) -cne $commit){throw 'Source changed during build.'}
    $version=(Get-Item -LiteralPath $build.executable).VersionInfo.ProductVersion
    if(!$Output){$Output=Join-Path $root "dist\Rivet-$version"}
    if(Test-Path -LiteralPath $Output){throw 'Choose a new output directory to preserve previous packages.'}
    $folder=(New-Item -ItemType Directory -Path $Output).FullName
    Copy-Item -LiteralPath $build.executable -Destination "$folder\Rivet.exe"
    # Authenticode changes the bytes covered by the updater's detached signature.
    if($publisher.Count){
        $arguments=$signer.Arguments
        & $signer.Tool @arguments "$folder\Rivet.exe"
        if($LASTEXITCODE){throw 'Windows application signing failed.'}
        Assert-RivetPublisher $signer "$folder\Rivet.exe"
    }
    Write-RivetPackage $folder $commit $notes
    $env:RIVET_VERIFY_EXE="$folder\Rivet.exe"
    cargo test --locked signed_build -- --ignored
    if($LASTEXITCODE){throw 'Native signature verification failed.'}
    & "$root\tests\icon.ps1" -Exe $env:RIVET_VERIFY_EXE
    & "$PSScriptRoot\Rivet-Installer.ps1" -Package $folder -Icon $icon -Compiler $Compiler @publisher
    if((Get-SourceCommit) -cne $commit){throw 'Source changed during packaging.'}
    "Verified local package for $commit in $folder"
} finally {$env:RIVET_VERIFY_EXE=$saved; Pop-Location}
