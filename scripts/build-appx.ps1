<#
.SYNOPSIS
  Compila a DLL do menu de contexto e empacota o pacote de identidade (.msix) do Umbra.

.DESCRIPTION
  Roda como build.beforeBundleCommand do Tauri (e pode ser rodado a mao). Funciona no
  Windows PowerShell 5.1 e no pwsh 7. Nao depende do diretorio atual: tudo parte de $PSScriptRoot.

  Saida em src-tauri/explorer-command/out/:
    umbra_explorer_command.dll
    umbra-context.msix

  Assinatura (opcional), nesta ordem: (1) certificado "CN=Umbra Dev" valido em
  Cert:\CurrentUser\My (signtool /s My /sha1); (2) .pfx em $env:UMBRA_SIGN_PFX com senha em
  $env:UMBRA_SIGN_PFX_PASSWORD (CI); (3) sem nenhum, avisa e gera sem assinar.
#>
$ErrorActionPreference = 'Stop'

$RepoRoot  = Split-Path -Parent $PSScriptRoot
$TauriDir   = Join-Path $RepoRoot 'src-tauri'
$CrateDir   = Join-Path $TauriDir 'explorer-command'
$CrateToml  = Join-Path $CrateDir 'Cargo.toml'
$OutDir     = Join-Path $CrateDir 'out'
$Staging    = Join-Path $OutDir 'staging'
$ManifestSrc = Join-Path $TauriDir 'windows\appx\AppxManifest.xml'
$IconsDir   = Join-Path $TauriDir 'icons'
$DllName    = 'umbra_explorer_command.dll'
$MsixName   = 'umbra-context.msix'

function Invoke-Native {
    param([string]$Exe, [string[]]$Arguments)
    # No 5.1, stderr de executavel nativo vira erro sob 'Stop' em alguns hosts; checamos so o exit code.
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & $Exe @Arguments
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $previous
    }
    if ($code -ne 0) {
        throw "Falhou (codigo $code): $Exe $($Arguments -join ' ')"
    }
}

function Find-SdkTool {
    param([string]$Name)
    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    if (Test-Path -LiteralPath $kits) {
        $versions = Get-ChildItem -LiteralPath $kits -Directory |
            Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' } |
            Sort-Object { [version]$_.Name } -Descending
        foreach ($v in $versions) {
            $candidate = Join-Path $v.FullName "x64\$Name"
            if (Test-Path -LiteralPath $candidate) { return $candidate }
        }
    }
    $cmd = Get-Command $Name -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    return $null
}

# 1. Versao do app em 4 partes (0.3.0 -> 0.3.0.0; sufixos de pre-release sao descartados).
$conf = Get-Content -LiteralPath (Join-Path $TauriDir 'tauri.conf.json') -Raw | ConvertFrom-Json
$base = ($conf.version -split '[-+]')[0]
$parts = @($base -split '\.')
if ($parts.Count -gt 4 -or ($parts | Where-Object { $_ -notmatch '^\d+$' })) {
    throw "Versao invalida em tauri.conf.json: $($conf.version)"
}
while ($parts.Count -lt 4) { $parts += '0' }
$Version = $parts -join '.'
Write-Host "Versao do pacote: $Version"

# Ferramentas do SDK
$makeappx = Find-SdkTool 'makeappx.exe'
if (-not $makeappx) {
    throw 'makeappx.exe nao encontrado. Instale o Windows SDK (Windows Kits\10\bin\<versao>\x64\makeappx.exe).'
}
Write-Host "makeappx: $makeappx"

if (-not (Test-Path -LiteralPath $CrateToml)) {
    throw "Crate da DLL nao encontrado: $CrateToml"
}

# 2. Compila a DLL (x64, crate independente)
Write-Host 'Compilando a DLL do menu de contexto...'
Invoke-Native 'cargo' @('build', '--release', '--manifest-path', $CrateToml)
$DllBuilt = Join-Path $CrateDir "target\release\$DllName"
if (-not (Test-Path -LiteralPath $DllBuilt)) {
    throw "DLL nao encontrada apos o build: $DllBuilt"
}

# 3. Staging: manifesto com a versao e os Assets
if (Test-Path -LiteralPath $OutDir) { Remove-Item -LiteralPath $OutDir -Recurse -Force }
New-Item -ItemType Directory -Force -Path (Join-Path $Staging 'Assets') | Out-Null

$manifest = [System.IO.File]::ReadAllText($ManifestSrc)
if ($manifest -notmatch '__VERSION__') { throw 'Placeholder __VERSION__ ausente no AppxManifest.xml.' }
$manifest = $manifest.Replace('__VERSION__', $Version)
[System.IO.File]::WriteAllText((Join-Path $Staging 'AppxManifest.xml'), $manifest, (New-Object System.Text.UTF8Encoding($false)))

# Os caminhos de imagem nao precisam resolver (makeappx /nv), mas mantemos arquivos pequenos e validos.
$logo = Join-Path $IconsDir '128x128.png'
foreach ($name in @('StoreLogo.png', 'Square44x44Logo.png', 'Square150x150Logo.png')) {
    Copy-Item -LiteralPath $logo -Destination (Join-Path $Staging "Assets\$name") -Force
}

# 4. Empacota
$MsixOut = Join-Path $OutDir $MsixName
Invoke-Native $makeappx @('pack', '/o', '/nv', '/d', $Staging, '/p', $MsixOut)

# 5. Copia a DLL
$DllOut = Join-Path $OutDir $DllName
Copy-Item -LiteralPath $DllBuilt -Destination $DllOut -Force

# 6. Assinatura (opcional)
$storeCert = $null
$store = $null
try {
    # .NET direto: o drive Cert: nao existe quando o PSModulePath vem do pwsh 7.
    $store = New-Object System.Security.Cryptography.X509Certificates.X509Store('My', 'CurrentUser')
    $store.Open('ReadOnly')
    $storeCert = $store.Certificates |
        Where-Object {
            $_.Subject -eq 'CN=Umbra Dev' -and
            $_.HasPrivateKey -and
            $_.NotAfter -gt (Get-Date) -and
            ($_.Extensions |
                Where-Object { $_ -is [System.Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension] } |
                ForEach-Object { $_.EnhancedKeyUsages } |
                Where-Object { $_.Value -eq '1.3.6.1.5.5.7.3.3' })
        } |
        Sort-Object NotAfter -Descending |
        Select-Object -First 1
} catch {
    Write-Warning "Nao foi possivel ler o repositorio de certificados (CurrentUser\My): $($_.Exception.Message)"
} finally {
    if ($store) { $store.Close() }
}

$envPfx = $env:UMBRA_SIGN_PFX
$mode = $null
if ($storeCert) {
    $mode = 'store'
} elseif ($envPfx -and (Test-Path -LiteralPath $envPfx)) {
    $mode = 'pfx'
}

if ($mode) {
    $signtool = Find-SdkTool 'signtool.exe'
    if (-not $signtool) {
        throw 'signtool.exe nao encontrado, mas ha certificado para assinar. Instale o Windows SDK.'
    }
    if ($mode -eq 'store') {
        Write-Host "Assinando com o certificado do repositorio do Windows (CN=Umbra Dev, $($storeCert.Thumbprint))"
    } else {
        Write-Host "Assinando com o .pfx de UMBRA_SIGN_PFX ($envPfx)"
    }
    foreach ($file in @($MsixOut, $DllOut)) {
        if ($mode -eq 'store') {
            $signArgs = @('sign', '/fd', 'SHA256', '/s', 'My', '/sha1', $storeCert.Thumbprint)
        } else {
            $signArgs = @('sign', '/fd', 'SHA256', '/f', $envPfx)
            if ($env:UMBRA_SIGN_PFX_PASSWORD) { $signArgs += @('/p', $env:UMBRA_SIGN_PFX_PASSWORD) }
        }
        $signArgs += $file
        Invoke-Native $signtool $signArgs
    }
    Write-Host 'Assinado: .msix e DLL.'
} else {
    Write-Warning 'Nenhum certificado encontrado (CN=Umbra Dev em Cert:\CurrentUser\My, nem UMBRA_SIGN_PFX): gerando o pacote SEM assinatura. O menu moderno nao registrara ate assinar (scripts/dev-cert.ps1).'
}

# Staging nao e mais necessario
Remove-Item -LiteralPath $Staging -Recurse -Force
Write-Host "Pronto: $MsixOut"
Write-Host "        $DllOut"
