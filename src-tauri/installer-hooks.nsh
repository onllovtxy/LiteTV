!macro NSIS_HOOK_PREINSTALL
  SetOverwrite on
  ; 检测并关闭正在运行的 litetv.exe（含子进程），实现无缝覆盖安装
  nsExec::ExecToStack '"$SYSDIR\taskkill.exe" /F /T /IM litetv.exe'
  Pop $0
  Pop $1
  ${If} $0 == 0
    DetailPrint "已自动关闭正在运行的 LiteTV 进程，继续覆盖安装..."
    Sleep 800
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; 卸载前自动关闭正在运行的 litetv.exe
  nsExec::ExecToStack '"$SYSDIR\taskkill.exe" /F /T /IM litetv.exe'
  Pop $0
  Pop $1
  ${If} $0 == 0
    Sleep 800
  ${EndIf}
!macroend
