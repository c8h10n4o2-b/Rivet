# SPDX-License-Identifier: MPL-2.0
# Dot-source only from the maintainer tools.
$vault=Join-Path $root '.rivet-signing'
$format=[Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob
$scope=[Security.Cryptography.DataProtectionScope]::CurrentUser
$hash=[Security.Cryptography.HashAlgorithmName]::SHA256
function Write-NewFile([string]$Path,[byte[]]$Data){
    $out=[IO.File]::Open($Path,'CreateNew','Write','None')
    try {$out.Write($Data);$out.Flush($true)} finally {$out.Dispose()}
}
function Assert-PublicKey($Key,[string]$Path){
    $expected=[IO.File]::ReadAllBytes($Path)
    if(![Security.Cryptography.CryptographicOperations]::FixedTimeEquals($Key.Key.Export($format),$expected)){throw 'Wrong key identity.'}
    $challenge=[Security.Cryptography.RandomNumberGenerator]::GetBytes(32)
    $pub=[Security.Cryptography.CngKey]::Import($expected,$format)
    $verifier=[Security.Cryptography.ECDsaCng]::new($pub)
    try {
        if(!$verifier.VerifyData($challenge,$Key.SignData($challenge,$hash),$hash)){throw 'Key challenge failed.'}
    } finally {$verifier.Dispose();$pub.Dispose()}
}
function Open-ReleaseKey {
    $key=[Security.Cryptography.ECDsaCng]::new(256)
    $raw=[Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes("$vault\release.dpapi"),$null,$scope)
    try {
        $n=0
        $key.ImportPkcs8PrivateKey($raw,[ref]$n)
        Assert-PublicKey $key "$root\src\release-public.bin"
        return $key
    } finally {[Array]::Clear($raw)}
}
function Read-Pending([string]$Role) {
    return ,([Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes("$vault\$Role.pending.dpapi"),$null,$scope))
}
function Open-Backup([string]$Role,[string]$Folder,[switch]$Pending) {
    $key=[Security.Cryptography.ECDsaCng]::new(256)
    if($Pending){$pw=Read-Pending $Role}
    else{
        $secure=Read-Host "Vault password for Rivet $Role recovery" -AsSecureString
        try {$pw=[Text.Encoding]::UTF8.GetBytes([Net.NetworkCredential]::new('',$secure).Password)}
        finally {$secure.Dispose()}
    }
    try {
        $n=0
        $key.ImportEncryptedPkcs8PrivateKey($pw,[IO.File]::ReadAllBytes("$Folder\$Role.p8e"),[ref]$n)
        Assert-PublicKey $key "$root\src\$Role-public.bin"
        return $key
    } finally {[Array]::Clear($pw)}
}
function Sign-Record($Key,[string]$Domain,[byte[]]$Data){
    [byte[]]$message=[Text.Encoding]::ASCII.GetBytes("Rivet/$Domain/v1/")+$Data
    return ,$Key.SignData($message,$hash)
}
function Assert-Record([string]$Public,[string]$Domain,[byte[]]$Data,[byte[]]$Signature){
    $pub=[Security.Cryptography.CngKey]::Import([IO.File]::ReadAllBytes($Public),$format)
    $verifier=[Security.Cryptography.ECDsaCng]::new($pub)
    try {
        [byte[]]$message=[Text.Encoding]::ASCII.GetBytes("Rivet/$Domain/v1/")+$Data
        if(!$verifier.VerifyData($message,$Signature,$hash)){throw "Invalid $Domain signature."}
    } finally {$verifier.Dispose();$pub.Dispose()}
}
function Write-RivetPackage([string]$Folder,[string]$Commit,[string]$Notes){
    if($Commit -cnotmatch '^[0-9a-f]{40}$' -or [Text.Encoding]::UTF8.GetByteCount($Notes) -gt 32000 -or $Notes.Contains([char]0)){throw 'Invalid source revision or release notes.'}
    $file=Get-Item -LiteralPath "$Folder\Rivet.exe"
    $version=$file.VersionInfo.ProductVersion
    $auth=[IO.File]::ReadAllBytes("$root\trust\Rivet-trust.json")
    $sig=[IO.File]::ReadAllBytes("$root\trust\Rivet-trust.sig")
    Assert-Record "$root\src\root-public.bin" 'trust' $auth $sig
    $trust=[Text.Encoding]::UTF8.GetString($auth)|ConvertFrom-Json
    $now=[DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    if($trust.schema -ne 1 -or $trust.repository -cne 'c8h10n4o2-b/Rivet' -or $trust.issued -gt $now+300 -or $trust.expires -le $now -or $trust.key -cne [Convert]::ToHexString([IO.File]::ReadAllBytes("$root\src\release-public.bin"))){throw 'Signing authority is invalid, retired or expired.'}
    if($file.Length -gt 64MB){throw 'Image exceeds update size limit.'}
    & "$root\scripts\sign-release.ps1" -Exe $file.FullName
    $digest=(Get-FileHash -LiteralPath $file.FullName).Hash
    $metadata=[ordered]@{schema=1;repository=$trust.repository;epoch=[long]$trust.epoch;tag="v$version";target='windows-x64';artifact='Rivet.exe';size=$file.Length;sha256=$digest;source_commit=$Commit;notes=$Notes}
    $manifest=[Text.Encoding]::UTF8.GetBytes(($metadata|ConvertTo-Json -Compress))
    if($manifest.Length -gt 65536){throw 'Manifest too large.'}
    $key=Open-ReleaseKey
    try {$signed=Sign-Record $key 'manifest' $manifest} finally {$key.Dispose()}
    Assert-Record "$root\src\release-public.bin" 'manifest' $manifest $signed
    [IO.File]::WriteAllBytes("$Folder\Rivet-manifest.json",$manifest)
    [IO.File]::WriteAllBytes("$Folder\Rivet-manifest.sig",$signed)
    [IO.File]::WriteAllBytes("$Folder\Rivet-trust.json",$auth)
    [IO.File]::WriteAllBytes("$Folder\Rivet-trust.sig",$sig)
    & "$root\scripts\sign-release.ps1" -Exe $file.FullName -VerifyOnly
    $lines=foreach($name in 'Rivet.exe','Rivet.exe.sig','Rivet-manifest.json','Rivet-manifest.sig','Rivet-trust.json','Rivet-trust.sig'){
        (Get-FileHash -LiteralPath "$Folder\$name").Hash.ToLowerInvariant()+'  '+$name
    }
    [IO.File]::WriteAllLines("$Folder\SHA256SUMS.txt",[string[]]$lines)
}
