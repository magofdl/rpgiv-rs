# Portable x64 installations only. Also embedded in the CLI.
param([ValidateSet('update','--check','--rollback')][string]$Mode='update',
      [string]$Target)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if (!$Target) { $Target = (Get-Command rpgiv.exe -CommandType Application).Source }
$Target = (Get-Item -LiteralPath $Target).FullName
if ($Target -match '\\(scoop|WinGet|\.cargo)\\' -or
    ((Get-Item -LiteralPath $Target).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Use the package manager that installed this executable'
}
function Read-RpgVersion([string]$Path) {
    $line = & $Path --version
    if ($LASTEXITCODE -ne 0 -or $line -notmatch '^rpgiv ([0-9]+\.[0-9]+\.[0-9]+(?:-rc\.[0-9]+)?)$') {
        throw 'Unexpected executable version'
    }
    return $Matches[1]
}
$current = Read-RpgVersion $Target
Write-Host "Installed $current ($Target)"
$backup = "$Target.previous.exe"
if ((Test-Path -LiteralPath $backup) -and
    ((Get-Item -LiteralPath $backup).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Invalid backup path'
}
$parent = Split-Path -Parent $Target
if ($Mode -ne '--rollback') {
    $repo = 'magofdl/rpgiv-rs'
    $release = Invoke-RestMethod "https://api.github.com/repos/$repo/releases/latest" -TimeoutSec 30
    if ($release.tag_name -notmatch '^v([0-9]+\.[0-9]+\.[0-9]+)$') { throw 'Invalid release' }
    $latest = [version]$Matches[1]
    Write-Host "Latest $latest"
    $installed = [version]($current -split '-', 2)[0]
    if ($installed -gt $latest -or ($installed -eq $latest -and $current -notmatch '-rc\.') -or $Mode -eq '--check') { return }
    if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64' -and $env:PROCESSOR_ARCHITEW6432 -ne 'AMD64') {
        throw 'Only Windows x64 is supported'
    }
}
$tmp = Join-Path $parent ('.rpgiv.' + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    if ($Mode -eq '--rollback') {
        $next = $backup
        $latest = Read-RpgVersion $next
    } else {
        $url = "https://github.com/$repo/releases/download/v$latest"
        $name = 'rpgiv-windows-x64.zip'
        $zip = Join-Path $tmp $name
        $sums = Join-Path $tmp 'SHA256SUMS'
        Invoke-WebRequest -UseBasicParsing "$url/SHA256SUMS" -OutFile $sums -TimeoutSec 60
        Invoke-WebRequest -UseBasicParsing "$url/$name" -OutFile $zip -TimeoutSec 120
        $sha = [Security.Cryptography.SHA256]::Create()
        try {
            $digest = $sha.ComputeHash([IO.File]::ReadAllBytes($zip))
            $hash = [BitConverter]::ToString($digest).Replace('-', '').ToLowerInvariant()
        } finally { $sha.Dispose() }
        if ((Get-Content -LiteralPath $sums) -notcontains "$hash  $name") { throw 'Checksum mismatch' }
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $next = Join-Path $tmp 'rpgiv.exe'
        $archive = [IO.Compression.ZipFile]::OpenRead($zip)
        try {
            [IO.Compression.ZipFileExtensions]::ExtractToFile($archive.GetEntry('rpgiv.exe'), $next)
        } finally { $archive.Dispose() }
        if ((Read-RpgVersion $next) -ne $latest) { throw 'Version mismatch' }
    }
    if ((Read-RpgVersion $Target) -ne $current) { throw 'Installation changed' }
    # Rename the running image before installing its successor.
    $old = $backup
    if ($Mode -eq '--rollback') {
        $old = "$Target.retired.exe"
    }
    if (Test-Path -LiteralPath $old) { [IO.File]::Delete($old) }
    [IO.File]::Move($Target, $old)
    try { [IO.File]::Move($next, $Target) }
    catch { [IO.File]::Move($old, $Target); throw }
    Write-Host "Installed $latest"
} finally {
    Remove-Item -LiteralPath $tmp -Recurse -Force
}
