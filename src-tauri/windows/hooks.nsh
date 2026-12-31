; O Windows guarda os ícones que já mostrou. Sem este aviso, quem atualiza continua
; vendo o ícone da versão anterior nos atalhos. SHCNE_ASSOCCHANGED = 0x08000000.
!macro NSIS_HOOK_POSTINSTALL
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend
