#Requires -Version 7.2
# SPDX-License-Identifier: MPL-2.0
# Local packaging only. No tagging, publication or uploads.
param([Parameter(Mandatory)][string]$NotesFile,[string]$Output)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot -Parent
. "$PSScriptRoot\signing-common.ps1"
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
    & "$PSScriptRoot\Rivet-Notices.ps1" -Check
    cargo test --locked --quiet
    if($LASTEXITCODE){throw 'Tests failed.'}
    $target='x86_64-pc-windows-gnullvm'
    $build=cargo build --target $target --release --locked --message-format=json | ConvertFrom-Json | Where-Object {$_.target.name -eq 'rivet' -and $_.executable}
    if($LASTEXITCODE -or !$build.executable){throw 'Release build failed.'}
    if((Get-SourceCommit) -cne $commit){throw 'Source changed during build.'}
    $version=(Get-Item -LiteralPath $build.executable).VersionInfo.ProductVersion
    if(!$Output){$Output=Join-Path $root "dist\Rivet-$version"}
    if(Test-Path -LiteralPath $Output){throw 'Choose a new output directory to preserve previous packages.'}
    $folder=(New-Item -ItemType Directory -Path $Output).FullName
    Copy-Item -LiteralPath $build.executable -Destination "$folder\Rivet.exe"
    Write-RivetPackage $folder $commit $notes
    $env:RIVET_VERIFY_EXE="$folder\Rivet.exe"
    cargo test --locked signed_build -- --ignored
    if($LASTEXITCODE){throw 'Native signature verification failed.'}
    & "$root\tests\icon.ps1" -Exe $env:RIVET_VERIFY_EXE
    "Verified local package for $commit in $folder"
} finally {$env:RIVET_VERIFY_EXE=$saved; Pop-Location}
