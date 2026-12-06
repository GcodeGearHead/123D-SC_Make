# Builds the plugin into dist\<id>\, the package folder, and dist\<id>.zip, the file you install
# and release. The zip holds the package without its tests. <id> is plugin.json's "id".
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

$id = (Get-Content plugin.json -Raw | ConvertFrom-Json).id
if (-not $id) { throw 'plugin.json has no "id"' }

cargo build --release --target wasm32-unknown-unknown
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$package = Join-Path dist $id
Remove-Item -Recurse -Force $package, "$package.zip" -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $package | Out-Null
wasm-tools component new target/wasm32-unknown-unknown/release/plugin.wasm -o (Join-Path $package plugin.wasm)
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Copy-Item plugin.json $package
if (Test-Path tests) { Copy-Item -Recurse tests $package }
# Copy runtime assets referenced by the plugin. Project images and test fixtures are not package assets.
if (Test-Path assets) {
    $assetRoot = (Resolve-Path assets).Path
    Get-ChildItem $assetRoot -Recurse -File | Where-Object {
        $_.FullName -notmatch '[\\/](images|test_files)[\\/]'
    } | ForEach-Object {
        $relative = $_.FullName.Substring($assetRoot.Length + 1)
        $destination = Join-Path (Join-Path $package 'assets') $relative
        New-Item -ItemType Directory -Force (Split-Path $destination) | Out-Null
        Copy-Item $_.FullName $destination
    }
}

# The zip's paths use `/`, which SolidCraft requires. Compress-Archive in Windows PowerShell 5.1
# writes `\` for files in folders, such as assets\icon.svg, so the zip is written here instead.
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$root = (Resolve-Path $package).Path
$zip = [System.IO.Compression.ZipFile]::Open((Join-Path (Resolve-Path dist).Path "$id.zip"), 'Create')
try {
    Get-ChildItem $root -Recurse -File | ForEach-Object {
        $name = $_.FullName.Substring($root.Length + 1).Replace('\', '/')
        if (-not $name.StartsWith('tests/')) {
            [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $_.FullName, $name, 'Optimal')
        }
    }
} finally {
    $zip.Dispose()
}

$packageVersion = (Get-Content (Join-Path $package 'plugin.json') -Raw | ConvertFrom-Json).version
if ($packageVersion -notmatch '^\d+\.\d+\.\d+$') {
    throw "Package has an invalid or missing version: $packageVersion"
}
$roadmapPath = Join-Path (Get-Location).Path 'ROADMAP.md'
$roadmapText = [System.IO.File]::ReadAllText($roadmapPath)
$versionHeading = '(?m)^## Available in [^\r\n]+'
if ([regex]::Matches($roadmapText, $versionHeading).Count -ne 1) {
    throw 'ROADMAP.md must contain exactly one "## Available in <version>" heading.'
}
$roadmapText = [regex]::Replace($roadmapText, $versionHeading, "## Available in $packageVersion", 1)
[System.IO.File]::WriteAllText($roadmapPath, $roadmapText, [System.Text.UTF8Encoding]::new($false))

Write-Output "Built $package\ and $package.zip"
