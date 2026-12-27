$ErrorActionPreference = 'Stop'
$binary = Join-Path $env:RUNNER_TEMP 'desktop-binaries\shoppi.exe'
$out = (New-Item -ItemType Directory -Force packages).FullName
$compiler = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
if (!(Test-Path $compiler)) { choco install innosetup -y --no-progress }
$cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject "CN=Shoppi disposable CI test only" -CertStoreLocation Cert:\CurrentUser\My -KeyExportPolicy NonExportable
$public = Export-Certificate -Cert $cert -FilePath "$env:RUNNER_TEMP\test.cer"
Import-Certificate -FilePath $public.FullName -CertStoreLocation Cert:\CurrentUser\Root | Out-Null
try {
    foreach ($version in '0.1.0','0.1.1') {
        & $compiler "/DBinary=$binary" "/DVersion=$version" "/O$out" packaging/shoppi.iss
        if ($LASTEXITCODE) { throw 'Installer build failed' }
        $file = "$out\Shoppi-$version.exe"
        Set-AuthenticodeSignature -FilePath $file -Certificate $cert -HashAlgorithm SHA256 | Out-Null
        $signature = Get-AuthenticodeSignature $file
        if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $cert.Thumbprint) {
            throw "Invalid test installer signature $($signature.Status)"
        }
    }
} finally {
    Remove-Item -LiteralPath "Cert:\CurrentUser\Root\$($cert.Thumbprint)"
    Remove-Item -LiteralPath "Cert:\CurrentUser\My\$($cert.Thumbprint)" -DeleteKey
}
