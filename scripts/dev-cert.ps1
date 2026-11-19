<#
.SYNOPSIS
  Cria (uma vez) o certificado autoassinado "CN=Umbra Dev" para assinar o pacote do menu de contexto.

.DESCRIPTION
  Rode uma vez, como o seu usuario (nao precisa de administrador). Idempotente.
  - cria o certificado em Cert:\CurrentUser\My (ou reaproveita o existente);
  - exporta o .pfx (chave privada) para %USERPROFILE%\.umbra-signing\umbra-dev.pfx, FORA do repositorio;
  - exporta o .cer (so a parte publica) e importa em Cert:\CurrentUser\TrustedPeople.
  Nunca commite o .pfx. Funciona no Windows PowerShell 5.1 e no pwsh 7.
#>
$ErrorActionPreference = 'Stop'

$Subject = 'CN=Umbra Dev'
$Dir = Join-Path $env:USERPROFILE '.umbra-signing'
$PfxPath = Join-Path $Dir 'umbra-dev.pfx'
$CerPath = Join-Path $Dir 'umbra-dev.cer'

New-Item -ItemType Directory -Force -Path $Dir | Out-Null

# 1. Certificado: reaproveita se ja existir e for valido
$cert = Get-ChildItem Cert:\CurrentUser\My |
    Where-Object {
        $_.Subject -eq $Subject -and
        $_.NotAfter -gt (Get-Date).AddDays(30) -and
        $_.HasPrivateKey -and
        ($_.EnhancedKeyUsageList | Where-Object { $_.ObjectId -eq '1.3.6.1.5.5.7.3.3' })
    } |
    Sort-Object NotAfter -Descending |
    Select-Object -First 1

if ($cert) {
    Write-Host "Certificado existente reaproveitado: $($cert.Thumbprint)"
} else {
    $cert = New-SelfSignedCertificate `
        -Type Custom `
        -Subject $Subject `
        -KeyUsage DigitalSignature `
        -FriendlyName 'Umbra Dev (assinatura do pacote)' `
        -CertStoreLocation 'Cert:\CurrentUser\My' `
        -NotAfter (Get-Date).AddYears(5) `
        -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
    Write-Host "Certificado criado: $($cert.Thumbprint)"
}

# 2. .pfx (pede a senha; Enter deixa vazia)
if (Test-Path -LiteralPath $PfxPath) {
    Write-Host "Ja existe $PfxPath; mantido. Apague-o e rode de novo para regenerar."
} else {
    $password = Read-Host -AsSecureString 'Senha do .pfx (Enter para deixar vazia)'
    Export-PfxCertificate -Cert $cert -FilePath $PfxPath -Password $password | Out-Null
    Write-Host "Exportado: $PfxPath"
}

# 3. .cer publico e confianca em Trusted People (usuario atual)
Export-Certificate -Cert $cert -FilePath $CerPath | Out-Null
$trusted = Get-ChildItem Cert:\CurrentUser\TrustedPeople | Where-Object { $_.Thumbprint -eq $cert.Thumbprint }
if ($trusted) {
    Write-Host 'Certificado ja esta em Trusted People.'
} else {
    Import-Certificate -FilePath $CerPath -CertStoreLocation 'Cert:\CurrentUser\TrustedPeople' | Out-Null
    Write-Host 'Certificado importado em Cert:\CurrentUser\TrustedPeople.'
}

Write-Host ''
Write-Host 'Proximos passos:'
Write-Host '  1. Se definiu senha, antes de buildar: $env:UMBRA_SIGN_PFX_PASSWORD = "<senha>"'
Write-Host '     (para outro caminho de .pfx: $env:UMBRA_SIGN_PFX)'
Write-Host '  2. bun run tauri build   (o build assina o .msix e a DLL automaticamente)'
Write-Host '  3. Instale o app e ligue o toggle do menu de contexto nas configuracoes.'
Write-Host '  4. Se o item nao aparecer, reinicie o Explorer ou faca logoff.'
Write-Host "Guarde $PfxPath fora do repositorio; nunca o commite nem o compartilhe."
