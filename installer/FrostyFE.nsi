; FrostyFE installer. Also what updating runs: /UPDATE /D=<folder Frosty is in>, which goes
; straight to the progress window.
; Build:  makensis -DVERSION=0.8.0 -DBUILD=<folder with the built app> -DWEBVIEW=<Microsoft's WebView2 setup> FrostyFE.nsi
Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma
!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include WinVer.nsh
!include x64.nsh

!define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\FrostyFE"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define WV "Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!ifndef OUT
  !define OUT "FrostyFE-Setup.exe"
!endif

Name "FrostyFE"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\FrostyFE"
InstallDirRegKey HKCU "${UNKEY}" "InstallLocation"
BrandingText "FrostyFE ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "FrostyFE"
VIAddVersionKey FileDescription "FrostyFE Setup"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey LegalCopyright "ScarzXV"

!define MUI_ICON "..\icons\icon.ico"
!define MUI_UNICON "..\icons\icon.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "head.bmp"
!define MUI_BGCOLOR "141A2B"
!define MUI_TEXTCOLOR "EEF3FF"
!define MUI_WELCOMEPAGE_TITLE "Install FrostyFE"
!define MUI_WELCOMEPAGE_TEXT "A frosted-glass front end for your Windows desktop.$\r$\n$\r$\nThis installs Frosty and anything it needs to run. It's only for your account, so no administrator password is needed.$\r$\n$\r$\nYour taskbar, files and wallpaper stay as they are. Closing Frosty brings the normal desktop back."
!define MUI_FINISHPAGE_TITLE "Frosty is ready"
!define MUI_FINISHPAGE_TEXT "Tap the Windows key for Start. The snowflake at the top of the screen has everything else, including Check for updates."
!define MUI_FINISHPAGE_RUN "$INSTDIR\FrostyFE.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Frosty now"
!define MUI_COMPONENTSPAGE_NODESC
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfUpdating
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfUpdating
!insertmacro MUI_PAGE_COMPONENTS
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfUpdating
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfUpdating
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var Updating
Var Log

!macro Note text
  DetailPrint "${text}"
  ${If} $Log != ""
    FileWrite $Log "${text}$\r$\n"
  ${EndIf}
!macroend

; Leaves with an error. An update puts the old version back up first.
!macro Stop text
  !insertmacro Note "stopped: ${text}"
  ${If} $Updating == 1
    ${If} ${FileExists} "$INSTDIR\FrostyFE.exe"
      Exec '"$INSTDIR\FrostyFE.exe"'
    ${EndIf}
  ${Else}
    MessageBox MB_ICONSTOP "${text}" /SD IDOK
  ${EndIf}
  SetErrorLevel 2
  Abort
!macroend

; $0 = WebView2's version, empty when it isn't installed.
!macro FindWebView
  SetRegView 32
  ReadRegStr $0 HKLM "SOFTWARE\${WV}" "pv"
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKCU "Software\${WV}" "pv"
  ${EndIf}
  ${If} $0 == "0.0.0.0"
    StrCpy $0 ""
  ${EndIf}
  SetRegView lastused
!macroend

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_ICONSTOP "FrostyFE needs 64-bit Windows 10 or 11." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  StrCpy $Updating 0
  StrCpy $Log ""
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $R1
  ${IfNot} ${Errors}
    StrCpy $Updating 1
    SetAutoClose true
  ${EndIf}
  ClearErrors
FunctionEnd
Function SkipIfUpdating
  ${If} $Updating == 1
    Abort
  ${EndIf}
FunctionEnd

; Asks a running Frosty to close, and waits. $1 = 0 when none is left.
!macro CloseFrosty
  System::Call 'kernel32::OpenEventW(i 2, i 0, w "FrostyFE-close") p .r2'
  ${If} $2 P<> 0
    System::Call 'kernel32::SetEvent(p r2)'
    System::Call 'kernel32::CloseHandle(p r2)'
  ${EndIf}
  StrCpy $1 1
  ${For} $3 1 80
    System::Call 'kernel32::OpenMutexW(i 0x100000, i 0, w "FrostyFE-running") p .r2'
    ${If} $2 P= 0
      StrCpy $1 0
      ${ExitFor}
    ${EndIf}
    System::Call 'kernel32::CloseHandle(p r2)'
    Sleep 100
  ${Next}
!macroend

Section "FrostyFE" SecApp
  SectionIn RO
  InitPluginsDir
  ${If} $Updating == 1
    CreateDirectory "$INSTDIR\logs"
    FileOpen $Log "$INSTDIR\logs\update.log" w
  ${EndIf}
  !insertmacro Note "FrostyFE ${VERSION} into $INSTDIR"

  ; Checked here first, then moved into place, so a failed copy never leaves half a Frosty.
  SetOutPath "$PLUGINSDIR\new"
  File "${BUILD}\FrostyFE.exe"
  File "${BUILD}\WebView2Loader.dll"
  SetOutPath "$PLUGINSDIR"

  !insertmacro FindWebView
  ${If} $0 == ""
    !insertmacro Note "Installing Microsoft WebView2 (this can take a minute)"
    File /oname=webview.exe "${WEBVIEW}"
    ExecWait '"$PLUGINSDIR\webview.exe" /silent /install' $1
    !insertmacro FindWebView
    ${If} $0 == ""
      !insertmacro Stop "Microsoft WebView2 couldn't be installed (code $1). Check your internet and run this again."
    ${EndIf}
  ${EndIf}
  !insertmacro Note "WebView2 $0"

  ${Do}
    !insertmacro Note "Closing Frosty if it's open"
    !insertmacro CloseFrosty
    StrCpy $2 0
    ${If} $1 == 0
      ; Its helper puts the taskbar back a moment later, and holds the file until then.
      ${For} $3 1 60
        ClearErrors
        ${IfNot} ${FileExists} "$INSTDIR\FrostyFE.exe"
          StrCpy $2 1
          ${ExitFor}
        ${EndIf}
        FileOpen $4 "$INSTDIR\FrostyFE.exe" a
        ${IfNot} ${Errors}
          FileClose $4
          StrCpy $2 1
          ${ExitFor}
        ${EndIf}
        Sleep 250
      ${Next}
    ${EndIf}
    ${If} $2 == 1
      ${ExitDo}
    ${EndIf}
    ${If} $Updating == 1
      !insertmacro Stop "the old version wouldn't close"
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Frosty is still open. Close it from the snowflake menu, then choose Retry." /SD IDCANCEL IDRETRY again
    Abort
    again:
  ${Loop}

  CreateDirectory "$INSTDIR"
  Delete "$INSTDIR\FrostyFE.old"
  Delete "$INSTDIR\WebView2Loader.old"
  Rename "$INSTDIR\FrostyFE.exe" "$INSTDIR\FrostyFE.old"
  Rename "$INSTDIR\WebView2Loader.dll" "$INSTDIR\WebView2Loader.old"
  ClearErrors
  CopyFiles /SILENT "$PLUGINSDIR\new\WebView2Loader.dll" "$INSTDIR\WebView2Loader.dll"
  CopyFiles /SILENT "$PLUGINSDIR\new\FrostyFE.exe" "$INSTDIR\FrostyFE.exe"
  ${If} ${Errors}
    Delete "$INSTDIR\FrostyFE.exe"
    Delete "$INSTDIR\WebView2Loader.dll"
    Rename "$INSTDIR\FrostyFE.old" "$INSTDIR\FrostyFE.exe"
    Rename "$INSTDIR\WebView2Loader.old" "$INSTDIR\WebView2Loader.dll"
    !insertmacro Stop "Frosty's files couldn't be copied. Is the drive full?"
  ${EndIf}
  Delete "$INSTDIR\FrostyFE.old"
  Delete "$INSTDIR\WebView2Loader.old"
  ClearErrors
  !insertmacro Note "Files in place"

  ${If} $Updating == 1
    ; Keep Windows' list of apps right, if this copy was installed rather than unpacked.
    ReadRegStr $1 HKCU "${UNKEY}" "InstallLocation"
    ${If} $1 == $INSTDIR
      WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "${VERSION}"
      WriteUninstaller "$INSTDIR\Uninstall.exe"
    ${EndIf}
  ${Else}
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\FrostyFE.lnk" "$INSTDIR\FrostyFE.exe"
    WriteRegStr HKCU "${UNKEY}" "DisplayName" "FrostyFE"
    WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNKEY}" "DisplayIcon" "$INSTDIR\FrostyFE.exe"
    WriteRegStr HKCU "${UNKEY}" "Publisher" "ScarzXV"
    WriteRegStr HKCU "${UNKEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${UNKEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${UNKEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNKEY}" "NoRepair" 1
    ${GetSize} "$INSTDIR" "/S=0K" $1 $2 $3
    WriteRegDWORD HKCU "${UNKEY}" "EstimatedSize" $1
  ${EndIf}
SectionEnd

Section "Desktop shortcut" SecDesk
  ${If} $Updating == 0
    CreateShortcut "$DESKTOP\FrostyFE.lnk" "$INSTDIR\FrostyFE.exe"
  ${EndIf}
SectionEnd

Section /o "Start with Windows" SecRun
  ${If} $Updating == 0
    WriteRegStr HKCU "${RUNKEY}" "FrostyFE" '"$INSTDIR\FrostyFE.exe"'
  ${EndIf}
SectionEnd

Section "-reopen"
  SetOutPath "$INSTDIR" ; or Frosty would keep this installer's temporary folder in use
  ${If} $Updating == 1
    !insertmacro Note "Opening Frosty"
    FileClose $Log
    Exec '"$INSTDIR\FrostyFE.exe"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  !insertmacro CloseFrosty
  ${If} $1 != 0
    MessageBox MB_ICONSTOP "Frosty is still open. Close it from the snowflake menu, then try again." /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
  ExecWait '"$INSTDIR\FrostyFE.exe" --restore'
  Sleep 800
  ; Only what was installed: the folder may hold other things. Settings and tiles in
  ; %APPDATA%\FrostyFE stay, in case Frosty comes back.
  Delete /REBOOTOK "$INSTDIR\FrostyFE.exe"
  Delete /REBOOTOK "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\logs\frosty*.log"
  Delete "$INSTDIR\logs\update.log"
  RMDir "$INSTDIR\logs"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\FrostyFE.lnk"
  Delete "$DESKTOP\FrostyFE.lnk"
  RMDir /r "$LOCALAPPDATA\cc.oddcircuit.frostyfe"
  RMDir /r "$APPDATA\FrostyFE\updates"
  DeleteRegValue HKCU "${RUNKEY}" "FrostyFE"
  DeleteRegKey HKCU "${UNKEY}"
SectionEnd
