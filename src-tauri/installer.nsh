; The uninstaller itself only knows the WebView2 folder. The history lives in another one.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    RmDir /r "$LOCALAPPDATA\ClipRefine"
  ${EndIf}
!macroend
