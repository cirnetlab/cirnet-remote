#Requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $Selection,
    [ValidateNotNullOrEmpty()][string] $OutputParent,
    [ValidateNotNullOrEmpty()][string] $QualifiedSimulatorCandidate,
    [ValidatePattern('^[a-f0-9]{64}$')][string] $QualifiedSimulatorManifestSha256,
    [switch] $Offline
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-StrictMode -Version Latest

if (-not $IsWindows -or $env:VSCMD_ARG_TGT_ARCH -ne 'x64') {
    throw 'Run from an x64 MSVC developer PowerShell.'
}
if ([bool]$QualifiedSimulatorCandidate -ne [bool]$QualifiedSimulatorManifestSha256) {
    throw 'Supply both the qualified Simulator candidate directory and its reviewed manifest SHA-256.'
}
$workspace = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$repoNames = @(
    'cirnet-contracts', 'cirnet-simulator', 'cirnet-hardware',
    'cirnet-remote', 'cirnet-interface', 'cirnet-embedded-hardware',
    'cirnet-database'
)
$roots = @($repoNames | ForEach-Object { Join-Path $workspace $_ })
$allocator = Join-Path $roots[0] 'tools/artifact-paths/cirnet_artifact_paths/artifact-paths.mjs'
$context = @{ owner = 'cirnet-native-candidate'; roots = $roots } | ConvertTo-Json -Compress
if ($null -eq $env:CIRNET_LOCAL_STORAGE_ROOT) {
    if (!$OutputParent) { throw 'Supply -OutputParent or configure CIRNET_LOCAL_STORAGE_ROOT.' }
    $env:CIRNET_ARTIFACTS_SESSION = $env:NETCIRCUIT_ARTIFACTS_SESSION = $null
}
elseif ($env:CIRNET_ARTIFACTS_CONTEXT -or $env:NETCIRCUIT_ARTIFACTS_CONTEXT) {
    $inherited = node $allocator --context-info
    $expected = node $allocator --context-info --context $context
    if ($inherited -cne $expected) { throw 'The inherited artifact context does not own this native candidate.' }
}
$env:CIRNET_ARTIFACTS_CONTEXT = $env:NETCIRCUIT_ARTIFACTS_CONTEXT = $context
if ($OutputParent -and $null -eq $env:CIRNET_LOCAL_STORAGE_ROOT) {
    $OutputParent = (Resolve-Path -LiteralPath $OutputParent).Path
}
$Selection = (Resolve-Path -LiteralPath $Selection).Path
node (Join-Path $PSScriptRoot 'native-source-selection.mjs') check $Selection
$session = if ($OutputParent) { node $allocator --directory $OutputParent } else { node $allocator }
if (Test-Path -LiteralPath (Join-Path $session 'selection.json')) {
    throw 'This candidate session already has a source selection. Verify its assembly receipt or choose a fresh session.'
}
$env:CIRNET_ARTIFACTS_SESSION = $env:NETCIRCUIT_ARTIFACTS_SESSION = $session
$env:CIRNET_ARTIFACTS_DIR = $env:NETCIRCUIT_ARTIFACTS_DIR = Split-Path -Parent $session
Write-Host "Candidate build session $session"
$selectionPath = Join-Path $session 'selection.json'
$selectionBytes = [IO.File]::ReadAllBytes($Selection)
$selectionFile = [IO.File]::Open($selectionPath, 'CreateNew', 'Write', 'None')
try { $selectionFile.Write($selectionBytes) } finally { $selectionFile.Dispose() }
$sources = Join-Path $session 'src'
node (Join-Path $PSScriptRoot 'native-source-selection.mjs') stage $selectionPath $sources
$lockedSources = Get-Content -LiteralPath $selectionPath -Raw | ConvertFrom-Json -AsHashtable

$contracts = Join-Path $sources $repoNames[0]
$simulator = Join-Path $sources $repoNames[1]
$hardware = Join-Path $sources $repoNames[2]
$remote = Join-Path $sources $repoNames[3]
$web = Join-Path $sources $repoNames[4]
$embedded = Join-Path $sources $repoNames[5]
$target = 'x86_64-pc-windows-msvc'
$env:CARGO_TARGET_DIR = Join-Path $session 'target'
$env:CARGO_ENCODED_RUSTFLAGS = "-C$([char]31)target-feature=+crt-static"
$env:CIRNET_CANDIDATE_NPM = npm.cmd --version
$env:CIRNET_ARTIFACTS_CLI = Join-Path $contracts 'tools/artifact-paths/cirnet_artifact_paths/artifact-paths.mjs'
$env:CIRNET_ARTIFACT_PATHS_MODULE = [Uri]::new($env:CIRNET_ARTIFACTS_CLI).AbsoluteUri
$env:TEMP = $env:TMP = Join-Path $session 'tmp'
$null = New-Item -ItemType Directory -Path $env:TEMP
if ($Offline) {
    $env:CARGO_NET_OFFLINE = 'true'
    $env:npm_config_offline = 'true'
}

function In-Directory([string] $Directory, [scriptblock] $Action) {
    Push-Location -LiteralPath $Directory
    try { & $Action } finally { Pop-Location }
}
function Get-Sha([string] $Path) {
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}
function Write-Json([string] $Path, $Value) {
    $Value | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath $Path -Encoding utf8
}
function Build-Service([string] $Root, [string] $Binary) {
    In-Directory $Root { cargo.exe build --locked --release --target $target --bin $Binary }
}

$version = (Get-Content -LiteralPath (Join-Path $remote 'Cargo.toml') |
    Select-String '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if ($version -cnotmatch '^\d+\.\d+\.\d+-dev\.\d+$') { throw 'Expected a next-generation development version.' }
$contractPackage = Join-Path $session 'contracts'
$contractReceipt = Join-Path $contractPackage 'contracts-native-manifest.json'
In-Directory $contracts { node scripts/package-native.mjs $contractPackage }
$contractHash = Get-Sha $contractReceipt
$contractCrate = Join-Path $env:CARGO_TARGET_DIR "package/cirnet-contracts-native-$version.crate"
In-Directory $contracts { node scripts/check-native-package.mjs $contractPackage $contractCrate }
$env:CIRNET_CONTRACTS_ROOT = Join-Path $contractPackage 'resources'
node (Join-Path $contracts 'tools/codegen/generate-native-catalog.mjs') $contracts (Join-Path $session 'native-catalog')

if ($QualifiedSimulatorCandidate) {
    $qualified = (Resolve-Path -LiteralPath $QualifiedSimulatorCandidate).Path
    node (Join-Path $PSScriptRoot 'verify-native-windows.mjs') $qualified $QualifiedSimulatorManifestSha256
    $manifest = Get-Content -LiteralPath (Join-Path $qualified 'native-manifest.json') -Raw | ConvertFrom-Json -AsHashtable
    $previous = $manifest.repositories[$repoNames[1]]
    $selected = $lockedSources.repositories[$repoNames[1]]
    $previousSelection = (Get-Content -LiteralPath (Join-Path $qualified 'receipts/source-selection.json') -Raw |
        ConvertFrom-Json -AsHashtable).repositories[$repoNames[1]]
    $licensePath = '^(LICENSE|LICENSING\.md|LICENSE-APACHE|LICENSE-GNU-3\.0|LICENSES/(Apache-2\.0|GPL-3\.0)\.txt)$'
    $previousBuildInputs = @($previousSelection.files | Where-Object { $_.path -cnotmatch $licensePath } |
        ForEach-Object { "$($_.path) $($_.size) $($_.sha256)" })
    $selectedBuildInputs = @($selected.files | Where-Object { $_.path -cnotmatch $licensePath } |
        ForEach-Object { "$($_.path) $($_.size) $($_.sha256)" })
    $msvc = Split-Path -Leaf $env:VCToolsInstallDir.TrimEnd('\', '/')
    $windowsSdk = $env:WindowsSDKVersion.TrimEnd('\', '/')
    $cmake = (cmake.exe --version)[0]
    if ($manifest.version -cne $version -or $previous.dirty -or $selected.dirty -or
        $previous.baseRevision -cne $previousSelection.baseRevision -or $previous.sourceSha256 -cne $previousSelection.sourceSha256 -or
        ($previousBuildInputs -join "`n") -cne ($selectedBuildInputs -join "`n") -or
        $manifest.toolchain.crt -cne 'static' -or $manifest.toolchain.msvc -cne $msvc -or
        $manifest.toolchain.windowsSdk -cne $windowsSdk -or $manifest.toolchain.cmake -cne $cmake) {
        throw 'The qualified Simulator source or build toolchain differs from this candidate.'
    }
    $workerPath = 'bin/cirnet-simulator-worker.exe'
    $workerRecord = @($manifest.files | Where-Object { $_.path -ceq $workerPath })
    if ($workerRecord.Count -ne 1) { throw 'The qualified candidate must contain one Simulator worker.' }
    $simBin = (New-Item -ItemType Directory -Path (Join-Path $session 'sim/bin') -Force).FullName
    $worker = Join-Path $simBin 'cirnet-simulator-worker.exe'
    Copy-Item -LiteralPath (Join-Path $qualified $workerPath) -Destination $worker
    if ((Get-Sha $worker) -cne $workerRecord[0].sha256) { throw 'Simulator worker changed during reuse.' }
    Write-Json (Join-Path $session 'simulator-reuse.json') @{
        qualifiedManifestSha256 = $QualifiedSimulatorManifestSha256
        qualifiedRevision = $previous.baseRevision
        selectedRevision = $selected.baseRevision
        workerSha256 = $workerRecord[0].sha256
    }
    Write-Host "Reused verified Simulator worker $($workerRecord[0].sha256)"
} else {
    $simBuild = Join-Path $session 'sim-build'
    cmake.exe -S $simulator -B $simBuild -G 'Visual Studio 17 2022' -A x64
    cmake.exe --build $simBuild --config Release
    cmake.exe --install $simBuild --config Release --prefix (Join-Path $session 'sim')
}

Build-Service $hardware 'cirnet-hardware'
Build-Service $remote 'cirnet-remote'
$nativeProject = Join-Path $web 'tools/native-project'
if (Test-Path -LiteralPath (Join-Path $nativeProject 'Cargo.toml') -PathType Leaf) {
    Build-Service $nativeProject 'cirnet-native-project'
}
$remoteBinary = Join-Path $env:CARGO_TARGET_DIR "$target/release/cirnet-remote.exe"
$openapi = Join-Path $session 'remote-openapi.json'
& $remoteBinary --export-openapi > $openapi

$sdk = Join-Path $session 'sdk'
$sdkTools = Join-Path $session 'sdk-tools'
$null = New-Item -ItemType Directory -Path $sdkTools
$sdkSource = Join-Path $contracts 'packages/public-sdk'
foreach ($file in @('package.json', 'package-lock.json')) {
    Copy-Item -LiteralPath (Join-Path $sdkSource $file) -Destination $sdkTools
}
In-Directory $sdkTools { npm.cmd ci --ignore-scripts --no-audit --no-fund }
In-Directory $contracts {
    node scripts/check_public_sdk.mjs --native-bundle $contractPackage --native-bundle-sha256 $contractHash `
        --native-crate $contractCrate --remote-openapi $openapi --node-tools $sdkTools --output $sdk
}
$sdkArchive = Join-Path $sdk "cirnet-contracts-$version.tgz"
$devArchive = Join-Path $sdk "cirnet-artifact-paths-$version.tgz"
$allocatorPackage = Join-Path $contracts 'packages/artifact-paths'
if (!(Test-Path -LiteralPath (Join-Path $allocatorPackage 'package.json') -PathType Leaf)) {
    $allocatorPackage = Join-Path $contracts 'tools/artifact-paths'
}
In-Directory $allocatorPackage { npm.cmd pack --ignore-scripts --pack-destination $sdk }

$interfaceInput = Join-Path $session 'interface-input.json'
Write-Json $interfaceInput @{
    npm = @{ path = $sdkArchive; sha256 = Get-Sha $sdkArchive }
    dev_npm = @{ path = $devArchive; sha256 = Get-Sha $devArchive }
    native_crate = @{ path = $contractCrate; sha256 = Get-Sha $contractCrate }
    remote_openapi = @{ path = $openapi; sha256 = Get-Sha $openapi }
}
In-Directory $web {
    node scripts/bootstrap-contracts.mjs --manifest $interfaceInput | Out-Null
    npm.cmd ci --ignore-scripts --no-audit --no-fund
    npm.cmd run build
}
$interfaceSource = $lockedSources.repositories[$repoNames[4]]
Write-Json (Join-Path $web 'dist/interface-artifact.json') @{
    name = $repoNames[4]; kind = 'static'; version = $version
    sourceFingerprint = $interfaceSource.sourceSha256
    contractsSha256 = Get-Sha $sdkArchive
    contractsCrateSha256 = Get-Sha $contractCrate
    remoteOpenapiSha256 = Get-Sha $openapi
}

$embeddedArchive = Join-Path $session "cirnet-embedded-hardware-$version-native-source.tar.gz"
$embeddedSource = $lockedSources.repositories[$repoNames[5]]
$embeddedProvenance = Join-Path $session 'embedded-source.json'
Write-Json $embeddedProvenance @{
    repository = "https://github.com/cirnetlab/$($repoNames[5]).git"
    revision = $embeddedSource.baseRevision
    sourceSha256 = $embeddedSource.sourceSha256
    uncommittedMigration = $embeddedSource.dirty
}
$env:CIRNET_ARTIFACTS_CLI_SHA256 = Get-Sha $env:CIRNET_ARTIFACTS_CLI
In-Directory $embedded {
    node scripts/build-source.mjs --output $embeddedArchive --contracts-receipt $contractReceipt `
        --contracts-sha256 $contractHash --provenance $embeddedProvenance
}

In-Directory $remote { node scripts/package-native-windows.mjs $session }
$result = Get-Content -LiteralPath (Join-Path $session 'assembly-result.json') -Raw | ConvertFrom-Json
node (Join-Path $remote 'scripts/verify-native-windows.mjs') $result.directory $result.manifestSha256
