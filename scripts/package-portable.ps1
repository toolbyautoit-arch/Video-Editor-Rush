#requires -Version 5.1
# -WhatIf validates the inputs without creating the output directory or archive.
[CmdletBinding(SupportsShouldProcess)]
param(
    [Parameter(Mandatory)]
    [ValidateNotNullOrEmpty()]
    [string]$FFmpegRoot
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Assert-Directory([string]$Path) {
    $item = Get-Item -LiteralPath $Path -Force
    if ($item -isnot [IO.DirectoryInfo] -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Expected a regular directory, not a link: $Path"
    }
}

$repo = Split-Path -Parent $PSScriptRoot
$target = Join-Path $repo 'target'
$release = Join-Path $target 'release'
$dist = Join-Path $target 'dist'
$name = 'Video-Editor-Rush-v0.2.0-windows-x64-portable.zip'
$zip = Join-Path $dist $name
Assert-Directory $repo
Assert-Directory $target
Assert-Directory $release
Assert-Directory $FFmpegRoot
$ff = (Get-Item -LiteralPath $FFmpegRoot -Force).FullName
Assert-Directory "$ff\bin"

# Fixed entry names keep host paths out of the ZIP. Gyan's README includes
# the source commit URL, build configuration and license declaration.
$files = [ordered]@{
    'Video Editor Rush.exe'       = "$release\shotcut.exe"
    'shotcut-mlt.exe'             = "$release\shotcut-mlt.exe"
    'README.md'                   = "$repo\README.md"
    'tools/ffmpeg/bin/ffmpeg.exe' = "$ff\bin\ffmpeg.exe"
    'tools/ffmpeg/bin/ffprobe.exe'= "$ff\bin\ffprobe.exe"
    'tools/ffmpeg/LICENSE'        = "$ff\LICENSE"
    'tools/ffmpeg/README.txt'     = "$ff\README.txt"
}
foreach ($path in $files.Values) {
    $file = Get-Item -LiteralPath $path -Force
    if ($file -isnot [IO.FileInfo] -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $file.Length -eq 0) {
        throw "Expected a nonempty regular file: $path"
    }
}
$notice = [IO.File]::ReadAllText("$ff\README.txt")
if ($notice -notmatch '64-bit static Windows build from www\.gyan\.dev' -or
    $notice -notmatch 'Version: \S+-full_build-www\.gyan\.dev' -or
    $notice -notmatch 'License: GPL v3' -or
    $notice -notmatch 'Source Code: https://github\.com/FFmpeg/FFmpeg/commit/[a-f0-9]+' -or
    [IO.File]::ReadAllText("$ff\LICENSE") -notmatch 'GNU GENERAL PUBLIC LICENSE\s+Version 3, 29 June 2007') {
    throw 'Expected Gyan full static x64 FFmpeg with GPLv3 and source notices.'
}

if (Test-Path -LiteralPath $dist) { Assert-Directory $dist }
if ((Test-Path -LiteralPath $zip) -or (Test-Path -LiteralPath "$zip.sha256")) {
    throw "Refusing to replace existing archive or checksum: $zip"
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
if (-not $PSCmdlet.ShouldProcess($zip, 'Create portable ZIP and SHA-256 checksum')) { return }

[void][IO.Directory]::CreateDirectory($dist)
Assert-Directory $dist
# Stream directly into a unique new file; never clear a shared staging tree.
$temp = Join-Path $dist ([IO.Path]::GetRandomFileName())
$archive = [IO.Compression.ZipFile]::Open($temp, 'Create')
try {
    try {
        foreach ($entry in $files.GetEnumerator()) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $entry.Value, $entry.Key)
        }
    } finally {
        $archive.Dispose()
    }
    $hash = (Get-FileHash -LiteralPath $temp -Algorithm SHA256).Hash.ToLowerInvariant()
    $stream = [IO.File]::Open("$temp.sha256", 'CreateNew', 'Write')
    try {
        try {
            $bytes = [Text.Encoding]::ASCII.GetBytes("$hash  $name`n")
            $stream.Write($bytes, 0, $bytes.Length)
        } finally {
            $stream.Dispose()
        }
        [IO.File]::Move($temp, $zip)
        [IO.File]::Move("$temp.sha256", "$zip.sha256")
    } finally {
        [IO.File]::Delete("$temp.sha256")
    }
} finally {
    [IO.File]::Delete($temp)
}
Write-Output $zip, "$zip.sha256"
