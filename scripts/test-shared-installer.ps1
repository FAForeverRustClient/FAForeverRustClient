# Run only on a fresh GitHub-hosted runner. Installation changes the current
# user's registered programs, shortcuts, protocol and replay associations.
$ErrorActionPreference = 'Stop'
if ($env:FAF_CI_HOST -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'The installer upgrade check requires a disposable Windows runner.'
}

$root = Join-Path $env:RUNNER_TEMP 'FAF upgrade test'
New-Item -ItemType Directory -Path $root | Out-Null
$install = Join-Path $root 'FAForever Client'
$classic = Join-Path $install 'faforever-rust-client.exe'
$native = Join-Path $install 'faforever-client-native.exe'
$previous = Join-Path $root 'previous.exe'
$setup = @(Get-ChildItem -LiteralPath 'target/release/bundle/nsis' -Filter '*-setup.exe' -File)
if ($setup.Count -ne 1) { throw "Expected one NSIS package, found $($setup.Count)" }

function Install-ClientPackage([string]$Path, [switch]$Update) {
    $flags = '/S'
    $lock = $null
    if ($Update) {
        # Simulate the native executable still closing. The installer's
        # preinstall hook must wait until Windows allows replacement.
        $lock = [System.IO.File]::Open($native, 'CreateNew', 'ReadWrite', 'Read')
        $flags = '/S /UPDATE'
    }
    try {
        # NSIS requires the unquoted destination to be the last argument.
        $process = Start-Process -FilePath $Path -ArgumentList "$flags /D=$install" -WindowStyle Hidden -PassThru
        if ($Update -and $process.WaitForExit(6000)) {
            throw 'The upgrade exited while the native executable was locked.'
        }
    } finally {
        if ($lock) { $lock.Dispose() }
    }
    if (!$process.WaitForExit(180000)) { throw "Installer timed out: $Path" }
    if ($process.ExitCode -ne 0) { throw "Installer returned $($process.ExitCode): $Path" }
}

function Get-ClassicPackageHash([string]$Path) {
    # Tauri CLI 2.11.2 patches the first bundle token for NSIS and then
    # restores the standalone binary (tauri-bundler/src/bundle.rs).
    # Reproduce that change on a copy so every installed byte is checked.
    $bytes = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Path).Path)
    $token = '__TAURI_BUNDLE_TYPE_VAR_UNK'
    # Latin-1 maps each byte to one character, keeping the offset exact.
    $offset = [Text.Encoding]::Latin1.GetString($bytes).IndexOf($token, [StringComparison]::Ordinal)
    if ($offset -lt 0) { throw "Missing Tauri bundle token in $Path. Check the pinned CLI version." }
    [Text.Encoding]::ASCII.GetBytes('__TAURI_BUNDLE_TYPE_VAR_NSS').CopyTo($bytes, $offset)
    return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
}

# Pin both the release and its published SHA-256 before running the installer.
Invoke-WebRequest -Uri 'https://github.com/FAForeverRustClient/FAForeverRustClient/releases/download/v1.1.0/FAForever.Client_1.1.0_x64-setup.exe' -OutFile $previous
if ((Get-FileHash -LiteralPath $previous).Hash -ne '76bc471cbea80f96bbd055ce2c6da4e089ffd85c51b9a72fb7e43dbd24c3d585') {
    throw 'Unexpected 1.1.0 installer hash.'
}
Install-ClientPackage $previous
if (!(Test-Path -LiteralPath $classic -PathType Leaf) -or (Test-Path -LiteralPath $native)) {
    throw 'Expected a classic-only 1.1.0 installation.'
}

Install-ClientPackage $setup[0].FullName -Update
$expectedClassic = Get-ClassicPackageHash 'target/release/faforever-rust-client.exe'
if ((Get-FileHash -LiteralPath $classic).Hash -ne $expectedClassic) {
    throw "Installed executable differs from the expected NSIS build: $classic"
}
$expectedNative = (Get-FileHash -LiteralPath 'gpui-client/target/release/faf-gpui.exe').Hash
if ((Get-FileHash -LiteralPath $native).Hash -ne $expectedNative) {
    throw "Installed executable differs from the build: $native"
}
foreach ($name in 'faf-uid.exe', 'faf-pioneer.exe', 'exp-java-ice-adapter/faf-ice-adapter.jar', 'jre/bin/java.exe', 'steam/steam_api64.dll') {
    if (!(Test-Path -LiteralPath (Join-Path $install "natives/$name") -PathType Leaf)) {
        throw "Missing bundled helper: $name"
    }
}
# The shared launcher must still receive both links and replay paths.
$classes = 'Registry::HKEY_CURRENT_USER\Software\Classes'
foreach ($handler in 'faf', '.fafreplay', '.scfareplay') {
    $id = $handler
    if ($handler.StartsWith('.')) {
        $id = (Get-Item -LiteralPath "$classes\$handler").GetValue('')
        if (!$id) { throw "Missing file association for $handler" }
    }
    $command = (Get-Item -LiteralPath "$classes\$id\shell\open\command").GetValue('')
    if ($command -ne ('"{0}" "%1"' -f $classic)) {
        throw "Unexpected launch command for $handler - $command"
    }
}
Write-Output '1.1.0 upgraded with both executables and their shared helpers.'
