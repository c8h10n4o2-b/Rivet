#Requires -Version 7.2
# SPDX-License-Identifier: MPL-2.0
# Run on the Windows release toolchain. No network calls or signing credentials.
param([switch]$Check, [string]$Mingw)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot -Parent
if(!$Mingw){$Mingw=Split-Path (Split-Path (Get-Command windres.exe).Source)}
function Read-Notice([string]$File) {
    $text=[IO.File]::ReadAllText($File,[Text.UTF8Encoding]::new($false,$true))
    return ($text.ReplaceLineEndings([string][char]10) -replace '(?m)[ \t]+$','').TrimEnd()
}
$meta=cargo metadata --manifest-path "$root\Cargo.toml" --offline --locked --format-version 1 --filter-platform x86_64-pc-windows-gnullvm | ConvertFrom-Json
if($LASTEXITCODE){throw 'Cannot read the locked dependency graph.'}
$groups=[ordered]@{}
foreach($p in ($meta.packages | Sort-Object name,version)) {
    if($p.id -eq $meta.resolve.root){continue}
    if($p.license -notin 'MIT','MIT OR Apache-2.0','Unlicense OR MIT','(MIT OR Apache-2.0) AND Unicode-3.0'){
        throw "Review licence for $($p.name) before releasing."
    }
    $directory=Split-Path $p.manifest_path
    $files=@('LICENSE-MIT')
    if($p.license -match 'Unicode-3.0'){$files+='LICENSE-UNICODE'}
    foreach($file in $files){
        $notice=Read-Notice "$directory\$file"
        if(!$groups.Contains($notice)){$groups[$notice]=@()}
        $groups[$notice]+="$($p.name) $($p.version)"
    }
}
$sysroot=rustc --print sysroot
if($LASTEXITCODE){throw 'Cannot find the Rust toolchain.'}
$rust="$sysroot\share\doc\rust\licenses"
$runtime="$Mingw\x86_64-w64-mingw32\share\mingw32"
$sections=@(
    'Third-party notices for Rivet | Windows x64'
    'The following terms apply to the listed components. The Cargo inventory includes build-time dependencies. Where the crate offers a choice, this distribution uses MIT. Unicode terms also apply where indicated.'
    foreach($notice in $groups.Keys) {
        ($groups[$notice] -join ', ') + [Environment]::NewLine + [Environment]::NewLine + $notice
    }
    "Rust standard library | $(rustc --version)"
    'Copyright The Rust Project Developers (https://thanks.rust-lang.org)
Copyright 2014 Alex Crichton (backtrace)
Copyright 2019 The Crossbeam Project Developers (mpmc)
Copyright 2003-2019 University of Illinois at Urbana-Champaign (LLVM components)'
    (Read-Notice "$rust\MIT.txt").Replace('<year> <copyright holders>','The Rust Project Developers')
    (Read-Notice "$rust\Unicode-3.0.txt")
    (Read-Notice "$runtime\COPYING.MinGW-w64-runtime.txt")
    'MinGW-w64 winpthreads'
    (Read-Notice "$runtime\COPYING.winpthreads.txt")
    (Read-Notice "$Mingw\LICENSE.TXT")
)
$lf=[string][char]10
$result=($sections -join ($lf+$lf)).ReplaceLineEndings($lf)+$lf
$path=Join-Path $root 'THIRD-PARTY-NOTICES.txt'
if($Check){
    if((Read-Notice $path) -cne $result.TrimEnd()){throw 'Notices are stale. Regenerate and review THIRD-PARTY-NOTICES.txt.'}
}else{
    [IO.File]::WriteAllText($path,$result)
}
Write-Host "Checked $($meta.packages.Count-1) locked dependencies and the Windows release runtime."
