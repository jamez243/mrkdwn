; Installs Mrkdwn for the current user. Build: makensis installer.nsi
Unicode true
!include MUI2.nsh
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Mrkdwn"
!ifndef VERSION
  !define VERSION "1.0.0"
!endif

Name "Mrkdwn"
OutFile "Mrkdwn-${VERSION}-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Mrkdwn"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define MUI_ICON "assets\icon.ico"
!define MUI_UNICON "assets\icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\Mrkdwn.exe"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Mrkdwn"
VIAddVersionKey "FileDescription" "Mrkdwn setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MIT licence"

Section "Mrkdwn" Main
  SectionIn RO
  SetOutPath "$INSTDIR"
  retry:
  ClearErrors
  File "/oname=Mrkdwn.exe" "target\release\mrkdwn.exe"
  IfErrors 0 written
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Please close Mrkdwn first." /SD IDCANCEL IDRETRY retry
    Abort
  written:
  File "LICENSE"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Mrkdwn.lnk" "$INSTDIR\Mrkdwn.exe"

  WriteRegStr HKCU "${KEY}" "DisplayName" "Mrkdwn"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\Mrkdwn.exe"
  WriteRegStr HKCU "${KEY}" "Publisher" "jamez243"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1

  ; Adds Mrkdwn to "Open with" for .md files. The default app stays as it is.
  WriteRegStr HKCU "Software\Classes\Mrkdwn.md" "" "Markdown note"
  WriteRegStr HKCU "Software\Classes\Mrkdwn.md\DefaultIcon" "" "$INSTDIR\Mrkdwn.exe,0"
  WriteRegStr HKCU "Software\Classes\Mrkdwn.md\shell\open\command" "" '"$INSTDIR\Mrkdwn.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\.md\OpenWithProgids" "Mrkdwn.md" ""
SectionEnd

Section "Desktop shortcut" Desktop
  CreateShortcut "$DESKTOP\Mrkdwn.lnk" "$INSTDIR\Mrkdwn.exe"
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\Mrkdwn.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Mrkdwn.lnk"
  Delete "$DESKTOP\Mrkdwn.lnk"
  DeleteRegKey HKCU "${KEY}"
  DeleteRegKey HKCU "Software\Classes\Mrkdwn.md"
  DeleteRegValue HKCU "Software\Classes\.md\OpenWithProgids" "Mrkdwn.md"
SectionEnd
