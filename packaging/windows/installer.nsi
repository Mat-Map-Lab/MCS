; The Windows installer, compiled by scripts/package.mjs, which gives it:
;   /DVERSION=0.11.0 /DVERSION4=0.11.0.0 /DSTAGE=<folder of the files to install>
;   /DFILES=<uninstall list it writes> /DOUTFILE=<...-setup.exe>
;
; It upgrades an MCS installed by the Tauri installer (0.10 and older) in place: the same uninstall
; entry, registry values, folders, shortcuts and file type. None of those may change, or a PC ends
; up with two MCS. What it writes follows tauri-bundler's installer.nsi (MIT OR Apache-2.0,
; https://github.com/tauri-apps/tauri). Only NSIS's own includes and plugins are used.
;
; Silent: /S, with /CurrentUser or /AllUsers, /NS (no shortcuts) and, last and unquoted, /D=<folder>.
; Passive (progress only): /P. The uninstaller takes /S, /P and /DELETEAPPDATA.

Unicode true
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2
SetCompressor /SOLID lzma

!define NAME "MCS"
!define EXE "mcs.exe"
!define APP_ID "com.mcs.app"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"
; The same key as MCS's own Software\MCS (names ignore case), one level down.
!define FOLDER_KEY "Software\mcs\${NAME}"
!define FILE_TYPE "MCS plan"

!include MUI2.nsh
!include FileFunc.nsh
!include x64.nsh
!include "Win\COM.nsh"
!include "Win\Propkey.nsh"
!include "Win\RestartManager.nsh"

Var Passive
Var NoShortcuts
Var FolderAsked ; /D=
Var DataFolder
Var Installed ; the version there before
Var WelcomeText
Var DeleteData
Var DeleteDataBox

Name "${NAME}"
OutFile "${OUTFILE}"
BrandingText " "
; Only so that Browse adds "\MCS": .onInit sets the folder.
!define NO_FOLDER "placeholder\${NAME}"
InstallDir "${NO_FOLDER}"

VIProductVersion "${VERSION4}"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "${NAME}"
VIAddVersionKey "LegalCopyright" ""
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

; ---------------------------------------------------------------- just me, or all users
!define MULTIUSER_MUI
!define MULTIUSER_INSTALLMODE_INSTDIR "${NAME}"
!define MULTIUSER_INSTALLMODE_COMMANDLINE
!define MULTIUSER_USE_PROGRAMFILES64
!define MULTIUSER_INSTALLMODE_DEFAULT_REGISTRY_KEY "${UNINSTALL_KEY}"
!define MULTIUSER_INSTALLMODE_DEFAULT_REGISTRY_VALUENAME "CurrentUser"
!define MULTIUSER_INSTALLMODEPAGE_SHOWUSERNAME
!define MULTIUSER_INSTALLMODE_FUNCTION FolderOfThisMode
!define MULTIUSER_EXECUTIONLEVEL Highest
!include MultiUser.nsh

; ---------------------------------------------------------------- pages
!define MUI_ICON "..\icons\icon.ico"
!define MUI_UNICON "..\icons\icon.ico"

!define MUI_WELCOMEPAGE_TEXT "$WelcomeText"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MULTIUSER_PAGE_INSTALLMODE
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES

; "Map and terrain data": the folder MCS reads map tiles and terrain heights from and saves
; downloaded tiles to, laid out like Mission Planner's (gmapcache\TileDBv3\..., srtm\*.hgt).
; Recorded as "DataFolder" in Software\MCS (HKCU for just me, HKLM for all users), which MCS reads
; when it starts (mcs_map::tiles::default_data_dir); SETTINGS can change it later.
!define MUI_PAGE_HEADER_TEXT "Map and terrain data"
!define MUI_PAGE_HEADER_SUBTEXT "Choose where MCS keeps map tiles and terrain heights."
!define MUI_DIRECTORYPAGE_TEXT_TOP "MCS reads map tiles and terrain heights from this folder, and saves the map tiles it downloads there. It is laid out like Mission Planner's (gmapcache and srtm), so MCS and Mission Planner can share one folder.$\r$\n$\r$\nYou can change it later in SETTINGS."
!define MUI_DIRECTORYPAGE_TEXT_DESTINATION "Map and terrain data folder"
!define MUI_DIRECTORYPAGE_VARIABLE $DataFolder
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!define MUI_PAGE_CUSTOMFUNCTION_SHOW HideSpaceNeeded
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE UseDataFolder
!insertmacro MUI_PAGE_DIRECTORY

!define MUI_FINISHPAGE_NOAUTOCLOSE
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Create desktop shortcut"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION DesktopShortcut
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION StartMcs
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_FINISH

!define MUI_PAGE_CUSTOMFUNCTION_PRE un.SkipIfPassive
!define MUI_PAGE_CUSTOMFUNCTION_SHOW un.AddDeleteDataBox
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE un.ReadDeleteDataBox
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

; ---------------------------------------------------------------- helpers
; The name Windows groups MCS's windows and pins under, on a shortcut.
!macro SetAppId LINK
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
    ${If} $1 P<> 0
      Push "${LINK}"
      ${IPersistFile::Load} $1 '(s, ${STGM_READWRITE})'
      ${IUnknown::QueryInterface} $0 '("${IID_IPropertyStore}",.r2)'
      ${If} $2 P<> 0
        System::Call 'Oleaut32::SysAllocString(w "${APP_ID}") p.r3'
        System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID})p.r4'
        System::Call '*${SYSSTRUCT_PROPVARIANT}(${VT_BSTR},,&i${NSIS_PTR_SIZE} $3)p.r5'
        ${IPropertyStore::SetValue} $2 '($4,$5)'
        System::Call 'Oleaut32::SysFreeString(p r3)'
        System::Free $4
        System::Free $5
        ${IPropertyStore::Commit} $2 ""
        ${IUnknown::Release} $2 ""
        Push "${LINK}"
        ${IPersistFile::Save} $1 '(s,1)'
      ${EndIf}
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
!macroend

; Deletes a shortcut, only when it starts the MCS being removed (another install may own it).
!macro DeleteOwnShortcut LINK
  StrCpy $3 ""
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
    ${If} $1 P<> 0
      Push "${LINK}"
      ${IPersistFile::Load} $1 '(s, ${STGM_READ})'
      ${IShellLink::GetPath} $0 '(.r3, 260, 0, 4)' ; as written, not resolved
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
  ${If} $3 == "$INSTDIR\${EXE}"
    Delete "${LINK}"
  ${EndIf}
!macroend

; mcs.exe can't be replaced while it runs: asks first (a silent run doesn't), then closes it.
!macro CloseMcs
  !define CLOSE_ID ${__LINE__}
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  !insertmacro RestartManager_StartSession $4
  ${If} $4 != ""
    !insertmacro RestartManager_RegisterFile $4 "$INSTDIR\${EXE}"
    ${If} $0 = 0
      ; 234, "more data": there are programs using it. $3: why they couldn't be closed.
      System::Call 'RSTRTMGR::RmGetList(p r4, *i .r1, *i .r2, p 0, *i .r3) i .r0'
      ${If} $0 = 234
        IntOp $0 $3 & ${RmRebootReasonPermissionDenied}
        ${If} $0 <> 0
          StrCpy $0 1
        ${Else}
          ${If} $Passive != 1
            MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "MCS is running. A vehicle it is connected to loses its ground station when it closes.$\n$\nClick OK to close it." /SD IDOK IDOK close_${CLOSE_ID}
            !insertmacro RestartManager_EndSession $4
            Abort "MCS is running: close it first, then try again."
          ${EndIf}
          close_${CLOSE_ID}:
          System::Call 'RSTRTMGR::RmShutdown(p r4, i ${RmForceShutdown}, p 0) i .r0'
        ${EndIf}
        ${If} $0 <> 0
          !insertmacro RestartManager_EndSession $4
          SetErrorLevel 2
          Abort "MCS is running and could not be closed: close it, then try again."
        ${EndIf}
      ${EndIf}
    ${EndIf}
    !insertmacro RestartManager_EndSession $4
  ${EndIf}
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
  !undef CLOSE_ID
!macroend

!macro Flag NAME VAR
  ${GetOptions} $R0 "${NAME}" $R1
  ${IfNot} ${Errors}
    StrCpy ${VAR} 1
  ${EndIf}
!macroend

; ---------------------------------------------------------------- install
Function .onInit
  ${GetParameters} $R0
  !insertmacro Flag "/P" $Passive
  !insertmacro Flag "/NS" $NoShortcuts
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "MCS needs a 64-bit Windows." /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
  ; MULTIUSER_INIT overwrites the folder.
  ${If} $INSTDIR != "${NO_FOLDER}"
    StrCpy $FolderAsked $INSTDIR
  ${EndIf}
  !insertmacro MULTIUSER_INIT

  ReadRegStr $Installed SHCTX "${UNINSTALL_KEY}" "DisplayVersion"
  StrCpy $WelcomeText "Setup will install MCS ${VERSION}, a ground control station for ArduPilot and PX4 vehicles."
  ${If} $Installed != ""
    StrCpy $WelcomeText "$WelcomeText$\r$\n$\r$\nIt replaces the MCS $Installed on this PC. Your settings, plans, logs and maps are kept."
  ${EndIf}
  StrCpy $WelcomeText "$WelcomeText$\r$\n$\r$\nClick Next to continue."
FunctionEnd

; Called with $INSTDIR set to the default of the chosen mode: /D=, else where MCS already is.
Function FolderOfThisMode
  ${If} $FolderAsked != ""
    StrCpy $INSTDIR $FolderAsked
    Return
  ${EndIf}
  ReadRegStr $R2 SHCTX "${UNINSTALL_KEY}" "UninstallString"
  ${If} $R2 != ""
    StrCpy $R2 $R2 -1 1 ; its quotes
    ${GetParent} $R2 $R2
    ${If} $R2 != ""
      StrCpy $INSTDIR $R2
    ${EndIf}
  ${EndIf}
FunctionEnd

Section "Install" SecInstall
  SetOutPath $INSTDIR
  !insertmacro CloseMcs
  ClearErrors
  File /r "${STAGE}\*.*"
  ${If} ${Errors}
    SetErrorLevel 2
    Abort "MCS's files could not be written to $INSTDIR."
  ${EndIf}
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ; What 0.10.0 installed and this version doesn't: nothing would ever remove it.
  Delete "$INSTDIR\bin\README.md"
  Delete "$INSTDIR\sitl\README.md"

  ; .mission files open in MCS; what opened them before is kept, to put back.
  ReadRegStr $R0 SHCTX "Software\Classes\.mission" ""
  ${If} $R0 != "${FILE_TYPE}"
    WriteRegStr SHCTX "Software\Classes\.mission" "${FILE_TYPE}_backup" $R0
  ${EndIf}
  WriteRegStr SHCTX "Software\Classes\.mission" "" "${FILE_TYPE}"
  WriteRegStr SHCTX "Software\Classes\${FILE_TYPE}" "" "${FILE_TYPE}"
  WriteRegStr SHCTX "Software\Classes\${FILE_TYPE}\DefaultIcon" "" '"$INSTDIR\${EXE}",0'
  WriteRegStr SHCTX "Software\Classes\${FILE_TYPE}\shell" "" "open"
  WriteRegStr SHCTX "Software\Classes\${FILE_TYPE}\shell\open" "" "Open with ${NAME}"
  WriteRegStr SHCTX "Software\Classes\${FILE_TYPE}\shell\open\command" "" '"$INSTDIR\${EXE}" "%1"'

  WriteRegStr SHCTX "${FOLDER_KEY}" "" $INSTDIR
  ; "CurrentUser" or "AllUsers": the mode the next setup starts with.
  WriteRegStr SHCTX "${UNINSTALL_KEY}" $MultiUser.InstallMode 1
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "MainBinaryName" "${EXE}"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "DisplayName" "${NAME}"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "DisplayIcon" '"$INSTDIR\${EXE}"'
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "Publisher" "mcs"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "InstallLocation" '"$INSTDIR"'
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD SHCTX "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD SHCTX "${UNINSTALL_KEY}" "NoRepair" 1
  SectionGetSize ${SecInstall} $R0
  WriteRegDWORD SHCTX "${UNINSTALL_KEY}" "EstimatedSize" $R0

  ${If} $NoShortcuts != 1
    CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${EXE}"
    !insertmacro SetAppId "$SMPROGRAMS\${NAME}.lnk"
    ; The Finish page offers it otherwise.
    ${If} $Passive = 1
    ${OrIf} ${Silent}
      Call DesktopShortcut
    ${EndIf}
  ${EndIf}
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0x1000, p 0, p 0)' ; the file type

  ; The folder chosen before, else Mission Planner's, else %ProgramData%\MCS.
  ReadRegStr $DataFolder SHCTX "Software\MCS" "DataFolder"
  ${If} $DataFolder == ""
    ReadEnvStr $R0 PROGRAMDATA
    ${If} $R0 == ""
      StrCpy $R0 "C:\ProgramData"
    ${EndIf}
    StrCpy $DataFolder "$R0\MCS"
    ${If} ${FileExists} "$R0\Mission Planner\*.*"
      StrCpy $DataFolder "$R0\Mission Planner"
    ${EndIf}
  ${EndIf}
  ${If} $Passive = 1
  ${OrIf} ${Silent}
    Call UseDataFolder
    SetAutoClose true
  ${EndIf}
SectionEnd

Function DesktopShortcut
  CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\${EXE}"
  !insertmacro SetAppId "$DESKTOP\${NAME}.lnk"
FunctionEnd

Function UseDataFolder
  ${IfNot} ${FileExists} "$DataFolder\*.*"
    CreateDirectory "$DataFolder"
    ${If} ${FileExists} "$DataFolder\*.*"
      ; Every user of the PC may add map tiles (BUILTIN\Users: modify, also inside).
      nsExec::Exec '"$SYSDIR\icacls.exe" "$DataFolder" /grant *S-1-5-32-545:(OI)(CI)M /Q'
      Pop $R0
    ${EndIf}
  ${EndIf}
  WriteRegStr SHCTX "Software\MCS" "DataFolder" "$DataFolder"
FunctionEnd

; Of the data folder page: nothing is installed there.
Function HideSpaceNeeded
  FindWindow $R0 "#32770" "" $HWNDPARENT
  GetDlgItem $R1 $R0 1023
  ShowWindow $R1 ${SW_HIDE}
  GetDlgItem $R1 $R0 1024
  ShowWindow $R1 ${SW_HIDE}
FunctionEnd

; Through Explorer: as the user, though setup may run as administrator.
Function StartMcs
  Exec '"$WINDIR\explorer.exe" "$INSTDIR\${EXE}"'
FunctionEnd

Function SkipIfPassive
  ${If} $Passive = 1
    Abort
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------- uninstall
Function un.onInit
  SetRegView 64
  !insertmacro MULTIUSER_UNINIT
  ${GetParameters} $R0
  !insertmacro Flag "/P" $Passive
  !insertmacro Flag "/DELETEAPPDATA" $DeleteData
FunctionEnd

Function un.SkipIfPassive
  ${If} $Passive = 1
    Abort
  ${EndIf}
FunctionEnd

Function un.AddDeleteDataBox
  FindWindow $R0 "#32770" "" $HWNDPARENT
  System::Call "user32::GetDpiForWindow(p R0) i .R1"
  IntOp $R2 100 * $R1
  IntOp $R2 $R2 / 96
  IntOp $R3 400 * $R1
  IntOp $R3 $R3 / 96
  IntOp $R4 25 * $R1
  IntOp $R4 $R4 / 96
  System::Call 'user32::CreateWindowExW(i ${__NSD_CheckBox_EXSTYLE}, w "${__NSD_CheckBox_CLASS}", w "Delete the application data", i ${__NSD_CheckBox_STYLE}, i 0, i R2, i R3, i R4, p R0, p 0, p 0, p 0) p .R5'
  StrCpy $DeleteDataBox $R5
  SendMessage $HWNDPARENT ${WM_GETFONT} 0 0 $R1
  SendMessage $DeleteDataBox ${WM_SETFONT} $R1 1
  ${If} $DeleteData = 1
    SendMessage $DeleteDataBox ${BM_SETCHECK} ${BST_CHECKED} 0
  ${EndIf}
FunctionEnd

Function un.ReadDeleteDataBox
  SendMessage $DeleteDataBox ${BM_GETCHECK} 0 0 $DeleteData
FunctionEnd

Section Uninstall
  !insertmacro CloseMcs
  ; Only the files setup put there: the folder may hold the user's own.
  !include "${FILES}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  ReadRegStr $R0 SHCTX "Software\Classes\.mission" ""
  ${If} $R0 == "${FILE_TYPE}"
    ReadRegStr $R0 SHCTX "Software\Classes\.mission" "${FILE_TYPE}_backup"
    WriteRegStr SHCTX "Software\Classes\.mission" "" $R0
  ${EndIf}
  DeleteRegValue SHCTX "Software\Classes\.mission" "${FILE_TYPE}_backup"
  DeleteRegKey SHCTX "Software\Classes\${FILE_TYPE}"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0x1000, p 0, p 0)'

  !insertmacro DeleteOwnShortcut "$SMPROGRAMS\${NAME}.lnk"
  !insertmacro DeleteOwnShortcut "$DESKTOP\${NAME}.lnk"
  DeleteRegKey SHCTX "${UNINSTALL_KEY}"

  ; "Delete the application data": the settings and window layouts, also the old WebView2 profile
  ; they were in. Never the map and terrain folder: it may be Mission Planner's.
  ${If} $DeleteData = 1
    DeleteRegValue SHCTX "Software\MCS" "DataFolder"
    DeleteRegKey SHCTX "${FOLDER_KEY}"
    DeleteRegKey /ifempty SHCTX "Software\MCS"
    DeleteRegKey HKCU "${FOLDER_KEY}"
    DeleteRegKey /ifempty HKCU "Software\MCS"
    SetShellVarContext current
    RMDir /r "$LOCALAPPDATA\${APP_ID}"
    RMDir /r "$APPDATA\${APP_ID}"
    RMDir /r "$LOCALAPPDATA\MCS\native"
    Delete "$LOCALAPPDATA\MCS\native-*.json"
    Delete "$LOCALAPPDATA\MCS\settings*.json"
    Delete "$LOCALAPPDATA\MCS\layout*.json"
    Delete "$LOCALAPPDATA\MCS\rtk.*.json*"
  ${EndIf}
  ${If} $Passive = 1
    SetAutoClose true
  ${EndIf}
SectionEnd
