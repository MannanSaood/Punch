; "Send with Punch" in the menu of every file and folder, only for this account.
; Windows starts Punch once for each of them, and the one that runs collects them.
!define SEND "Software\Classes\*\shell\Punch"
!define SEND_FOLDER "Software\Classes\Directory\shell\Punch"

!macro PunchMenu KEY
  WriteRegStr HKCU "${KEY}" "" "Send with Punch"
  WriteRegStr HKCU "${KEY}" "Icon" '"$INSTDIR\${MAINBINARYNAME}.exe"'
  WriteRegStr HKCU "${KEY}" "MultiSelectModel" "Document"
  WriteRegStr HKCU "${KEY}\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" --send "%1"'
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro PunchMenu "${SEND}"
  !insertmacro PunchMenu "${SEND_FOLDER}"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; An update removes the old version first, and must not change any setting.
  ${If} $UpdateMode <> 1
    DeleteRegKey HKCU "${SEND}"
    DeleteRegKey HKCU "${SEND_FOLDER}"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Punch"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "Punch"
  ${EndIf}
!macroend
