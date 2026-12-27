# SPDX-License-Identifier: MPL-2.0
# Build a disposable pair of genuine Windows apps, replacing only the network
# source in an isolated copy. Never use the real signing key in this fixture.
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot -Parent
$qa=Join-Path $root 'target\update-test'
$src=Join-Path $qa 'src'
$feed=Join-Path $qa 'feed'
New-Item -ItemType Directory -Force -Path $qa,$src,"$qa\scripts",$feed,"$qa\old" | Out-Null
foreach($f in 'build.rs','Cargo.toml','Cargo.lock','rivet.manifest.in','preferences.rc','LICENSE','THIRD-PARTY-NOTICES.txt'){Copy-Item -LiteralPath "$root\$f" -Destination $qa}
Copy-Item -Path "$root\src\*.rs" -Destination $src
foreach($folder in 'ui','office','ops','search','preview','media'){
    if(Test-Path -LiteralPath "$root\src\$folder"){Copy-Item -LiteralPath "$root\src\$folder" -Recurse -Force -Destination $src}
}
Copy-Item -Path "$root\scripts\*.ps1" -Destination "$qa\scripts"
if(!(Test-Path "$src\release-public.bin")){& "$qa\scripts\sign-release.ps1" -Initialize}
if((Get-FileHash "$src\release-public.bin").Hash -eq (Get-FileHash "$root\src\release-public.bin").Hash){throw 'Test requires a separate key'}
# Bootstrap an independent trust root and rotate the signer only in the fixture.
if(!(Test-Path "$src\root-public.bin")){
    & "$qa\scripts\Rivet-Recovery.ps1" Prepare
    & "$qa\scripts\Rivet-Trust.ps1" -Bootstrap
}
if((Get-FileHash "$src\root-public.bin").Hash -eq (Get-FileHash "$root\src\root-public.bin").Hash){throw 'Refusing production root'}
$rot=Join-Path $qa 'rotated'
New-Item -ItemType Directory -Force -Path "$rot\scripts","$rot\src" | Out-Null
Copy-Item -Path "$qa\scripts\*.ps1" -Destination "$rot\scripts"
Copy-Item -LiteralPath "$src\root-public.bin" -Destination "$rot\src"
if(!(Test-Path "$rot\src\release-public.bin")){& "$rot\scripts\sign-release.ps1" -Initialize}
& {
    # Supply only disposable fixture passwords to the ordinary recovery prompts.
    function Read-Host([string]$Prompt,[switch]$AsSecureString){
        $role=if($Prompt -like '*root recovery*'){'root'}else{'release'}
        $pw=[Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes("$qa\.rivet-signing\$role.pending.dpapi"),$null,'CurrentUser')
        try {ConvertTo-SecureString ([Text.Encoding]::ASCII.GetString($pw)) -AsPlainText -Force}
        finally {[Array]::Clear($pw)}
    }
    & "$qa\scripts\Rivet-Recovery.ps1" Test
    $restore=Join-Path $qa ('restore-'+[guid]::NewGuid())
    & "$qa\scripts\Rivet-Recovery.ps1" Restore -Destination $restore
    $restored=[Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes("$restore\release.dpapi"),$null,'CurrentUser')
    $testKey=[Security.Cryptography.ECDsaCng]::new(256)
    try {
        $n=0
        $testKey.ImportPkcs8PrivateKey($restored,[ref]$n)
        $identity=[Security.Cryptography.SHA256]::HashData($testKey.Key.Export([Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob))
        if([Convert]::ToHexString($identity) -ne (Get-FileHash "$src\release-public.bin").Hash){throw 'Recovery identity mismatch'}
    } finally {[Array]::Clear($restored);$testKey.Dispose()}
    if(!(Test-Path "$rot\trust\Rivet-trust.json")){
        & "$qa\scripts\Rivet-Trust.ps1" -Output "$rot\trust" -ReleasePublic "$rot\src\release-public.bin"
    }
}
$source=[IO.File]::ReadAllText("$src\updates.rs")
$mock=@"
    let Some(location)=std::env::var_os("RIVET_FIXTURE_FEED") else {return Err(NETWORK);};
    let feed=std::path::PathBuf::from(location);
    if !asset {return std::fs::read(feed.join("release.json")).map_err(|_|NETWORK);}
    if !progress(1){return Err(NETWORK);}
    std::thread::sleep(Duration::from_millis(300));
    let file=path.rsplit('/').next().unwrap();
    if limit>0 {return std::fs::read(feed.join(file)).map_err(|_|NETWORK);}
"@
$anchor='    let start = Instant::now();'
if(!$source.Contains($anchor)){throw 'Missing WinHTTP entry point'}
[IO.File]::WriteAllText("$src\updates.rs",$source.Replace($anchor,$mock+[Environment]::NewLine+$anchor))
$meta=Get-Content "$qa\Cargo.toml" -Raw
$version=[version]([regex]::Match($meta,'(?m)^version = "([\d.]+)"').Groups[1].Value)
$new="$($version.Major).$($version.Minor).$($version.Build+1)"
$assets=foreach($name in 'Rivet.exe','Rivet.exe.sig','Rivet-trust.json','Rivet-trust.sig','Rivet-manifest.json','Rivet-manifest.sig'){@{name=$name;state='uploaded'}}
@{tag_name="v$new";draft=$false;prerelease=$false;body='Untrusted notes';assets=$assets}|ConvertTo-Json -Depth 4|Set-Content "$feed\release.json" -Encoding utf8NoBOM
function Build-Fixture($out){
    cargo build --offline --manifest-path "$qa\Cargo.toml" --target-dir "$qa\build" --release --message-format short
    if($LASTEXITCODE){throw 'Fixture build failed'}
    Copy-Item -LiteralPath "$qa\build\x86_64-pc-windows-gnullvm\release\rivet.exe" -Destination "$out\Rivet.exe"
}
Build-Fixture "$qa\old"
[IO.File]::WriteAllText("$qa\Cargo.toml",$meta.Replace("version = ""$version""","version = ""$new"""))
# Exercise the failure before the new process acknowledges restored windows.
$main=[IO.File]::ReadAllText("$src\main.rs")
$failure='if std::env::var_os("RIVET_FIXTURE_FEED").is_some_and(|p|std::path::PathBuf::from(p).join("fail").exists()){return;}'
[IO.File]::WriteAllText("$src\main.rs",$main.Replace('fn main() {','fn main() {'+$failure))
Build-Fixture $feed
& {
    $root=$rot
    . "$rot\scripts\signing-common.ps1"
    Write-RivetPackage $feed ('0'*40) 'Signed test release with rotated key'
}
