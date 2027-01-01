# Install the latest dsa release on Windows into %LOCALAPPDATA%\dsa\bin
# (or -InstallDir). Local archive override: -ArchivePath path\to\archive.zip
param(
    [string]$Version = $env:DSA_VERSION,
    [string]$InstallDir = $env:DSA_INSTALL_DIR,
    [string]$ArchivePath = $env:DSA_ARCHIVE
)

$ErrorActionPreference = 'Stop'
$repo = 'black-ether/dsa'
if (-not $InstallDir) {
    $InstallDir = Join-Path $env:LOCALAPPDATA 'dsa\bin'
}
$arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
if ($arch -ne 'X64') {
    [Console]::Error.WriteLine("bootstrap.ps1: unsupported Windows architecture $arch")
    exit 1
}
$target = 'x86_64-pc-windows-msvc'
$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("dsa-bootstrap-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tmp -Force | Out-Null
try {
    if (-not $ArchivePath) {
        if (-not $Version) {
            # Resolve "latest" from the github.com redirect first: the
            # unauthenticated api.github.com rate limit is per-IP and
            # shared egress IPs hit it fast. Fall back to the API.
            try {
                $resp = Invoke-WebRequest -Uri "https://github.com/$repo/releases/latest" -UseBasicParsing -MaximumRedirection 0 -ErrorAction Stop
                $loc = [string]$resp.Headers.Location
            } catch {
                $loc = [string]$_.Exception.Response.Headers.Location
            }
            if ($loc -match '/releases/tag/v?([^/\s]+)') { $Version = $Matches[1] }
            if (-not $Version) {
                $api = if ($env:DSA_UPDATE_API_URL) { $env:DSA_UPDATE_API_URL } else { "https://api.github.com/repos/$repo/releases/latest" }
                try {
                    $meta = Invoke-RestMethod -Uri $api -UseBasicParsing -Headers @{ 'User-Agent' = 'dsa-bootstrap' }
                } catch {
                    [Console]::Error.WriteLine('bootstrap.ps1: could not fetch latest release metadata')
                    exit 1
                }
                $Version = ([string]$meta.tag_name).TrimStart('v')
            }
        }
        if (-not $Version) {
            [Console]::Error.WriteLine('bootstrap.ps1: could not determine latest release version')
            exit 1
        }
        $asset = "dsa-$Version-$target.zip"
        $url = "https://github.com/$repo/releases/download/v$Version/$asset"
        $ArchivePath = Join-Path $tmp $asset
        try {
            Invoke-WebRequest -Uri $url -OutFile $ArchivePath -UseBasicParsing
        } catch {
            [Console]::Error.WriteLine("bootstrap.ps1: could not download $url")
            exit 1
        }
    }
    if (-not (Test-Path -LiteralPath $ArchivePath -PathType Leaf)) {
        [Console]::Error.WriteLine("bootstrap.ps1: archive not found: $ArchivePath")
        exit 1
    }
    $extract = Join-Path $tmp 'extract'
    New-Item -ItemType Directory -Path $extract -Force | Out-Null
    Expand-Archive -LiteralPath $ArchivePath -DestinationPath $extract -Force
    $files = Get-ChildItem -LiteralPath $extract -Recurse -File
    $find = {
        param([string]$name)
        ($files | Where-Object { $_.Name -eq $name } | Select-Object -First 1).FullName
    }
    $binSrc = & $find 'dsa.exe'
    $bashSrc = & $find 'dsa.bash'
    $psSrc = & $find 'dsa.ps1'
    $readmeSrc = & $find 'README.md'
    $licenseSrc = & $find 'LICENSE'
    if (-not $binSrc -or -not $bashSrc -or -not $psSrc) {
        [Console]::Error.WriteLine('bootstrap.ps1: archive is missing dsa.exe, dsa.bash or dsa.ps1')
        exit 1
    }
    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
    Copy-Item -LiteralPath $binSrc -Destination (Join-Path $InstallDir 'dsa.exe') -Force
    Copy-Item -LiteralPath $bashSrc -Destination (Join-Path $InstallDir 'dsa.bash') -Force
    Copy-Item -LiteralPath $psSrc -Destination (Join-Path $InstallDir 'dsa.ps1') -Force
    if ($readmeSrc) {
        Copy-Item -LiteralPath $readmeSrc -Destination (Join-Path $InstallDir 'README.md') -Force
    }
    if ($licenseSrc) {
        Copy-Item -LiteralPath $licenseSrc -Destination (Join-Path $InstallDir 'LICENSE') -Force
    }
    Write-Output "dsa installed to $InstallDir"
    Write-Output "Add to PATH: `$env:PATH = `"$InstallDir;`$env:PATH`""
    Write-Output "For PowerShell `$aN support: . `"$InstallDir\dsa.ps1`""
} finally {
    Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
