' Abre el lanzador visual (shadex-launcher.ps1) sin ventana de consola.
' Lo llama "ShadeX Launcher.cmd". WPF necesita -STA.

Dim fso, here, ps1, sh
Set fso = CreateObject("Scripting.FileSystemObject")
here = fso.GetParentFolderName(WScript.ScriptFullName)   ' ...\ShadeX\bin
ps1 = fso.BuildPath(here, "shadex-launcher.ps1")

If Not fso.FileExists(ps1) Then
    MsgBox "No esta " & ps1, 16, "ShadeX Launcher"
    WScript.Quit 1
End If

Set sh = CreateObject("WScript.Shell")
sh.Run "powershell.exe -NoProfile -STA -ExecutionPolicy Bypass -WindowStyle Hidden -File """ & ps1 & """", 0, False
