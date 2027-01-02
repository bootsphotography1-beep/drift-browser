<#
.SYNOPSIS
    Build reproducible Windows release binaries and Inno Setup installers for floe.

.DESCRIPTION
    Packages floe for x64 and/or ARM64 using Inno Setup 6 (packaging/windows/floe.iss).
    Builds are UNSIGNED by default. To enable Azure Trusted Signing later, set:
      - FLOE_AZURE_SIGNING_ENDPOINT
      - FLOE_AZURE_SIGNING_ACCOUNT
      - FLOE_AZURE_SIGNING_CERT_PROFILE
    (optional: FLOE_TRUSTED_SIGNING_DLIB, FLOE_SIGNTOOL_PATH),
    or pass any custom command template with $f via FLOE_SIGN_COMMAND.

.PARAMETER Arch
    Target architecture(s): x64, arm64, or all. Defaults to x64.

.PARAMETER Toolchain
    Rust toolchain ABI: auto, msvc, or gnu.
    auto uses MSVC when MSVC tools + target are available, and falls back to GNU for x64.

.PARAMETER Version
    Override the version string read from Cargo.toml (useful for upgrade smoke tests).

.PARAMETER OutDir
    Directory where setup executables and SHA256SUMS.txt are written. Defaults to dist.

.PARAMETER SkipBuild
    Skip cargo build and package the existing release executable(s).

.PARAMETER RequireAll
    Fail if any requested architecture cannot be built on this host.

.EXAMPLE
    pwsh -File scripts/release-windows.ps1 -Arch x64
    pwsh -File scripts/release-windows.ps1 -Arch all -Toolchain msvc
#>
[CmdletBinding()]
param(
    [ValidateSet("x64", "arm64", "all")]
    [string]$Arch = "x64",

    [ValidateSet("auto", "msvc", "gnu")]
    [string]$Toolchain = "auto",

    [string]$Version = "",

    [string]$OutDir = "dist",

    [switch]$SkipBuild,

    [switch]$RequireAll
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $RepoRoot

function Ensure-CargoOnPath {
    $cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
    if ((Test-Path $cargoBin) -and ($env:PATH -notlike "*$cargoBin*")) {
        $env:PATH = "$cargoBin;$env:PATH"
    }
    foreach ($cmd in @("cargo", "rustup")) {
        if (-not (Get-Command $cmd -ErrorAction SilentlyContinue)) {
            throw "Required tool '$cmd' not found on PATH (checked $cargoBin)."
        }
    }
}

function Add-GnuToolsToPath {
    $w64Bin = Join-Path $env:USERPROFILE ".local\opt\w64devkit\bin"
    $driftGnu = Join-Path $env:USERPROFILE ".local\opt\drift-gnu"
    foreach ($dir in @($driftGnu, $w64Bin)) {
        if ((Test-Path $dir) -and ($env:PATH -notlike "*$dir*")) {
            $env:PATH = "$env:PATH;$dir"
        }
    }
    # w64devkit's ld.exe omits libgcc_eh.a, while rustup's self-contained
    # wrapper links against rustlib's libgcc_eh.a. Keep w64devkit's gcc.exe
    # strictly for C compilation via cc-rs.
    $sysroot = (& rustc --print sysroot).Trim()
    $selfContainedLinker = Join-Path $sysroot "lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained\x86_64-w64-mingw32-gcc.exe"
    if ((-not $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER) -and (Test-Path $selfContainedLinker)) {
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $selfContainedLinker
    }
    $w64Gcc = Join-Path $w64Bin "gcc.exe"
    if ((-not $env:CC_x86_64_pc_windows_gnu) -and (Test-Path $w64Gcc)) {
        $env:CC_x86_64_pc_windows_gnu = $w64Gcc
    }
}

function Find-Iscc {
    $onPath = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue
    if ($onPath) { return $onPath.Source }
    foreach ($candidate in @(
        (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"),
        "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
        "C:\Program Files\Inno Setup 6\ISCC.exe"
    )) {
        if (Test-Path $candidate) { return $candidate }
    }
    throw "Inno Setup 6 (ISCC.exe) not found. Install with: winget install --id JRSoftware.InnoSetup --scope user"
}

function Test-MsvcInstalled {
    if (Get-Command "cl.exe" -ErrorAction SilentlyContinue) { return $true }
    foreach ($vswhere in @(
        "C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe",
        "C:\Program Files\Microsoft Visual Studio\Installer\vswhere.exe"
    )) {
        if (Test-Path $vswhere) {
            foreach ($component in @(
                "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                "Microsoft.VisualStudio.Component.VC.Tools.ARM64"
            )) {
                $found = & $vswhere -latest -products * -requires $component -property installationPath 2>$null
                if ($found) { return $true }
            }
        }
    }
    return $false
}

function Get-RepoVersion {
    $match = Select-String -Path (Join-Path $RepoRoot "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if (-not $match) { throw "Could not read version from Cargo.toml" }
    return $match.Matches[0].Groups[1].Value
}

# Signed packaging is a separate gate from putting a setup in an update list.
# Check the actual payload machine. The Inno bootstrapper can be a different ISA.
function Assert-FloeSignedArtifact {
    param([string]$Path, [string]$Architecture, [string]$ReleaseVersion, [switch]$Setup)
    $signature = Get-AuthenticodeSignature -LiteralPath $Path
    if ($signature.Status -ne 'Valid' -or $signature.SignatureType -ne 'Authenticode') {
        throw "Missing or invalid embedded Authenticode signature."
    }
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $leaf = [BitConverter]::ToString($sha.ComputeHash($signature.SignerCertificate.RawData)).Replace('-', '')
    } finally { $sha.Dispose() }
    if ($leaf -ne $env:FLOE_WINDOWS_CERT_SHA256) { throw "Unapproved Windows signing certificate." }
    $info = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($Path)
    if ($info.ProductName -cne 'floe' -or $info.ProductVersion -cne $ReleaseVersion) {
        throw "Unexpected product or version."
    }
    if ($Setup) {
        if ($info.FileDescription -cne "floe Setup ($Architecture, $env:FLOE_RELEASE_COMMIT)") {
            throw "Wrong setup target or source revision."
        }
        return
    }
    if ($info.OriginalFilename -cne 'floe.exe') { throw "Wrong application." }
    $reader = [System.IO.BinaryReader]::new([System.IO.File]::OpenRead($Path))
    try {
        if ($reader.ReadUInt16() -ne 0x5A4D) { throw "Missing DOS header." }
        $reader.BaseStream.Position = 0x3c
        $reader.BaseStream.Position = $reader.ReadUInt32()
        $machine = if ($Architecture -eq 'arm64') { 0xAA64 } else { 0x8664 }
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne $machine) {
            throw "Wrong PE architecture."
        }
    } finally { $reader.Dispose() }
}

function Get-SigningConfig {
    # Returns @{ Enabled = $bool; CommandTemplate = string; TempFiles = string[] }
    # CommandTemplate uses $f as the placeholder for the quoted file path.
    $tempFiles = New-Object System.Collections.Generic.List[string]

    if (-not [string]::IsNullOrWhiteSpace($env:FLOE_SIGN_COMMAND)) {
        return @{
            Enabled         = $true
            CommandTemplate = $env:FLOE_SIGN_COMMAND
            TempFiles       = $tempFiles
            Label           = "FLOE_SIGN_COMMAND"
        }
    }

    $endpoint = $env:FLOE_AZURE_SIGNING_ENDPOINT
    $account = $env:FLOE_AZURE_SIGNING_ACCOUNT
    $profile = $env:FLOE_AZURE_SIGNING_CERT_PROFILE
    if ($endpoint -and $account -and $profile) {
        $signtool = if ($env:FLOE_SIGNTOOL_PATH) { $env:FLOE_SIGNTOOL_PATH } else {
            $found = Get-Command "signtool.exe" -ErrorAction SilentlyContinue
            if ($found) { $found.Source } else { throw "signtool.exe not found; set FLOE_SIGNTOOL_PATH." }
        }
        $dlib = if ($env:FLOE_TRUSTED_SIGNING_DLIB) { $env:FLOE_TRUSTED_SIGNING_DLIB } else {
            throw "Azure Trusted Signing requires FLOE_TRUSTED_SIGNING_DLIB pointing to Azure.CodeSigning.Dlib.dll."
        }
        $metaPath = Join-Path ([System.IO.Path]::GetTempPath()) ("floe-azure-signing-" + [guid]::NewGuid().ToString("N") + ".json")
        $meta = @{
            Endpoint                  = $endpoint
            CodeSigningAccountName    = $account
            CertificateProfileName    = $profile
            CorrelationId             = "floe-windows-release"
        } | ConvertTo-Json
        [System.IO.File]::WriteAllText($metaPath, $meta)
        $tempFiles.Add($metaPath)

        $cmd = "`"$signtool`" sign /v /fd SHA256 /tr http://timestamp.acs.microsoft.com /td SHA256 /dlib `"$dlib`" /dmdf `"$metaPath`" `$f"
        return @{
            Enabled         = $true
            CommandTemplate = $cmd
            TempFiles       = $tempFiles
            Label           = "Azure Trusted Signing"
        }
    }

    return @{
        Enabled         = $false
        CommandTemplate = ""
        TempFiles       = $tempFiles
        Label           = "unsigned"
    }
}

function Invoke-SignFile {
    param(
        [hashtable]$Signing,
        [string]$FilePath
    )
    if (-not $Signing.Enabled) { return }
    $resolved = "`"$FilePath`""
    $cmdLine = $Signing.CommandTemplate.Replace('$f', $resolved)
    Write-Host "Signing $FilePath via $($Signing.Label)..."
    & cmd.exe /c $cmdLine
    if ($LASTEXITCODE -ne 0) {
        throw "Code signing failed for $FilePath (exit code $LASTEXITCODE)."
    }
}

function Resolve-TargetSpec {
    param(
        [string]$TargetArch,
        [string]$RequestedToolchain,
        [string[]]$InstalledTargets,
        [bool]$HasMsvc
    )
    $msvcTriple = if ($TargetArch -eq "x64") { "x86_64-pc-windows-msvc" } else { "aarch64-pc-windows-msvc" }
    $gnuTriple = if ($TargetArch -eq "x64") { "x86_64-pc-windows-gnu" } else { $null }

    if ($RequestedToolchain -eq "msvc") {
        if (-not $HasMsvc) {
            return @{ Supported = $false; Reason = "MSVC Build Tools (cl.exe / Windows SDK) not found on this host." }
        }
        if ($InstalledTargets -notcontains $msvcTriple) {
            return @{ Supported = $false; Reason = "Rust target '$msvcTriple' is not installed. Run: rustup target add $msvcTriple" }
        }
        return @{ Supported = $true; Triple = $msvcTriple; Abi = "msvc" }
    }

    if ($RequestedToolchain -eq "gnu") {
        if (-not $gnuTriple) {
            return @{ Supported = $false; Reason = "GNU target is not configured for ARM64. Use -Toolchain msvc." }
        }
        if ($InstalledTargets -notcontains $gnuTriple) {
            return @{ Supported = $false; Reason = "Rust target '$gnuTriple' is not installed. Run: rustup target add $gnuTriple" }
        }
        return @{ Supported = $true; Triple = $gnuTriple; Abi = "gnu" }
    }

    # auto mode
    if ($HasMsvc -and ($InstalledTargets -contains $msvcTriple)) {
        return @{ Supported = $true; Triple = $msvcTriple; Abi = "msvc" }
    }
    if ($gnuTriple -and ($InstalledTargets -contains $gnuTriple)) {
        return @{ Supported = $true; Triple = $gnuTriple; Abi = "gnu" }
    }
    if ($TargetArch -eq "arm64") {
        return @{ Supported = $false; Reason = "MSVC Build Tools and/or Rust target '$msvcTriple' are not installed on this host." }
    }
    return @{ Supported = $false; Reason = "Neither '$msvcTriple' (with MSVC Build Tools) nor '$gnuTriple' is installed." }
}

$signing = $null
try {
    Ensure-CargoOnPath
    $iscc = Find-Iscc
    $signing = Get-SigningConfig
    $hasMsvc = Test-MsvcInstalled
    $installedTargets = @(& rustup target list --installed)
    $pkgVersion = if ([string]::IsNullOrWhiteSpace($Version)) { Get-RepoVersion } else { $Version }

    if ($signing.Enabled) {
        $head = git rev-parse --verify HEAD
        if ($LASTEXITCODE -or !$head -or $head -cne $env:FLOE_RELEASE_COMMIT) { throw "Unreviewed revision." }
        $tag = git rev-parse --verify "refs/tags/v$pkgVersion^{commit}"
        if ($LASTEXITCODE -or $tag -cne $head) { throw "Release tag mismatch." }
        $changes = git status --porcelain --untracked-files=all
        if ($LASTEXITCODE -or $changes -or $SkipBuild -or $pkgVersion -cne (Get-RepoVersion)) {
            throw "Signed packages require a clean tagged build without overrides."
        }
        if ($env:FLOE_WINDOWS_CERT_SHA256 -notmatch '^[0-9a-fA-F]{64}$') { throw "Pin the approved leaf certificate." }
    }
    $arches = if ($Arch -eq "all") { @("x64", "arm64") } else { @($Arch) }
    $outPath = if ([System.IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $RepoRoot $OutDir }
    New-Item -ItemType Directory -Force -Path $outPath | Out-Null

    Write-Host "floe Windows release packaging"
    Write-Host "  Version:   $pkgVersion"
    Write-Host "  Arch(es):  $($arches -join ', ')"
    Write-Host "  Toolchain: $Toolchain (MSVC tools detected: $hasMsvc)"
    Write-Host "  Signing:   $($signing.Label)"
    Write-Host "  Inno:      $iscc"
    Write-Host "  Output:    $outPath"

    $builtArtifacts = New-Object System.Collections.Generic.List[string]
    $skipped = New-Object System.Collections.Generic.List[string]

    foreach ($a in $arches) {
        $spec = Resolve-TargetSpec -TargetArch $a -RequestedToolchain $Toolchain -InstalledTargets $installedTargets -HasMsvc $hasMsvc
        if (-not $spec.Supported) {
            $msg = "[$a] Skipped: $($spec.Reason)"
            if ($RequireAll -or ($Arch -ne "all")) {
                throw $msg
            }
            Write-Warning $msg
            $skipped.Add($msg)
            continue
        }

        $triple = $spec.Triple
        $abi = $spec.Abi
        Write-Host ""
        Write-Host "==> Packaging $a ($triple, abi=$abi)"

        if ($abi -eq "gnu") {
            Add-GnuToolsToPath
        }

        $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $RepoRoot "target" }
        $releaseDir = Join-Path $targetDir "$triple\release"
        $defaultReleaseDir = Join-Path $targetDir "release"

        if (-not $SkipBuild) {
            & cargo build --locked --release --target $triple
            if ($LASTEXITCODE -ne 0) {
                throw "cargo build failed for $triple (exit code $LASTEXITCODE)."
            }
        }

        $exePath = Join-Path $releaseDir "floe.exe"
        if (-not (Test-Path $exePath) -and $SkipBuild -and (Test-Path (Join-Path $defaultReleaseDir "floe.exe"))) {
            $releaseDir = $defaultReleaseDir
            $exePath = Join-Path $releaseDir "floe.exe"
        }
        if (-not (Test-Path $exePath)) {
            throw "Release executable not found: $exePath"
        }

        # Stage artifacts per arch so signing never mutates cargo's output dir.
        $stageDir = Join-Path $targetDir "windows-package\$a"
        if (Test-Path $stageDir) { Remove-Item -Recurse -Force $stageDir }
        New-Item -ItemType Directory -Force -Path $stageDir | Out-Null

        $stagedExe = Join-Path $stageDir "floe.exe"
        Copy-Item -Path $exePath -Destination $stagedExe -Force
        Invoke-SignFile -Signing $signing -FilePath $stagedExe

        $isccArgs = @(
            "/DAppVersion=$pkgVersion",
            "/DAppArch=$a",
            "/DAppExe=$stagedExe",
            "/DOutputDir=$outPath"
        )

        # GNU builds dynamically link WebView2Loader.dll; MSVC builds link WebView2LoaderStatic.lib.
        if ($abi -eq "gnu") {
            $loaderCandidate = Get-ChildItem -Path (Join-Path $releaseDir "build\webview2-com-sys") -Filter "WebView2Loader.dll" -Recurse -ErrorAction SilentlyContinue |
                Where-Object { $_.FullName -match "\\out\\$a\\WebView2Loader\.dll$" } |
                Select-Object -First 1
            if (-not $loaderCandidate) {
                throw "Could not locate WebView2Loader.dll for $a under $releaseDir\build\webview2-com-sys."
            }
            $stagedLoader = Join-Path $stageDir "WebView2Loader.dll"
            Copy-Item -Path $loaderCandidate.FullName -Destination $stagedLoader -Force
            Invoke-SignFile -Signing $signing -FilePath $stagedLoader
            $isccArgs += "/DLoaderDll=$stagedLoader"
        }

        if ($signing.Enabled) {
            Assert-FloeSignedArtifact $stagedExe $a $pkgVersion
            $isccArgs += "/DSourceRevision=$env:FLOE_RELEASE_COMMIT"
            # Inno Setup substitutes $f inside /Sfloe=<command>.
            $isccArgs += "/Sfloe=$($signing.CommandTemplate)"
            $isccArgs += "/DSignToolCmd=1"
        }

        $issPath = Join-Path $RepoRoot "packaging\windows\floe.iss"
        $isccArgs += $issPath

        & $iscc @isccArgs
        if ($LASTEXITCODE -ne 0) {
            throw "ISCC failed for $a (exit code $LASTEXITCODE)."
        }

        $setupExe = Join-Path $outPath "floe-$pkgVersion-windows-$a-setup.exe"
        if (-not (Test-Path $setupExe)) {
            throw "Expected installer not produced: $setupExe"
        }
        if ($signing.Enabled) { Assert-FloeSignedArtifact $setupExe $a $pkgVersion -Setup }
        $builtArtifacts.Add($setupExe)
    }

    if ($builtArtifacts.Count -eq 0) {
        throw "No Windows installers were produced."
    }

    $hashFile = Join-Path $outPath "SHA256SUMS.txt"
    $hashLines = foreach ($artifact in $builtArtifacts) {
        $hash = (Get-FileHash -Path $artifact -Algorithm SHA256).Hash.ToLowerInvariant()
        $name = Split-Path -Leaf $artifact
        "$hash  $name"
    }
    Set-Content -Path $hashFile -Value $hashLines -Encoding ascii

    Write-Host ""
    Write-Host "Produced installers:"
    foreach ($artifact in $builtArtifacts) {
        $item = Get-Item $artifact
        $hash = (Get-FileHash -Path $artifact -Algorithm SHA256).Hash.ToLowerInvariant()
        Write-Host ("  {0}  ({1:N0} bytes)  SHA256={2}" -f $item.FullName, $item.Length, $hash)
    }
    Write-Host "Checksums written to: $hashFile"
    if ($skipped.Count -gt 0) {
        Write-Host "Skipped architectures:"
        foreach ($s in $skipped) { Write-Host "  $s" }
    }
}
finally {
    if ($signing -and $signing.TempFiles) {
        foreach ($f in $signing.TempFiles) {
            if (Test-Path $f) { Remove-Item -Force $f -ErrorAction SilentlyContinue }
        }
    }
    Pop-Location
}
