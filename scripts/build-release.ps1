# Baut den Installer für Windows („Lamella“, NSIS aus tauri.windows.conf.json), wie der Release-Workflow und die
# Signierprobe es tun. Aufruf im Ordner app/:  ../scripts/build-release.ps1
#
# Der Installer hat keine Signatur von Microsoft; SmartScreen warnt, wenn man ihn startet. Mit einem öffentlichen
# Schlüssel in tauri.updater.conf.json wird die App mit dem Updater gebaut und braucht dann
# TAURI_SIGNING_PRIVATE_KEY. PowerShell statt Git Bash, weil Git Bash Umgebungsvariablen beim Start von
# Windows-Programmen umwandelt und das Passwort des Schlüssels dann verändert ankäme.
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$configs = @("--config", "src-tauri/tauri.release.conf.json")
$key = (& python (Join-Path $root "scripts/latest-json.py") key).Trim()
if ($LASTEXITCODE -ne 0) { throw "latest-json.py key schlug fehl" }
if ($key -eq "yes") {
  if (-not $env:TAURI_SIGNING_PRIVATE_KEY) {
    Write-Output "::error::app/src-tauri/tauri.updater.conf.json nennt einen öffentlichen Schlüssel für Updates, aber das Secret TAURI_SIGNING_PRIVATE_KEY ist nicht gesetzt."
    exit 1
  }
  $configs += @("--config", "src-tauri/tauri.updater.conf.json")
} else {
  Write-Output "::notice::Kein Schlüssel für Updates in app/src-tauri/tauri.updater.conf.json: Diese Version kann sich nicht selbst aktualisieren."
  Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY, Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue
}
& npx tauri build --target x86_64-pc-windows-msvc @configs
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
