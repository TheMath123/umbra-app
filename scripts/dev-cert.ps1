<#
.SYNOPSIS
  Cria (uma vez) o certificado autoassinado "CN=Umbra Dev" para assinar o pacote do menu de contexto.

.DESCRIPTION
  Rode uma vez, como o seu usuario (pede UAC so para importar em LocalMachine). Idempotente.
  - cria o certificado em Cert:\CurrentUser\My (ou reaproveita o existente);
  - exporta o .pfx (chave privada) para %USERPROFILE%\.umbra-signing\umbra-dev.pfx, FORA do repositorio;
  - exporta o .cer (so a parte publica) e importa em Cert:\CurrentUser\TrustedPeople
    e em Cert:\LocalMachine\TrustedPeople (esta via PowerShell elevado).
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
    function ConvertTo-PlainText {
        param([System.Security.SecureString]$Secure)
        $bstr = [System.Runtime.InteropServices.Marshal]::SecureStringToBSTR($Secure)
        try { return [System.Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr) }
        finally { [System.Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr) }
    }
    while ($true) {
        $password = Read-Host -AsSecureString 'Senha do .pfx de backup (obrigatoria)'
        $confirm = Read-Host -AsSecureString 'Repita a senha'
        $a = ConvertTo-PlainText $password
        $b = ConvertTo-PlainText $confirm
        $ok = ($a.Length -gt 0) -and ($a -ceq $b)
        $a = $null; $b = $null
        if ($ok) { break }
        Write-Warning 'Senhas diferentes ou vazias. Tente de novo.'
    }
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

# 4. Confianca na maquina (LocalMachine\TrustedPeople): o Add-AppxPackage exige isso
#    (sem ela falha com 0x800B0109). Leitura via .NET nao precisa de admin; a
#    importacao abre um PowerShell elevado (UAC) so para o Import-Certificate.
$machineStore = New-Object System.Security.Cryptography.X509Certificates.X509Store('TrustedPeople', 'LocalMachine')
$machineStore.Open('ReadOnly')
try {
    $inMachine = $machineStore.Certificates | Where-Object { $_.Thumbprint -eq $cert.Thumbprint }
} finally {
    $machineStore.Close()
}
if ($inMachine) {
    Write-Host 'Certificado ja esta em LocalMachine\TrustedPeople.'
} else {
    Write-Host 'Importando em LocalMachine\TrustedPeople (vai pedir permissao de administrador)...'
    $importCmd = "Import-Certificate -FilePath '$CerPath' -CertStoreLocation 'Cert:\LocalMachine\TrustedPeople' | Out-Null"
    try {
        Start-Process powershell -Verb RunAs -Wait -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-Command', $importCmd)
    } catch {
        Write-Warning "Nao foi possivel elevar: $($_.Exception.Message)"
    }
    $machineStore.Open('ReadOnly')
    try {
        $inMachine = $machineStore.Certificates | Where-Object { $_.Thumbprint -eq $cert.Thumbprint }
    } finally {
        $machineStore.Close()
    }
    if ($inMachine) {
        Write-Host 'Certificado importado em LocalMachine\TrustedPeople.'
    } else {
        Write-Warning 'Certificado NAO foi importado em LocalMachine\TrustedPeople; o menu moderno nao vai registrar (0x800B0109). Rode o script de novo e aceite o pedido de administrador.'
    }
}

Write-Host ''
Write-Host 'Proximos passos:'
Write-Host '  1. bun run tauri build   (o build assina direto do repositorio de certificados do Windows)'
Write-Host '  2. Instale o app e ligue o toggle do menu de contexto nas configuracoes.'
Write-Host '  3. Se o item nao aparecer, reinicie o Explorer ou faca logoff.'
Write-Host "O .pfx ($PfxPath) e so backup: guarde a senha num gerenciador de senhas;"
Write-Host 'nunca commite nem compartilhe o arquivo.'
Write-Host 'Para CI, use as variaveis UMBRA_SIGN_PFX (caminho do .pfx) e UMBRA_SIGN_PFX_PASSWORD.'
