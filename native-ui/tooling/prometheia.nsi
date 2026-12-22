Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!ifndef INPUT_DIR
  !error "Provide INPUT_DIR"
!endif
!ifndef OUTPUT_FILE
  !error "Provide OUTPUT_FILE"
!endif
!ifndef VERSION
  !error "Provide VERSION"
!endif
Name "Prometheia ${VERSION}"
OutFile "${OUTPUT_FILE}"
InstallDir "$LOCALAPPDATA\Prometheia"
InstallDirRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Prometheia" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!define MUI_ICON "..\..\src-tauri\icons\icon.ico"
!define MUI_UNICON "..\..\src-tauri\icons\icon.ico"
VIProductVersion "${PRODUCT_VERSION}"
VIAddVersionKey "ProductName" "Prometheia"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "Prometheia setup"
VIAddVersionKey "LegalCopyright" "Copyright (C) 2026 Mathieu Cocheteux"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\..\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "Prometheia"
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File /r "${INPUT_DIR}\*"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateDirectory "$SMPROGRAMS\Prometheia"
  CreateShortcut "$SMPROGRAMS\Prometheia\Prometheia.lnk" "$INSTDIR\prometheia.exe"
  CreateShortcut "$SMPROGRAMS\Prometheia\Uninstall Prometheia.lnk" "$INSTDIR\uninstall.exe"
  CreateShortcut "$DESKTOP\Prometheia.lnk" "$INSTDIR\prometheia.exe"

  WriteRegStr HKCU "Software\Classes\prometheia" "" "URL:Prometheia"
  WriteRegStr HKCU "Software\Classes\prometheia" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\prometheia\DefaultIcon" "" "$INSTDIR\prometheia.exe,0"
  WriteRegStr HKCU "Software\Classes\prometheia\shell\open\command" "" '"$INSTDIR\prometheia.exe" "%1"'

  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Prometheia" "DisplayName" "Prometheia"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Prometheia" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Prometheia" "Publisher" "Mattiko"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Prometheia" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Prometheia" "DisplayIcon" "$INSTDIR\prometheia.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Prometheia" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Prometheia" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Prometheia" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  ReadRegStr $0 HKCU "Software\Classes\prometheia\shell\open\command" ""
  ${If} $0 == '"$INSTDIR\prometheia.exe" "%1"'
    DeleteRegKey HKCU "Software\Classes\prometheia"
  ${EndIf}
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Prometheia"
  Delete "$DESKTOP\Prometheia.lnk"
  Delete "$SMPROGRAMS\Prometheia\Prometheia.lnk"
  Delete "$SMPROGRAMS\Prometheia\Uninstall Prometheia.lnk"
  RMDir "$SMPROGRAMS\Prometheia"
  Delete "$INSTDIR\prometheia.exe"
  Delete "$INSTDIR\prometheia-rclone.exe"
  Delete "$INSTDIR\pdfium.dll"
  Delete "$INSTDIR\source-commit.txt"
  Delete "$INSTDIR\version.txt"
  RMDir /r "$INSTDIR\licenses"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
