# Upgrades the published 1.2.1, which carried the classic and the native
# client, to the installer built from this tree, then uninstalls it and
# installs it afresh.
#
# Run only on a fresh GitHub-hosted runner. Installation changes the current
# user's registered programs, shortcuts, protocol and replay associations.
$ErrorActionPreference = 'Stop'
if ($env:FAF_CI_HOST -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'The installer upgrade check requires a disposable Windows runner.'
}

$root = Join-Path $env:RUNNER_TEMP 'FAF upgrade test'
New-Item -ItemType Directory -Path $root | Out-Null
$install = Join-Path $root 'FAForever Client'
# The native client takes over the classic one's name; its own is gone.
$client = Join-Path $install 'faforever-rust-client.exe'
$oldNative = Join-Path $install 'faforever-client-native.exe'
$previous = Join-Path $root 'previous.exe'
$bundle = 'target/native-installer/release/bundle'
$setup = @(Get-ChildItem -LiteralPath "$bundle/nsis" -Filter '*_x64-setup.exe' -File)
if ($setup.Count -ne 1) { throw "Expected one NSIS package, found $($setup.Count)" }
$msi = @(Get-ChildItem -LiteralPath "$bundle/msi" -Filter '*_x64_en-US.msi' -File)
if ($msi.Count -ne 1) { throw "Expected one MSI package, found $($msi.Count)" }
$expected = (Get-FileHash -LiteralPath 'gpui-client/target/release/faf-gpui.exe').Hash
$version = (Get-Content -Raw 'src-tauri/tauri.conf.json' | ConvertFrom-Json).version

$shell = New-Object -ComObject WScript.Shell
$startMenu = Join-Path ([Environment]::GetFolderPath('Programs')) 'FAForever Client.lnk'
$desktop = Join-Path ([Environment]::GetFolderPath('Desktop')) 'FAForever Client.lnk'
$taskbar = Join-Path $env:APPDATA 'Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar'
$nativePin = Join-Path $taskbar 'FAForever native.lnk'
$otherPin = Join-Path $taskbar 'Another program.lnk'
$classes = 'Registry::HKEY_CURRENT_USER\Software\Classes'
$uninstallKey = 'Registry::HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\FAForever Client'

function Wait-Installer($Process, [string]$Name) {
    if (!$Process.WaitForExit(180000)) { throw "Timed out: $Name" }
    if ($Process.ExitCode -ne 0) { throw "$Name returned $($Process.ExitCode)" }
}

function New-Link([string]$Path, [string]$Target) {
    $link = $shell.CreateShortcut($Path)
    $link.TargetPath = $Target
    $link.Save()
}

function Assert-Link([string]$Path, [string]$Target) {
    if (!(Test-Path -LiteralPath $Path -PathType Leaf)) { throw "Missing shortcut: $Path" }
    $actual = $shell.CreateShortcut($Path).TargetPath
    if ($actual -ne $Target) { throw "$Path starts $actual, expected $Target" }
}

function Assert-Client {
    if (Test-Path -LiteralPath $oldNative) { throw 'The second executable is still installed.' }
    if ((Get-FileHash -LiteralPath $client).Hash -ne $expected) {
        throw "The installed executable is not the native client that was built: $client"
    }
    foreach ($name in 'faf-uid.exe', 'jre/bin/java.exe', 'steam/steam_api64.dll') {
        if (!(Test-Path -LiteralPath (Join-Path $install "natives/$name") -PathType Leaf)) {
            throw "Missing bundled helper: $name"
        }
    }
    if (Test-Path -LiteralPath (Join-Path $install 'natives/faf-pioneer.exe')) {
        throw 'The Go ICE adapter an older version bundled is still installed.'
    }
    foreach ($handler in 'faf', '.fafreplay', '.scfareplay') {
        $id = $handler
        if ($handler.StartsWith('.')) {
            $id = (Get-Item -LiteralPath "$classes\$handler").GetValue('')
            if (!$id) { throw "Missing file association for $handler" }
        }
        $command = (Get-Item -LiteralPath "$classes\$id\shell\open\command").GetValue('')
        if ($command -ne ('"{0}" "%1"' -f $client)) {
            throw "Unexpected launch command for $handler - $command"
        }
    }
    $registered = (Get-Item -LiteralPath $uninstallKey).GetValue('DisplayVersion')
    if ($registered -ne $version) { throw "Registered as $registered, expected $version" }
    Assert-Link $startMenu $client
    Assert-Link $desktop $client
}

# Pin both the release and its published SHA-256 before running the installer.
Invoke-WebRequest -Uri 'https://github.com/FAForeverRustClient/FAForeverRustClient/releases/download/v1.2.1/FAForever.Client_1.2.1_x64-setup.exe' -OutFile $previous
if ((Get-FileHash -LiteralPath $previous).Hash -ne '39e839eee24b820a95410e542f466e757fde808c11f77adad44ffb4f8032ebe1') {
    throw 'Unexpected 1.2.1 installer hash.'
}
# NSIS requires the unquoted destination to be the last argument.
Wait-Installer (Start-Process -FilePath $previous -ArgumentList "/S /D=$install" -PassThru) '1.2.1'
foreach ($path in $client, $oldNative) {
    if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "1.2.1 did not install $path" }
}
New-Item -ItemType Directory -Force -Path $taskbar | Out-Null
New-Link $nativePin $oldNative
New-Link $otherPin (Join-Path $env:SystemRoot 'notepad.exe')

# As the client starts an update (client_update/installer.rs), without the
# restart, and without a folder: it has to find the old installation. The
# classic client's file is held open first, as by a client that is still
# closing. Under the native one's name runs a program that never closes, as
# 1.2.0 and 1.2.1 do after starting an update: the installer has to end it.
Copy-Item -LiteralPath (Join-Path $env:SystemRoot 'System32\ping.exe') -Destination $oldNative -Force
$stuck = Start-Process -FilePath $oldNative -ArgumentList '-t 127.0.0.1' -WindowStyle Hidden -PassThru
$lock = [System.IO.File]::Open($client, 'Open', 'Read', 'Read')
try {
    if ($stuck.WaitForExit(1000)) { throw 'The stand-in for the native client did not keep running.' }
    $upgrade = Start-Process -FilePath $setup[0].FullName -ArgumentList '/P /UPDATE' -PassThru
    if ($upgrade.WaitForExit(6000)) { throw 'The upgrade did not wait for the running client.' }
    if ($stuck.HasExited) { throw 'The upgrade gave the running client no time to close.' }
    if (!$stuck.WaitForExit(30000)) { throw 'The upgrade did not end a client that never closes.' }
    if ($upgrade.WaitForExit(3000)) { throw 'The upgrade waited for only one of the executables.' }
} finally {
    $lock.Dispose()
    if (!$stuck.HasExited) { $stuck.Kill() }
}
Wait-Installer $upgrade 'The upgrade'
Assert-Client
Assert-Link $nativePin $client
Assert-Link $otherPin (Join-Path $env:SystemRoot 'notepad.exe')
Remove-Item -LiteralPath $nativePin, $otherPin
Write-Output "1.2.1 upgraded to the native client alone ($version)."

# The uninstaller hands over to a copy of itself and returns at once.
Start-Process -FilePath (Join-Path $install 'uninstall.exe') -ArgumentList '/S' -Wait
$deadline = (Get-Date).AddSeconds(60)
while ((Test-Path -LiteralPath $uninstallKey) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
foreach ($path in $client, $uninstallKey, "$classes\faf", $startMenu, $desktop) {
    if (Test-Path -LiteralPath $path) { throw "Left behind by the uninstaller: $path" }
}
Write-Output 'Uninstalled.'

Wait-Installer (Start-Process -FilePath $setup[0].FullName -ArgumentList "/S /D=$install" -PassThru) 'The new installation'
Assert-Client
Write-Output 'Installed afresh.'
