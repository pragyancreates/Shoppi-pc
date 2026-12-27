$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:SIGNING_HOST -ne 'github-hosted') {
    throw 'Disposable signing requires a GitHub-hosted runner'
}
$binary = Join-Path $env:RUNNER_TEMP 'desktop-binaries\shoppi.exe'
$out = (New-Item -ItemType Directory -Force packages).FullName
$compiler = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
if (!(Test-Path $compiler)) { choco install innosetup -y --no-progress }
$cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject "CN=Shoppi disposable CI test only" -CertStoreLocation Cert:\CurrentUser\My -KeyExportPolicy NonExportable
try {
    # CurrentUser root imports may prompt on an unattended desktop.
    $public = Export-Certificate -Cert $cert -FilePath "$env:RUNNER_TEMP\test.cer"
    Import-Certificate -FilePath $public.FullName -CertStoreLocation Cert:\LocalMachine\Root | Out-Null
    Write-Output 'Installed ephemeral test identity on the hosted runner'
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
    $root = "Cert:\LocalMachine\Root\$($cert.Thumbprint)"
    if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root }
    Remove-Item -LiteralPath "Cert:\CurrentUser\My\$($cert.Thumbprint)" -DeleteKey
}
