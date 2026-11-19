; Hooks do instalador NSIS do Tauri (bundle.windows.nsis.installerHooks).
; Na desinstalação, remove o pacote de identidade do menu de contexto do Windows 11
; (registrado pelo toggle do app). Erros são ignorados: o pacote pode nem existir.

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec 'powershell.exe -NoLogo -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -Command "try { Get-AppxPackage -Name Umbra.Editor | Remove-AppxPackage } catch { }"'
  Pop $0
!macroend
