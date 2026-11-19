<#
.SYNOPSIS
  Compila a DLL do menu de contexto e empacota o pacote de identidade (.msix) do Umbra.

.DESCRIPTION
  Roda como build.beforeBundleCommand do Tauri (e pode ser rodado a mao). Funciona no
  Windows PowerShell 5.1 e no pwsh 7. Nao depende do diretorio atual: tudo parte de $PSScriptRoot.

  Saida em src-tauri/explorer-command/out/:
    umbra_explorer_command.dll
    umbra-context.msix

  Assinatura (opcional): se existir o .pfx, assina o .msix e a DLL. Caminho do .pfx em
  $env:UMBRA_SIGN_PFX (padrao: %USERPROFILE%\.umbra-signing\umbra-dev.pfx) e senha em
  $env:UMBRA_SIGN_PFX_PASSWORD (pode ser vazia). Sem .pfx, gera sem assinar (caso do CI).
#>
$ErrorActionPreference = 'Stop'

$RepoRoot   = Split-Path -Parent $PSScriptRoot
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
$pfx = $env:UMBRA_SIGN_PFX
if (-not $pfx) { $pfx = Join-Path $env:USERPROFILE '.umbra-signing\umbra-dev.pfx' }

if (Test-Path -LiteralPath $pfx) {
    $signtool = Find-SdkTool 'signtool.exe'
    if (-not $signtool) {
        throw 'signtool.exe nao encontrado, mas existe um .pfx para assinar. Instale o Windows SDK.'
    }
    Write-Host "Assinando com $pfx"
    foreach ($file in @($MsixOut, $DllOut)) {
        $signArgs = @('sign', '/fd', 'SHA256', '/f', $pfx)
        if ($env:UMBRA_SIGN_PFX_PASSWORD) { $signArgs += @('/p', $env:UMBRA_SIGN_PFX_PASSWORD) }
        $signArgs += $file
        Invoke-Native $signtool $signArgs
    }
    Write-Host 'Assinado: .msix e DLL.'
} else {
    Write-Warning "Certificado nao encontrado ($pfx): gerando o pacote SEM assinatura. O menu moderno nao registrara ate assinar (scripts/dev-cert.ps1)."
}

# Staging nao e mais necessario
Remove-Item -LiteralPath $Staging -Recurse -Force
Write-Host "Pronto: $MsixOut"
Write-Host "        $DllOut"
