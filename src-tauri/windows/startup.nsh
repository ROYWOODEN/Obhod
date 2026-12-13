!define OBHOD_STARTUP_EXE "Obhod.ZapretStartup.exe"
!define OBHOD_REPAIR_EXE "Obhod.ZapretRepair.exe"
!define OBHOD_COMPONENT_DIR "Obhod Startup"

!macro OBHOD_STARTUP_DIR output
  !if "${ARCH}" == "x64"
    StrCpy ${output} "$PROGRAMFILES64"
  !else if "${ARCH}" == "arm64"
    StrCpy ${output} "$PROGRAMFILES64"
  !else
    StrCpy ${output} "$PROGRAMFILES"
  !endif
!macroend

!macro NSIS_HOOK_POSTINSTALL
  Push $0
  Push $1
  !insertmacro OBHOD_STARTUP_DIR $0
  System::Call 'kernel32::GetFileAttributesW(w "$0\${OBHOD_COMPONENT_DIR}") i .r1'
  ${If} $1 != -1
    IntOp $1 $1 & 0x400
    ${If} $1 != 0
      Abort "The Obhod startup directory is a reparse point."
    ${EndIf}
  ${EndIf}
  SetOutPath "$0\${OBHOD_COMPONENT_DIR}"
  ; Extract from the installer, never copy from the user-selected directory.
  File "/oname=${OBHOD_STARTUP_EXE}" "${MAINBINARYSRCPATH}"
  File "/oname=${OBHOD_REPAIR_EXE}" "${MAINBINARYSRCPATH}"
  StrCpy $1 1
  ExecWait '"$OUTDIR\${OBHOD_STARTUP_EXE}" --migrate-zapret-startup' $1
  ${If} $1 == 0
    Delete "$0\${OBHOD_STARTUP_EXE}"
  ${Else}
    DetailPrint "Could not migrate an existing Obhod startup task."
  ${EndIf}
  SetOutPath "$INSTDIR"
  Pop $1
  Pop $0
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; An in-place update replaces the executable and preserves the task registration.
  ${If} $UpdateMode <> 1
    Push $0
    Push $1
    !insertmacro OBHOD_STARTUP_DIR $0
    System::Call 'kernel32::GetFileAttributesW(w "$0\${OBHOD_COMPONENT_DIR}") i .r1'
    ${If} $1 != -1
      IntOp $1 $1 & 0x400
      ${If} $1 == 0
        SetOutPath "$0\${OBHOD_COMPONENT_DIR}"
        StrCpy $1 1
        ClearErrors
        ${If} ${FileExists} "$OUTDIR\${OBHOD_STARTUP_EXE}"
          ExecWait '"$OUTDIR\${OBHOD_STARTUP_EXE}" --uninstall-zapret-startup' $1
        ${ElseIf} ${FileExists} "$OUTDIR\${OBHOD_REPAIR_EXE}"
          ExecWait '"$OUTDIR\${OBHOD_REPAIR_EXE}" --uninstall-zapret-startup' $1
        ${EndIf}
        ${If} ${Errors}
          StrCpy $1 1
        ${EndIf}
        SetOutPath "$TEMP"
        ${If} $1 == 0
          Delete "$0\${OBHOD_COMPONENT_DIR}\${OBHOD_STARTUP_EXE}"
          Delete "$0\${OBHOD_COMPONENT_DIR}\${OBHOD_REPAIR_EXE}"
          RMDir "$0\${OBHOD_COMPONENT_DIR}"
        ${Else}
          DetailPrint "Could not remove Obhod startup tasks. Startup files were preserved."
        ${EndIf}
      ${EndIf}
    ${EndIf}
    Pop $1
    Pop $0
  ${EndIf}
!macroend
