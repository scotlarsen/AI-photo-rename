; NSIS hooks for SceneStamp.AI — runs during install/uninstall.
;
; The bundled InsightFace sidecar (insightface-server.exe) keeps DLLs
; (MSVCP140.dll, onnxruntime.dll, ...) memory-mapped while it's alive.
; If a previous version is still running when the user reinstalls, the
; new installer can't overwrite those files and aborts with
; "Error opening file for writing".
;
; Both hooks taskkill the sidecar (and main app, just to be safe) before
; the installer touches any files. /F = force, /T = kill child processes.
; The Sleep gives the kernel a beat to release file handles before we
; try to copy on top.

!macro NSIS_HOOK_PREINSTALL
  DetailPrint "Stopping any running SceneStamp.AI processes..."
  nsExec::Exec 'taskkill /F /T /IM "insightface-server.exe"'
  nsExec::Exec 'taskkill /F /T /IM "SceneStamp.AI.exe"'
  nsExec::Exec 'taskkill /F /T /IM "photo-rename.exe"'
  Sleep 1500
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DetailPrint "Stopping any running SceneStamp.AI processes..."
  nsExec::Exec 'taskkill /F /T /IM "insightface-server.exe"'
  nsExec::Exec 'taskkill /F /T /IM "SceneStamp.AI.exe"'
  nsExec::Exec 'taskkill /F /T /IM "photo-rename.exe"'
  Sleep 1500
!macroend
