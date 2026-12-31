; AudioDeckPortable.exe: starts App\AudioDeck\AudioDeck.exe, which keeps its settings in Data by itself.
Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SilentInstall silent
SetCompressor lzma
!include FileFunc.nsh
!include WinVer.nsh
!include x64.nsh
Name "AudioDeck Portable"
OutFile "${OUT}"
Icon "${ICON}"
VIProductVersion "${NUMBERS}"
VIAddVersionKey "ProductName" "AudioDeck Portable"
VIAddVersionKey "FileDescription" "AudioDeck Portable"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "GPL-3 licence, Hojokaiser"
Section
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "AudioDeck needs 64-bit Windows 10 or 11."
    Abort
  ${EndIf}
  ${GetParameters} $0
  SetOutPath "$EXEDIR\App\AudioDeck"
  ClearErrors
  Exec '"$EXEDIR\App\AudioDeck\AudioDeck.exe" $0'
  IfErrors 0 +2
    MessageBox MB_OK|MB_ICONSTOP "AudioDeck could not be started. Install AudioDeck Portable again to repair it; your settings stay."
SectionEnd
