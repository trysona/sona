; Reprise depuis l'app Electron (desktop/) : l'ancienne installation est désinstallée
; (ses réglages dans %APPDATA%\Sona sont gardés), puis Sona repart si c'est une mise à jour.

!ifndef OLD_APP_KEY
  ; Clé d'installation d'electron-builder pour app.sona.desktop (UUID v5 de l'identifiant).
  !define OLD_APP_KEY "8144d534-cd74-5f57-9996-726d5821eeb1"
!endif

!macro NSIS_HOOK_PREINSTALL
  ReadRegStr $R0 HKCU "Software\${OLD_APP_KEY}" "InstallLocation"
  ${If} $R0 != ""
  ${AndIf} ${FileExists} "$R0\Uninstall Sona.exe"
    ; `_?=` : le désinstallateur reste sur place et on attend sa fin (sinon il se copie ailleurs et rend la main tout de suite).
    ExecWait '"$R0\Uninstall Sona.exe" /currentuser /S _?=$R0'
    Delete "$R0\Uninstall Sona.exe"
    RMDir "$R0"
    ; Sona reste où il était installé (autre disque compris) au lieu de repartir dans le dossier par défaut.
    StrCpy $R1 $INSTDIR
    StrCpy $INSTDIR $R0
    SetOutPath $INSTDIR
    ${If} $R1 != $INSTDIR
      RMDir $R1
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Mise à jour lancée par Sona (`/S --force-run`, l'ancienne appli et la nouvelle) : Sona repart.
  ${GetOptions} $CMDLINE "--force-run" $R0
  ${IfNot} ${Errors}
    Exec '"$INSTDIR\${MAINBINARYNAME}.exe"'
  ${EndIf}
!macroend
