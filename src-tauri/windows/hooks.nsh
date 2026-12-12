; NSIS installer hooks: register Mamuk as a mail / calendar handler on install, remove it on
; uninstall. The app also refreshes this registration on every start, so a moved install still works.
; Windows does not let an app make itself the default: the user confirms it in
; Settings > Apps > Default apps, which the app opens from its settings page.

!macro NSIS_HOOK_POSTINSTALL
  ExecWait '"$INSTDIR\mamuk.exe" --register-handlers'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegKey HKCU "Software\Classes\Mamuk.mailto"
  DeleteRegKey HKCU "Software\Classes\Mamuk.webcal"
  DeleteRegKey HKCU "Software\Classes\Mamuk.ics"
  DeleteRegValue HKCU "Software\Classes\.ics\OpenWithProgids" "Mamuk.ics"
  DeleteRegKey HKCU "Software\Mamuk\Capabilities"
  DeleteRegKey /ifempty HKCU "Software\Mamuk"
  DeleteRegValue HKCU "Software\RegisteredApplications" "Mamuk"
!macroend
