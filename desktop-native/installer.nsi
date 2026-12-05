; Aperçu de Sona pour Windows en Rust : s'installe À CÔTÉ de l'app habituelle, sans la remplacer.
; Fabrication : makensis /DVERSION=2.6.0 installer.nsi (après `cargo build --release`).
Unicode true
!include "MUI2.nsh"
!ifndef VERSION
  !define VERSION "2.6.0"
!endif
!define NOM "Sona Rust"
!define CLE "Software\Microsoft\Windows\CurrentVersion\Uninstall\SonaRust"

Name "${NOM}"
OutFile "target\release\Sona-Rust-Setup-${VERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\Sona Rust"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!define MUI_ICON "..\desktop\icons\sona.ico"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "French"

; Mise à jour lancée par Sona : il lui faut un instant pour se fermer.
Function .onInit
  IfSilent 0 +2
    Sleep 3000
FunctionEnd

Function .onInstSuccess
  IfSilent 0 +2
    Exec '"$INSTDIR\SonaRust.exe" --register-protocol'
FunctionEnd

Section
  SetOutPath "$INSTDIR"
  ; Nom propre à l'aperçu : on ne confond jamais ce programme avec le Sona habituel.
  File /oname=SonaRust.exe "target\release\Sona.exe"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ; `--register-protocol` : pour revenir ici après la connexion dans le navigateur.
  CreateShortcut "$SMPROGRAMS\${NOM}.lnk" "$INSTDIR\SonaRust.exe" "--register-protocol"
  CreateShortcut "$DESKTOP\${NOM}.lnk" "$INSTDIR\SonaRust.exe" "--register-protocol"
  WriteRegStr HKCU "${CLE}" "DisplayName" "${NOM}"
  WriteRegStr HKCU "${CLE}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${CLE}" "DisplayIcon" "$INSTDIR\SonaRust.exe"
  WriteRegStr HKCU "${CLE}" "UninstallString" '"$INSTDIR\uninstall.exe"'
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\SonaRust.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NOM}.lnk"
  Delete "$DESKTOP\${NOM}.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "app.sona.native"
  DeleteRegKey HKCU "${CLE}"
SectionEnd
