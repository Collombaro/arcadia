; Quem desinstala a Arcádia não pode ficar com os links nxm:// (Nexus Mods) apontando
; para um programa que não existe mais. Devolve ao gerenciador anterior, que
; src/nxm.rs guardou, ou apaga o registro. Numa atualização nada muda.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ReadRegStr $0 HKCU "Software\Classes\nxm\shell\open\command" ""
    ${If} $0 == '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
      ReadRegStr $1 HKCU "Software\Classes\nxm\shell\open\command" "ArcadiaPrevious"
      ${If} $1 == ""
        DeleteRegKey HKCU "Software\Classes\nxm"
      ${Else}
        WriteRegStr HKCU "Software\Classes\nxm\shell\open\command" "" $1
        DeleteRegValue HKCU "Software\Classes\nxm\shell\open\command" "ArcadiaPrevious"
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend
