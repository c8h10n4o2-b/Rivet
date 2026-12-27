# Build a disposable pair of genuine Windows apps, replacing only the network
# source in an isolated copy. Never use the real signing key in this fixture.
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot -Parent
$qa=Join-Path $root 'target\update-test'
$src=Join-Path $qa 'src'
$feed=Join-Path $qa 'feed'
New-Item -ItemType Directory -Force -Path $qa,$src,"$qa\scripts",$feed,"$qa\old" | Out-Null
foreach($f in 'build.rs','Cargo.toml','Cargo.lock','rivet.manifest.in','preferences.rc'){Copy-Item -LiteralPath "$root\$f" -Destination $qa}
Copy-Item -Path "$root\src\*.rs" -Destination $src
foreach($folder in 'ui','office','ops','search','preview','media'){
    if(Test-Path -LiteralPath "$root\src\$folder"){Copy-Item -LiteralPath "$root\src\$folder" -Recurse -Force -Destination $src}
}
Copy-Item -LiteralPath "$root\scripts\sign-release.ps1" -Destination "$qa\scripts"
if(!(Test-Path "$src\release-public.bin")){& "$qa\scripts\sign-release.ps1" -Initialize}
if((Get-FileHash "$src\release-public.bin").Hash -eq (Get-FileHash "$root\src\release-public.bin").Hash){throw 'Test requires a separate key'}
$source=[IO.File]::ReadAllText("$src\updates.rs")
$mock=@"
    let Some(location)=std::env::var_os("RIVET_FIXTURE_FEED") else {return Err(NETWORK);};
    let feed=std::path::PathBuf::from(location);
    if !asset {return std::fs::read(feed.join("release.json")).map_err(|_|NETWORK);}
    if !progress(1){return Err(NETWORK);}
    std::thread::sleep(Duration::from_millis(300));
    let file=if path.ends_with(".sig"){"Rivet.exe.sig"}else{"Rivet.exe"};
    if limit>0 {return std::fs::read(feed.join(file)).map_err(|_|NETWORK);}
"@
$anchor='    let start = Instant::now();'
if(!$source.Contains($anchor)){throw 'Missing WinHTTP entry point'}
[IO.File]::WriteAllText("$src\updates.rs",$source.Replace($anchor,$mock+[Environment]::NewLine+$anchor))
$meta=Get-Content "$qa\Cargo.toml" -Raw
$version=[version]([regex]::Match($meta,'(?m)^version = "([\d.]+)"').Groups[1].Value)
$new="$($version.Major).$($version.Minor).$($version.Build+1)"
@{tag_name="v$new";draft=$false;prerelease=$false;body='Isolated update test';assets=@(@{name='Rivet.exe';state='uploaded'},@{name='Rivet.exe.sig';state='uploaded'})}|ConvertTo-Json -Depth 4|Set-Content "$feed\release.json" -Encoding utf8NoBOM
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
& "$qa\scripts\sign-release.ps1" -Exe "$feed\Rivet.exe"
