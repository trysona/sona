# Régénère l'APK signé de Sona : .\scripts\build-android.ps1
# Prérequis : JDK 17+ (JAVA_HOME), SDK Android dans D:\AndroidSDK (android\local.properties), clé de signature
# hors dépôt dans D:\Code\_assets\sona\android-keystore.properties (ou SONA_KEYSTORE_PROPS).
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..\android')
try {
    & .\gradlew.bat --console=plain :app:assembleRelease
    if ($LASTEXITCODE -ne 0) { throw "Build en échec" }
    $apk = Get-ChildItem 'app\build\outputs\apk\release\*.apk' | Select-Object -First 1
    $out = Join-Path (Resolve-Path '..').Path 'Sona-android.apk'
    Copy-Item $apk.FullName $out -Force
    Write-Host "APK signé : $out"
} finally { Pop-Location }
