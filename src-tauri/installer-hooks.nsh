; MCS additions to Tauri's NSIS installer (tauri.conf.json bundle.windows.nsis.installerHooks).
; Written against the installer.nsi template of tauri-cli 2.13: recheck when upgrading it.
;
; "Map and terrain data" page: the folder MCS reads map tiles and SRTM terrain from (and saves
; downloaded tiles to), laid out like Mission Planner's (gmapcache\TileDBv3\..., srtm\*.hgt).
; Default: the folder chosen at an earlier install, else Mission Planner's folder when it exists,
; else %ProgramData%\MCS. Recorded in the registry, SHCTX (HKCU for a "just me" install, HKLM for
; all users) "Software\MCS" "DataFolder", which MCS reads at start-up
; (mcs_map::tiles::default_data_dir). The user can still change it on SYSTEM > Settings.
;
; Hooks only allow a page where the template calls NSIS_HOOK_PREFINISHPAGE, so the page comes
; after the files are installed, just before the Finish page. Silent / passive installs skip it
; and use the default.

Var McsDataFolder

; $McsDataFolder = the default described above.
!macro McsDefaultDataFolder
  Push $0
  ReadRegStr $McsDataFolder SHCTX "Software\MCS" "DataFolder"
  ${If} $McsDataFolder == ""
    ReadEnvStr $0 PROGRAMDATA
    ${If} $0 == ""
      StrCpy $0 "C:\ProgramData"
    ${EndIf}
    ${If} ${FileExists} "$0\Mission Planner\*.*"
      StrCpy $McsDataFolder "$0\Mission Planner"
    ${Else}
      StrCpy $McsDataFolder "$0\MCS"
    ${EndIf}
  ${EndIf}
  Pop $0
!macroend

; Create the folder if needed (then let every user of the PC write to it, so anyone can
; download map tiles into it) and record it for MCS.
!macro McsApplyDataFolder
  Push $0
  ${IfNot} ${FileExists} "$McsDataFolder\*.*"
    CreateDirectory "$McsDataFolder"
    ${If} ${FileExists} "$McsDataFolder\*.*"
      ; BUILTIN\Users: modify, inherited by everything created inside.
      nsExec::Exec '"$SYSDIR\icacls.exe" "$McsDataFolder" /grant *S-1-5-32-545:(OI)(CI)M /Q'
      Pop $0
    ${EndIf}
  ${EndIf}
  WriteRegStr SHCTX "Software\MCS" "DataFolder" "$McsDataFolder"
  Pop $0
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro McsDefaultDataFolder
  ; No pages in a silent install: use the default.
  ${If} ${Silent}
    !insertmacro McsApplyDataFolder
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREFINISHPAGE
  ; The template has just set the Finish page's PRE function; this page goes first.
  !undef MUI_PAGE_CUSTOMFUNCTION_PRE
  !define MUI_PAGE_HEADER_TEXT "Map and terrain data"
  !define MUI_PAGE_HEADER_SUBTEXT "Choose where MCS keeps map tiles and terrain heights."
  !define MUI_DIRECTORYPAGE_TEXT_TOP "MCS reads map tiles and terrain heights from this folder, and saves the map tiles it downloads there. It is laid out like Mission Planner's (gmapcache and srtm), so MCS and Mission Planner can share one folder.$\r$\n$\r$\nYou can change it later on SYSTEM > Settings."
  !define MUI_DIRECTORYPAGE_TEXT_DESTINATION "Map and terrain data folder"
  !define MUI_DIRECTORYPAGE_VARIABLE $McsDataFolder
  !define MUI_PAGE_CUSTOMFUNCTION_PRE McsDataPagePre
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW McsDataPageShow
  !define MUI_PAGE_CUSTOMFUNCTION_LEAVE McsDataPageLeave
  !insertmacro MUI_PAGE_DIRECTORY
  ; Back to the template's setting for its Finish page.
  !define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive

  Function McsDataPagePre
    ${If} $McsDataFolder == ""
      !insertmacro McsDefaultDataFolder
    ${EndIf}
    ${If} $PassiveMode = 1
      !insertmacro McsApplyDataFolder
      Abort
    ${EndIf}
  FunctionEnd

  Function McsDataPageShow
    ; Hide "Space required / available": nothing is installed into this folder.
    Push $0
    Push $1
    FindWindow $0 "#32770" "" $HWNDPARENT
    GetDlgItem $1 $0 1023
    ShowWindow $1 ${SW_HIDE}
    GetDlgItem $1 $0 1024
    ShowWindow $1 ${SW_HIDE}
    Pop $1
    Pop $0
  FunctionEnd

  Function McsDataPageLeave
    !insertmacro McsApplyDataFolder
  FunctionEnd
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; Forget the folder choice only when the user asked to delete the app data too (never on an
  ; update). The map and terrain files themselves are never deleted: they may be Mission Planner's.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    DeleteRegValue SHCTX "Software\MCS" "DataFolder"
    DeleteRegKey /ifempty SHCTX "Software\MCS"
  ${EndIf}
!macroend
