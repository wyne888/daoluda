Option Explicit
Dim fso, shell, dir, py, app
Set fso = CreateObject("Scripting.FileSystemObject")
Set shell = CreateObject("WScript.Shell")
dir = fso.GetParentFolderName(WScript.ScriptFullName)
py = fso.BuildPath(dir, ".venv\Scripts\pythonw.exe")
app = fso.BuildPath(dir, "dydown_app.py")
If Not fso.FileExists(py) Then
    MsgBox "没找到 " & py & "，请确认程序文件夹完整。", vbExclamation, "抖音下载器"
    WScript.Quit 1
End If
shell.CurrentDirectory = dir
shell.Run """" & py & """ """ & app & """", 0, False
