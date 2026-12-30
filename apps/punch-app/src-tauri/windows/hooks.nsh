; "Send with Punch" in the menu of every file, only for this account. Windows
; starts Punch once for each chosen file, and the one that runs collects them.
!define SEND "Software\Classes\*\shell\Punch"

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "${SEND}" "" "Send with Punch"
  WriteRegStr HKCU "${SEND}" "Icon" '"$INSTDIR\${MAINBINARYNAME}.exe"'
  WriteRegStr HKCU "${SEND}" "MultiSelectModel" "Document"
  WriteRegStr HKCU "${SEND}\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" --send "%1"'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; An update removes the old version first, and must not change any setting.
  ${If} $UpdateMode <> 1
    DeleteRegKey HKCU "${SEND}"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Punch"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "Punch"
  ${EndIf}
!macroend
