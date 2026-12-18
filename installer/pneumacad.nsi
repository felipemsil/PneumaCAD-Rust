; Instalador do PneumaCAD (versão em Rust) para Windows, feito com NSIS 3.
; Instala só para o usuário atual, sem pedir administrador:
;   %LOCALAPPDATA%\Programs\PneumaCAD
; Cria atalhos no Menu Iniciar e na Área de Trabalho, associa os arquivos .pnm
; e registra o desinstalador em "Aplicativos instalados".
;
; Montagem (veja build.sh):  makensis -DVERSION=0.2.0 -DEXE=caminho\pneumacad.exe pneumacad.nsi
; Modo silencioso: PneumaCAD-setup-x64.exe /S [/RELAUNCH]
;   /RELAUNCH abre o PneumaCAD no fim (usado pela atualização automática).

Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!ifndef VERSION
  !error "Informe -DVERSION=x.y.z"
!endif
!ifndef EXE
  !define EXE "..\target\x86_64-pc-windows-gnu\release\pneumacad.exe"
!endif
!ifndef ICONS
  !define ICONS "..\assets"
!endif
!ifndef OUTFILE
  !define OUTFILE "PneumaCAD-setup-x64.exe"
!endif

!define APP "PneumaCAD"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\PneumaCAD"
!define PROGID "PneumaCAD.Projeto"

Name "${APP} ${VERSION}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\PneumaCAD"
InstallDirRegKey HKCU "Software\PneumaCAD" "InstallDir"
BrandingText "PneumaCAD ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1046 "ProductName" "PneumaCAD"
VIAddVersionKey /LANG=1046 "FileDescription" "Instalador do PneumaCAD"
VIAddVersionKey /LANG=1046 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1046 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1046 "LegalCopyright" "Felipe Messerschmidt"

!include "MUI2.nsh"
!include "FileFunc.nsh"

!define MUI_ICON "${ICONS}\pneumacad.ico"
!define MUI_UNICON "${ICONS}\pneumacad.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\PneumaCAD.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Abrir o PneumaCAD"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "PortugueseBR"

; Registro do instalador em %LOCALAPPDATA%\PneumaCAD\logs\instalador.log (o mesmo lugar dos registros do app).
!macro Log text
  Push $9
  CreateDirectory "$LOCALAPPDATA\PneumaCAD\logs"
  ClearErrors
  FileOpen $9 "$LOCALAPPDATA\PneumaCAD\logs\instalador.log" a
  IfErrors +4
  FileSeek $9 0 END
  FileWrite $9 "[instalador ${VERSION}] ${text}$\r$\n"
  FileClose $9
  Pop $9
!macroend

; Espera o PneumaCAD fechar (a atualização fecha o app logo depois de chamar o instalador).
; Um .exe aberto não pode ser apagado; quando o apagamento passa, o app já fechou.
; Sobras ".old" de atualizações antigas são apagadas antes: na versão anterior deste
; instalador uma sobra impedia renomear o .exe e a atualização silenciosa desistia.
!macro WaitForUnlock
  Delete "$INSTDIR\PneumaCAD.exe.old*"
  StrCpy $R9 0
  wait_loop:
    IfFileExists "$INSTDIR\PneumaCAD.exe" 0 wait_done
    ClearErrors
    Delete "$INSTDIR\PneumaCAD.exe"
    IfErrors 0 wait_done
    IntOp $R9 $R9 + 1
    IntCmp $R9 60 wait_rename 0 wait_rename
    Sleep 250
    Goto wait_loop
  wait_rename:
    ; Ainda aberto depois de 15 s: tira o .exe do caminho com um nome único (o Windows deixa
    ; renomear um programa aberto) e o app apaga a sobra na próxima abertura.
    System::Call 'kernel32::GetTickCount() i .r8'
    ClearErrors
    Rename "$INSTDIR\PneumaCAD.exe" "$INSTDIR\PneumaCAD.exe.old-$8"
    IfErrors 0 wait_renamed
    !insertmacro Log "o PneumaCAD.exe continua em uso e nao pode ser substituido"
    IfSilent wait_fail
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "O PneumaCAD ainda está aberto. Feche-o e clique em Repetir." IDRETRY wait_retry
  wait_fail:
    Abort "O PneumaCAD está aberto e não pôde ser atualizado."
  wait_retry:
    StrCpy $R9 0
    Goto wait_loop
  wait_renamed:
    !insertmacro Log "PneumaCAD.exe ainda aberto; renomeado para PneumaCAD.exe.old-$8"
  wait_done:
!macroend

Section "PneumaCAD (obrigatório)" SecApp
  SectionIn RO
  SetOutPath "$INSTDIR"
  !insertmacro Log "instalando em $INSTDIR"
  !insertmacro WaitForUnlock
  File "/oname=PneumaCAD.exe" "${EXE}"
  File "/oname=pneumacad.ico" "${ICONS}\pneumacad.ico"
  File "/oname=pneumacad-arquivo.ico" "${ICONS}\pneumacad-arquivo.ico"
  WriteUninstaller "$INSTDIR\Desinstalar.exe"

  CreateDirectory "$SMPROGRAMS\PneumaCAD"
  CreateShortcut "$SMPROGRAMS\PneumaCAD\PneumaCAD.lnk" "$INSTDIR\PneumaCAD.exe" "" "$INSTDIR\pneumacad.ico"
  CreateShortcut "$SMPROGRAMS\PneumaCAD\Desinstalar o PneumaCAD.lnk" "$INSTDIR\Desinstalar.exe"

  WriteRegStr HKCU "Software\PneumaCAD" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "PneumaCAD"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "Felipe Messerschmidt"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\pneumacad.ico"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Desinstalar.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Desinstalar.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" "$0"
SectionEnd

Section "Atalho na Área de Trabalho" SecDesktop
  CreateShortcut "$DESKTOP\PneumaCAD.lnk" "$INSTDIR\PneumaCAD.exe" "" "$INSTDIR\pneumacad.ico"
SectionEnd

Section "Abrir arquivos .pnm com o PneumaCAD" SecAssoc
  WriteRegStr HKCU "Software\Classes\.pnm" "" "${PROGID}"
  WriteRegStr HKCU "Software\Classes\${PROGID}" "" "Projeto PneumaCAD"
  WriteRegStr HKCU "Software\Classes\${PROGID}\DefaultIcon" "" "$INSTDIR\pneumacad-arquivo.ico"
  WriteRegStr HKCU "Software\Classes\${PROGID}\shell\open\command" "" '"$INSTDIR\PneumaCAD.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Applications\PneumaCAD.exe\shell\open\command" "" '"$INSTDIR\PneumaCAD.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\.dxf\OpenWithProgids" "${PROGID}.Dxf" ""
  WriteRegStr HKCU "Software\Classes\${PROGID}.Dxf" "" "Desenho DXF"
  WriteRegStr HKCU "Software\Classes\${PROGID}.Dxf\shell\open\command" "" '"$INSTDIR\PneumaCAD.exe" "%1"'
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

LangString DESC_App ${LANG_PORTUGUESEBR} "O programa, o desinstalador e o atalho no Menu Iniciar."
LangString DESC_Desktop ${LANG_PORTUGUESEBR} "Um atalho do PneumaCAD na Área de Trabalho."
LangString DESC_Assoc ${LANG_PORTUGUESEBR} "Dois cliques num .pnm abrem o projeto. O PneumaCAD também aparece em Abrir com… para .dxf."
!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecApp} $(DESC_App)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} $(DESC_Desktop)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecAssoc} $(DESC_Assoc)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function .onInit
  ; Atualização silenciosa: mantém a pasta já instalada.
  ReadRegStr $0 HKCU "Software\PneumaCAD" "InstallDir"
  StrCmp $0 "" +2 0
  StrCpy $INSTDIR $0
FunctionEnd

Function .onInstSuccess
  !insertmacro Log "instalacao concluida"
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/RELAUNCH" $1
  IfErrors done
  !insertmacro Log "abrindo o PneumaCAD"
  Exec '"$INSTDIR\PneumaCAD.exe"'
  done:
FunctionEnd

; Se a atualização silenciosa falhar, reabre o PneumaCAD que ficou, para ele mostrar o aviso.
Function .onInstFailed
  !insertmacro Log "instalacao falhou"
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/RELAUNCH" $1
  IfErrors done
  IfFileExists "$INSTDIR\PneumaCAD.exe" 0 done
  Exec '"$INSTDIR\PneumaCAD.exe"'
  done:
FunctionEnd

Section "Uninstall"
  Delete "$INSTDIR\PneumaCAD.exe"
  Delete "$INSTDIR\PneumaCAD.exe.old*"
  Delete "$INSTDIR\pneumacad.ico"
  Delete "$INSTDIR\pneumacad-arquivo.ico"
  Delete "$INSTDIR\Desinstalar.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\PneumaCAD\PneumaCAD.lnk"
  Delete "$SMPROGRAMS\PneumaCAD\Desinstalar o PneumaCAD.lnk"
  RMDir "$SMPROGRAMS\PneumaCAD"
  Delete "$DESKTOP\PneumaCAD.lnk"
  ReadRegStr $0 HKCU "Software\Classes\.pnm" ""
  StrCmp $0 "${PROGID}" 0 +2
  DeleteRegKey HKCU "Software\Classes\.pnm"
  DeleteRegKey HKCU "Software\Classes\${PROGID}"
  DeleteRegKey HKCU "Software\Classes\${PROGID}.Dxf"
  DeleteRegValue HKCU "Software\Classes\.dxf\OpenWithProgids" "${PROGID}.Dxf"
  DeleteRegKey HKCU "Software\Classes\Applications\PneumaCAD.exe"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\PneumaCAD"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  ; Projetos, registros e preferências do usuário ficam onde estão.
SectionEnd
