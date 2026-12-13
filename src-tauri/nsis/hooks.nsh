; TrailMix NSIS installer hooks.
; Automatically configures everything TrailMix needs on Windows without requiring admin rights:
;   1. Starts TrailMix quietly in the system tray when Windows signs in (--background)
;   2. Sets Windows AutoPlay for SD cards & removable drives to "Take no action"
;      (backing up any previous user choices and restoring them cleanly on uninstall)
;   3. Ensures the Saved Videos library folder (<Videos>\Trail Cam) exists
;   4. Starts TrailMix immediately after silent installs (interactive installs use the Finish page)

!define TRAILMIX_RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define TRAILMIX_AUTOPLAY_BASE "Software\Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers"
!define TRAILMIX_BACKUP_KEY "Software\TrailMix\Installer\AutoPlayBackup"
!define TRAILMIX_UNSET_SENTINEL "__TRAILMIX_UNSET__"

!macro TRAILMIX_SET_AUTOPLAY RootSubkey EventPath BackupName
  ; Only capture the user's original setting once so upgrades/reinstalls keep the true backup.
  ClearErrors
  ReadRegStr $0 HKCU "${TRAILMIX_BACKUP_KEY}" "${BackupName}"
  ${If} ${Errors}
    ClearErrors
    ReadRegStr $1 HKCU "${TRAILMIX_AUTOPLAY_BASE}\${RootSubkey}\${EventPath}" ""
    ${If} ${Errors}
      WriteRegStr HKCU "${TRAILMIX_BACKUP_KEY}" "${BackupName}" "${TRAILMIX_UNSET_SENTINEL}"
    ${Else}
      WriteRegStr HKCU "${TRAILMIX_BACKUP_KEY}" "${BackupName}" "$1"
    ${EndIf}
  ${EndIf}
  WriteRegStr HKCU "${TRAILMIX_AUTOPLAY_BASE}\${RootSubkey}\${EventPath}" "" "MSTakeNoAction"
!macroend

!macro TRAILMIX_RESTORE_AUTOPLAY RootSubkey EventPath BackupName
  ClearErrors
  ReadRegStr $0 HKCU "${TRAILMIX_BACKUP_KEY}" "${BackupName}"
  ${Unless} ${Errors}
    ${If} $0 == "${TRAILMIX_UNSET_SENTINEL}"
      DeleteRegValue HKCU "${TRAILMIX_AUTOPLAY_BASE}\${RootSubkey}\${EventPath}" ""
      DeleteRegKey /ifempty HKCU "${TRAILMIX_AUTOPLAY_BASE}\${RootSubkey}\${EventPath}"
    ${Else}
      WriteRegStr HKCU "${TRAILMIX_AUTOPLAY_BASE}\${RootSubkey}\${EventPath}" "" "$0"
    ${EndIf}
  ${EndUnless}
!macroend

!macro TRAILMIX_APPLY_AUTOPLAY_LIST ActionMacro
  !insertmacro ${ActionMacro} "UserChosenExecuteHandlers" "StorageOnArrival" "UCEH_StorageOnArrival"
  !insertmacro ${ActionMacro} "UserChosenExecuteHandlers" "ShowPicturesOnArrival" "UCEH_ShowPicturesOnArrival"
  !insertmacro ${ActionMacro} "UserChosenExecuteHandlers" "PlayVideoFilesOnArrival" "UCEH_PlayVideoFilesOnArrival"
  !insertmacro ${ActionMacro} "UserChosenExecuteHandlers" "MixedContentOnArrival" "UCEH_MixedContentOnArrival"
  !insertmacro ${ActionMacro} "UserChosenExecuteHandlers" "UnknownContentOnArrival" "UCEH_UnknownContentOnArrival"
  !insertmacro ${ActionMacro} "UserChosenExecuteHandlers" "CameraAlternate\StorageOnArrival" "UCEH_Cam_StorageOnArrival"
  !insertmacro ${ActionMacro} "UserChosenExecuteHandlers" "CameraAlternate\ShowPicturesOnArrival" "UCEH_Cam_ShowPicturesOnArrival"
  !insertmacro ${ActionMacro} "UserChosenExecuteHandlers" "CameraAlternate\PlayVideoFilesOnArrival" "UCEH_Cam_PlayVideoFilesOnArrival"
  !insertmacro ${ActionMacro} "UserChosenExecuteHandlers" "CameraAlternate\MixedContentOnArrival" "UCEH_Cam_MixedContentOnArrival"
  !insertmacro ${ActionMacro} "UserChosenExecuteHandlers" "CameraAlternate\UnknownContentOnArrival" "UCEH_Cam_UnknownContentOnArrival"

  !insertmacro ${ActionMacro} "EventHandlersDefaultSelection" "StorageOnArrival" "EHDS_StorageOnArrival"
  !insertmacro ${ActionMacro} "EventHandlersDefaultSelection" "ShowPicturesOnArrival" "EHDS_ShowPicturesOnArrival"
  !insertmacro ${ActionMacro} "EventHandlersDefaultSelection" "PlayVideoFilesOnArrival" "EHDS_PlayVideoFilesOnArrival"
  !insertmacro ${ActionMacro} "EventHandlersDefaultSelection" "MixedContentOnArrival" "EHDS_MixedContentOnArrival"
  !insertmacro ${ActionMacro} "EventHandlersDefaultSelection" "UnknownContentOnArrival" "EHDS_UnknownContentOnArrival"
  !insertmacro ${ActionMacro} "EventHandlersDefaultSelection" "CameraAlternate\StorageOnArrival" "EHDS_Cam_StorageOnArrival"
  !insertmacro ${ActionMacro} "EventHandlersDefaultSelection" "CameraAlternate\ShowPicturesOnArrival" "EHDS_Cam_ShowPicturesOnArrival"
  !insertmacro ${ActionMacro} "EventHandlersDefaultSelection" "CameraAlternate\PlayVideoFilesOnArrival" "EHDS_Cam_PlayVideoFilesOnArrival"
  !insertmacro ${ActionMacro} "EventHandlersDefaultSelection" "CameraAlternate\MixedContentOnArrival" "EHDS_Cam_MixedContentOnArrival"
  !insertmacro ${ActionMacro} "EventHandlersDefaultSelection" "CameraAlternate\UnknownContentOnArrival" "EHDS_Cam_UnknownContentOnArrival"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  Push $0
  Push $1

  ; 1. Start TrailMix quietly in the system tray at Windows sign-in.
  WriteRegStr HKCU "${TRAILMIX_RUN_KEY}" "TrailMix" '"$INSTDIR\${MAINBINARYNAME}.exe" --background'

  ; 2. Silence Windows AutoPlay popups for SD cards and removable drives.
  !insertmacro TRAILMIX_APPLY_AUTOPLAY_LIST TRAILMIX_SET_AUTOPLAY

  ; 3. Create the default Saved Videos library folder (<Videos>\Trail Cam).
  ClearErrors
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders" "My Video"
  ${If} ${Errors}
  ${OrIf} $0 == ""
    StrCpy $0 "$PROFILE\Videos"
  ${EndIf}
  CreateDirectory "$0\Trail Cam"

  ; 4. For silent installs (/S), start TrailMix in the tray right away.
  ;    Interactive installs launch TrailMix from the Finish page checkbox.
  ${If} ${Silent}
    ${GetParameters} $0
    ClearErrors
    ${GetOptions} $0 "/UPDATE" $1
    ${If} ${Errors}
      Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --background'
    ${Else}
      Exec '"$INSTDIR\${MAINBINARYNAME}.exe"'
    ${EndIf}
  ${EndIf}

  Pop $1
  Pop $0
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Push $0
  Push $1

  ; 1. Remove Windows sign-in autostart entry.
  DeleteRegValue HKCU "${TRAILMIX_RUN_KEY}" "TrailMix"

  ; 2. Restore Windows AutoPlay settings that were present before install.
  !insertmacro TRAILMIX_APPLY_AUTOPLAY_LIST TRAILMIX_RESTORE_AUTOPLAY
  DeleteRegKey HKCU "Software\TrailMix\Installer"
  DeleteRegKey /ifempty HKCU "Software\TrailMix"

  ; 3. Remove temporary conversion cache (never touches saved videos in Videos\Trail Cam).
  RMDir /r "$LOCALAPPDATA\com.trailmix.desktop\cache"
  RMDir /r "$LOCALAPPDATA\TrailMix\cache"

  Pop $1
  Pop $0
!macroend
