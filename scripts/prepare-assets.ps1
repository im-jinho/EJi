# Windows PowerShell 5.1 or PowerShell 7, from a checkout of EJi.
[CmdletBinding()]
param([ValidateSet('All','Pdfium','Epub')][string]$Component='All')
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$cache = Join-Path $root 'toolchain\downloads'
$null = New-Item -ItemType Directory -Path $cache -Force

function Get-EjiArchive([string]$Uri, [string]$Name, [string]$Algorithm, [string]$Expected) {
    $archive = Join-Path $cache $Name
    if (!(Test-Path -LiteralPath $archive -PathType Leaf)) {
        $part = Join-Path $cache ([guid]::NewGuid().ToString('N') + '.part')
        try {
            Invoke-WebRequest -UseBasicParsing -Uri $Uri -OutFile $part
            if ((Get-FileHash -LiteralPath $part -Algorithm $Algorithm).Hash -ne $Expected) {
                throw "Checksum mismatch for $Name"
            }
            Move-Item -LiteralPath $part -Destination $archive
        } finally {
            if (Test-Path -LiteralPath $part) { Remove-Item -LiteralPath $part }
        }
    }
    if ((Get-FileHash -LiteralPath $archive -Algorithm $Algorithm).Hash -ne $Expected) {
        throw "Invalid cached archive. Inspect $archive before retrying."
    }
    return $archive
}

function Expand-EjiDependency([string]$Archive, [string]$Directory) {
    $null = New-Item -Path $Directory -ItemType Directory -Force
    & tar.exe -xzf $Archive -C $Directory
    if ($LASTEXITCODE -ne 0) { throw "Unable to extract $Archive" }
}

if ($Component -in 'All','Epub') {
    $sri = 'c06pNSdBxcXv3dZSbXAVLE1/pmleRhOT6mXNZo6INKmvuKpYB65MwU/lO7830czCtjIiK9i+KR+3S+p0wtljrw=='
    $sha = [BitConverter]::ToString([Convert]::FromBase64String($sri)).Replace('-','')
    $archive = Get-EjiArchive 'https://registry.npmjs.org/epubjs/-/epubjs-0.3.93.tgz' 'epubjs-0.3.93.tgz' SHA512 $sha
    $dir = Join-Path $root 'toolchain\epubjs-0.3.93'
    Expand-EjiDependency $archive $dir
    $js = Join-Path $dir 'package\dist\epub.min.js'
    $dest = Join-Path $root 'seojae-native\assets\web\epub.min.js'
    if ((Test-Path -LiteralPath $dest) -and
        (Get-FileHash -LiteralPath $dest).Hash -ne (Get-FileHash -LiteralPath $js).Hash) {
        throw "Local epub.min.js differs. Back it up and move it aside before retrying."
    }
    Copy-Item -LiteralPath $js -Destination $dest
    Write-Host 'epub.js 0.3.93 ready.'
}

if ($Component -in 'All','Pdfium') {
    $api = 'https://api.github.com/repos/bblanchon/pdfium-binaries/releases/tags/chromium%2F8206'
    $release = Invoke-RestMethod -Uri $api -Headers @{'User-Agent'='EJi-build'}
    $asset = @($release.assets | Where-Object { $_.name -eq 'pdfium-win-arm64.tgz' })
    if ($release.tag_name -ne 'chromium/8206' -or $asset.Count -ne 1 -or
        $asset[0].digest -notmatch '^sha256:[0-9a-f]{64}$') {
        throw 'Cannot verify the PDFium ARM64 release metadata.'
    }
    $archive = Get-EjiArchive $asset[0].browser_download_url 'pdfium-win-arm64-8206.tgz' SHA256 $asset[0].digest.Substring(7)
    $dir = Join-Path $root 'toolchain\pdfium-win'
    $dll = Join-Path $dir 'bin\pdfium.dll'
    $expected = '66E7B4887DCB934286FC559C12C87BC8FB59AFC48A3EB5DB6A1BAD44BE48939E'
    if ((Test-Path -LiteralPath $dll) -and (Get-FileHash -LiteralPath $dll).Hash -ne $expected) {
        throw 'Local pdfium.dll differs. Back it up and move it aside before retrying.'
    }
    $staging = Join-Path $cache 'pdfium-8206'
    Expand-EjiDependency $archive $staging
    if ((Get-FileHash -LiteralPath (Join-Path $staging 'bin\pdfium.dll')).Hash -ne $expected) {
        throw 'Unexpected PDFium DLL. Check the release and checksum.'
    }
    if (!(Test-Path -LiteralPath (Join-Path $staging 'LICENSE')) -or
        !(Get-ChildItem -LiteralPath (Join-Path $staging 'licenses') -Recurse -File)) {
        throw 'Missing third-party notices in PDFium archive.'
    }
    Expand-EjiDependency $archive $dir
    Write-Host 'PDFium 161.0.8206.0 ARM64 ready.'
}
