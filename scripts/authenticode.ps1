# SPDX-License-Identifier: MPL-2.0
# Use the current user's certificate provider, including a connected cloud
# token. The private key and PIN never enter the repository or the command line.
function Get-RivetSigner {
    param([Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{40}$')][string]$Thumbprint)
    $cert=Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
        Where-Object { $_.Thumbprint -eq $Thumbprint -and $_.HasPrivateKey }
    if(!$cert){throw 'No matching code-signing certificate with a private key in CurrentUser\My. Connect the signing token first.'}
    if(!$cert.Verify()){throw 'The Windows signing certificate failed chain or validity checks.'}
    $tool=(Get-Command signtool.exe -CommandType Application -ErrorAction Stop).Source
    $arguments=@('sign','/sha1',$cert.Thumbprint,'/fd','SHA256','/tr','http://timestamp.digicert.com','/td','SHA256')
    [pscustomobject]@{Tool=$tool;Arguments=$arguments;Thumbprint=$cert.Thumbprint}
}

function Assert-RivetPublisher($Signer,[string]$File) {
    $signature=Get-AuthenticodeSignature -LiteralPath $File
    if($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $Signer.Thumbprint -or
       !$signature.TimeStamperCertificate -or $signature.SignatureType -ne 'Authenticode'){
        throw "Expected a valid, timestamped Authenticode signature from the selected publisher on $File."
    }
}
