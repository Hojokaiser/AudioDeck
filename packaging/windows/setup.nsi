; The normal Windows installer, made by `./package.sh setup`. For the current user only, so it needs no administrator.
; makensis -DVERSION=2026.12.24.05.19 -DNUMBERS=2026.1224.519.0 -DFILES=<folder> -DICON=<ico> -DOUT=<exe> setup.nsi
Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma
!include MUI2.nsh
!include FileFunc.nsh
!include WinVer.nsh
!include x64.nsh

!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\AudioDeck"
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"

Name "AudioDeck"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\AudioDeck"
InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
BrandingText "AudioDeck ${VERSION}"
VIProductVersion "${NUMBERS}"
VIAddVersionKey "ProductName" "AudioDeck"
VIAddVersionKey "FileDescription" "AudioDeck Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "GPL-3 licence, Hojokaiser"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\AudioDeck.exe"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Windows doesn't let a running program be replaced
!macro CLOSE un
Function ${un}CloseAudioDeck
  again:
  IfFileExists "$INSTDIR\AudioDeck.exe" 0 done
  ClearErrors
  FileOpen $0 "$INSTDIR\AudioDeck.exe" a
  IfErrors busy
  FileClose $0
  Goto done
  busy:
  MessageBox MB_OKCANCEL|MB_ICONINFORMATION "AudioDeck is running, or its tray icon is. Click OK to close it." /SD IDOK IDOK close
  Abort
  close:
  nsExec::Exec 'taskkill /F /IM AudioDeck.exe'
  Pop $0
  Sleep 1000
  Goto again
  done:
FunctionEnd
!macroend
!insertmacro CLOSE ""
!insertmacro CLOSE "un."

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "AudioDeck needs 64-bit Windows 10 or 11." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

Section
  Call CloseAudioDeck
  RMDir /r "$INSTDIR\profiles"   ; the ones that come with the program; your own are in %LOCALAPPDATA%\AudioDeck
  SetOutPath "$INSTDIR"
  File /r "${FILES}/*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\AudioDeck.lnk" "$INSTDIR\AudioDeck.exe"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "AudioDeck"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\AudioDeck.exe"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "AudioDeck"
  WriteRegStr HKCU "${UNINSTALL}" "URLInfoAbout" "https://github.com/Hojokaiser/AudioDeck"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0
SectionEnd

; Your settings, layouts and own profiles stay, for when you install it again.
Section Uninstall
  Call un.CloseAudioDeck
  ; the start at login, if it is this AudioDeck's and not a portable one's
  ReadRegStr $0 HKCU "${RUN}" "AudioDeck"
  ${If} $0 == '"$INSTDIR\AudioDeck.exe" --background'
    DeleteRegValue HKCU "${RUN}" "AudioDeck"
  ${EndIf}
  Delete "$SMPROGRAMS\AudioDeck.lnk"
  Delete "$INSTDIR\AudioDeck.exe"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\NOTICE.txt"
  Delete "$INSTDIR\Inter-LICENSE.txt"
  Delete "$INSTDIR\MDI-LICENSE.txt"
  RMDir /r "$INSTDIR\profiles"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"   ; only if nothing else is in it
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
