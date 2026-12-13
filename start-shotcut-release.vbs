Option Explicit

Dim fs, shell, root, product
Set fs = CreateObject("Scripting.FileSystemObject")
Set shell = CreateObject("WScript.Shell")
root = fs.GetParentFolderName(WScript.ScriptFullName)
product = fs.BuildPath(root, "target\release\shotcut.exe")

If Not fs.FileExists(product) Then
    MsgBox "The local release build is missing:" & vbCrLf & product & vbCrLf & vbCrLf & _
        "This launcher does not build or download anything. Supply a validated local release build first.", _
        vbOKOnly + vbCritical, "Shotcut Rust - Cannot launch"
    WScript.Quit 1
End If

On Error Resume Next
shell.CurrentDirectory = root
If Err.Number <> 0 Then
    MsgBox "Cannot enter the project folder:" & vbCrLf & root & vbCrLf & Err.Description, _
        vbOKOnly + vbCritical, "Shotcut Rust - Cannot launch"
    WScript.Quit 1
End If

' Launch the GUI executable directly: never a CMD/PowerShell wrapper.
' Tool discovery and missing-tool diagnostics belong to the application GUI.
shell.Run Chr(34) & product & Chr(34), 1, False
If Err.Number <> 0 Then
    MsgBox "Cannot start Shotcut Rust:" & vbCrLf & product & vbCrLf & Err.Description, _
        vbOKOnly + vbCritical, "Shotcut Rust - Cannot launch"
    WScript.Quit 1
End If
On Error GoTo 0
