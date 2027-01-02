; Built by build-delivery.py from the clean portable stage, using NSIS 3 Unicode.
Unicode true
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "nsDialogs.nsh"
!include "x64.nsh"
!include "settings.nsh"

!define LL_REG "Software\Microsoft\Windows\CurrentVersion\Uninstall\LL远程"
!define WV_REG "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
Name "LL远程"
Caption "LL远程 ${LL_DELIVERY} 安装向导"
UninstallCaption "卸载 LL远程"
BrandingText "LL远程  ${LL_DELIVERY}   ·   Windows x64"
OutFile "${LL_SETUP}"
InstallDir "$LOCALAPPDATA\Programs\LLRemote"
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 32
SetDatablockOptimize on
ManifestDPIAware true
ShowInstDetails nevershow
ShowUninstDetails nevershow
VIProductVersion "${LL_VERSION}.0"
VIAddVersionKey /LANG=2052 "ProductName" "LL远程"
VIAddVersionKey /LANG=2052 "CompanyName" "LL远程"
VIAddVersionKey /LANG=2052 "LegalCopyright" "LL远程"
VIAddVersionKey /LANG=2052 "FileDescription" "LL远程 安装程序"
VIAddVersionKey /LANG=2052 "FileVersion" "${LL_VERSION}"
VIAddVersionKey /LANG=2052 "ProductVersion" "${LL_VERSION}"

Var Registered
Var Links
Var Source
Var Erase
Var DesktopBox
Var ImportBox
Var SourceText
Var BrowseButton
Var EraseBox
Var Result
Var Message
Var Lock
Var Online

!define MUI_ICON "${LL_ICON}"
!define MUI_UNICON "${LL_ICON}"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "header.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "header.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "welcome.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "welcome.bmp"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "欢迎安装 LL远程"
!define MUI_WELCOMEPAGE_TEXT "版本 ${LL_DELIVERY}  ·  Windows x64$\r$\n$\r$\n安装后可从开始菜单打开 LL远程。首次安装时，可以从本机便携版导入账号、收藏和配对。$\r$\n$\r$\n升级或导入前，请从系统托盘完全退出 LL远程。$\r$\n$\r$\n程序使用系统 WebView2，运行时需要管理员授权。"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipOnlinePage
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE BeforeDirectory
!define MUI_DIRECTORYPAGE_TEXT_TOP "为当前 Windows 用户选择安装文件夹。请使用空目录，避免与便携版或个人资料混放。"
!insertmacro MUI_PAGE_DIRECTORY
Page custom OptionsPage OptionsLeave
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "LL远程已安装"
!define MUI_FINISHPAGE_TEXT "可从开始菜单打开 LL远程。$\r$\n$\r$\n个人资料由当前 Windows 用户单独保存。可在「设置 → 组件与存储」检查更新。在线升级完成后将自动打开 LL远程。"
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION Launch
!define MUI_FINISHPAGE_RUN_TEXT "立即运行 LL远程"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipOnlinePage
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
UninstPage custom un.Options un.OptionsLeave
!insertmacro MUI_UNPAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "LL远程已卸载"
!define MUI_FINISHPAGE_TEXT "已移除当前安装版。其他便携版、独立安装的 Sunshine 和共用的虚拟显示驱动均已保留。"
!insertmacro MUI_UNPAGE_FINISH
!insertmacro MUI_LANGUAGE "SimpChinese"
SetFont /LANG=2052 "Microsoft YaHei UI" 9

!macro Initialize
  SetShellVarContext current
  SetRegView 64
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "LL远程需要 64 位 Windows。" /SD IDOK
    SetErrorLevel 10
    Abort
  ${EndIf}
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\LLRemoteSetup-cn.llremote.desktop") p.r0 ?e'
  Pop $1
  StrCpy $Lock $0
  ${If} $1 = 183
  ${OrIf} $Lock = 0
    MessageBox MB_ICONSTOP "已有安装或卸载程序正在运行，请稍后重试。" /SD IDOK
    SetErrorLevel 10
    Abort
  ${EndIf}
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File /oname=Maintenance.ps1 "${__FILEDIR__}\Maintenance.ps1"
  StrCpy $Source ""
  StrCpy $Erase 0
  StrCpy $Links 0
  StrCpy $Online 0
!macroend

Function .onInit
  !insertmacro Initialize
  StrCpy $Links 2
  ReadRegStr $Registered HKCU "${LL_REG}" "InstallLocation"
  ${If} $Registered != ""
    ${If} $INSTDIR == "$LOCALAPPDATA\Programs\LLRemote"
      StrCpy $INSTDIR $Registered
    ${EndIf}
    ReadRegDWORD $0 HKCU "${LL_REG}" "Desktop"
    ${If} $0 != 1
      StrCpy $Links 1
    ${EndIf}
  ${EndIf}
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/LLUPDATE" $1
  ${IfNot} ${Errors}
    ReadEnvStr $2 "LL_UPDATE_EXE"
    ReadEnvStr $3 "LL_UPDATE_TO"
    ${If} $Registered == ""
    ${OrIf} $Registered != $INSTDIR
    ${OrIf} $2 != "$INSTDIR\LLRemote.exe"
    ${OrIf} $3 != "${LL_VERSION}"
      SetErrorLevel 13
      Abort
    ${EndIf}
    StrCpy $Online 1
    StrCpy $Links 0
    SetAutoClose true
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/NS" $1
  ${IfNot} ${Errors}
    StrCpy $Links 0
  ${EndIf}
  ClearErrors
FunctionEnd

Function un.onInit
  !insertmacro Initialize
  File /oname=install-files.json "install-files.json"
FunctionEnd

; Directory strings are passed as data, never as PowerShell source or command arguments.
!macro Maintenance OP
  StrCpy $0 $Online
  System::Call 'kernel32::SetEnvironmentVariableW(w "LL_SETUP_ONLINE", w r0) i.r1'
  StrCpy $0 $INSTDIR
  System::Call 'kernel32::SetEnvironmentVariableW(w "LL_SETUP_TARGET", w r0) i.r1'
  StrCpy $0 $Source
  System::Call 'kernel32::SetEnvironmentVariableW(w "LL_SETUP_SOURCE", w r0) i.r1'
  nsExec::ExecToStack '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\Maintenance.ps1" -Action ${OP} -Version ${LL_VERSION} -InventoryHash ${LL_INVENTORY_SHA256} -SizeKB ${LL_SIZE_KB} -Links $Links -Erase $Erase'
  Pop $Result
  Pop $0
!macroend

!macro ReportError
  ${Switch} $Result
    ${Case} 11
      StrCpy $Message "请选择独立的本地文件夹，避开资料目录和目录联接。安装路径长度不能超过 120 个字符。"
      ${Break}
    ${Case} 12
      StrCpy $Message "这里已有便携版。请选择其他安装目录，随后可从便携版导入资料。"
      ${Break}
    ${Case} 13
      StrCpy $Message "无法核对当前安装的登记信息。请从 Windows「已安装的应用」确认原版本和安装位置。"
      ${Break}
    ${Case} 14
      StrCpy $Message "已安装更高版本。为保护数据，请使用相同或更新的版本。"
      ${Break}
    ${Case} 15
      StrCpy $Message "所选文件夹不为空。请选择一个新的文件夹。"
      ${Break}
    ${Case} 16
      StrCpy $Message "程序文件正被使用或不可写。请在系统托盘中完全退出 LL远程后重试。"
      ${Break}
    ${Case} 17
      StrCpy $Message "已有资料或无法确认资料归属。请保留现有资料，不要导入或清除。"
      ${Break}
    ${Case} 18
      StrCpy $Message "请选择已使用过的便携版根目录，其中应包含 LLRemote.exe、portable.flag 和 Data 文件夹。"
      ${Break}
    ${Case} 19
      StrCpy $Message "尚有屏幕或防火墙恢复记录。请在原版本恢复显示、停止接受控制并完全退出，或选择保留资料。"
      ${Break}
    ${Case} 20
      StrCpy $Message "无法核对程序文件清单。请使用与安装版本匹配的完整安装包。"
      ${Break}
    ${Case} 21
      StrCpy $Message "有程序文件已被修改，或与其他文件同名。请先备份这些文件，再重新安装。"
      ${Break}
    ${Case} 22
      StrCpy $Message "复制校验未通过。请检查可用空间和文件是否仍在使用。"
      ${Break}
    ${Case} 23
      StrCpy $Message "无法移除当前安装的登录任务。请在 LL远程设置中关闭开机自启动，完全退出后重试。"
      ${Break}
    ${Default}
      StrCpy $Message "操作未完成（$Result）。请检查磁盘空间、写入权限和 Windows PowerShell 是否可用。"
  ${EndSwitch}
  MessageBox MB_ICONSTOP "$Message" /SD IDOK
  SetErrorLevel $Result
  Abort
!macroend

Function BeforeDirectory
  ${If} $Registered != ""
    Abort
  ${EndIf}
FunctionEnd

; The application has already collected consent. Show only installation progress.
Function SkipOnlinePage
  ${If} $Online = 1
    Abort
  ${EndIf}
FunctionEnd

Function ToggleImport
  ${NSD_GetState} $ImportBox $0
  EnableWindow $SourceText $0
  EnableWindow $BrowseButton $0
FunctionEnd

Function ChooseSource
  nsDialogs::SelectFolderDialog "选择便携版中 LLRemote.exe 所在的文件夹" "$Source"
  Pop $0
  ${If} $0 != error
    ${NSD_SetText} $SourceText $0
  ${EndIf}
FunctionEnd

Function OptionsPage
  ${If} $Online = 1
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "安装选项" "选择快捷方式和个人资料的处理方式。"
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateCheckbox} 0 1u 100% 13u "创建桌面快捷方式"
  Pop $DesktopBox
  ${If} $Links = 2
    ${NSD_Check} $DesktopBox
  ${ElseIf} $Links = 0
    EnableWindow $DesktopBox 0
  ${EndIf}
  StrCpy $ImportBox ""
  ${If} $Registered != ""
    ${NSD_CreateLabel} 0 29u 100% 26u "已安装 LL远程。本次将在原目录更新程序，保留账号、设置、收藏、配对和其他个人资料。"
    Pop $0
    ${NSD_CreateLabel} 0 63u 100% 34u "安装位置$\r$\n$INSTDIR"
    Pop $0
  ${ElseIf} ${FileExists} "$LOCALAPPDATA\LLRemote\*.*"
    ${NSD_CreateLabel} 0 30u 100% 32u "已检测到安装版资料，将继续使用。为避免覆盖已有内容，本次不导入便携版。"
    Pop $0
  ${Else}
    ${NSD_CreateCheckbox} 0 24u 100% 14u "从本机便携版复制资料（可选）"
    Pop $ImportBox
    ${NSD_CreateDirRequest} 0 43u 77% 14u "$Source"
    Pop $SourceText
    ${NSD_CreateBrowseButton} 79% 42u 21% 16u "浏览…"
    Pop $BrowseButton
    ${NSD_OnClick} $BrowseButton ChooseSource
    ${NSD_OnClick} $ImportBox ToggleImport
    ${If} $Source != ""
      ${NSD_Check} $ImportBox
    ${EndIf}
    Call ToggleImport
    ${NSD_CreateLabel} 0 65u 100% 38u "选择旧版 LLRemote.exe 所在的文件夹。将复制 Data 和根目录 config，原文件保留。请仅导入自己的可信资料。更换电脑或 Windows 用户后需要重新认证。"
    Pop $0
  ${EndIf}
  ${NSD_CreateLabel} 0 114u 100% 30u "安装版资料目录$\r$\n$LOCALAPPDATA\LLRemote"
  Pop $0
  nsDialogs::Show
FunctionEnd

Function OptionsLeave
  StrCpy $Source ""
  ${If} $ImportBox != ""
    ${NSD_GetState} $ImportBox $0
    ${If} $0 = ${BST_CHECKED}
      ${NSD_GetText} $SourceText $Source
      ${If} $Source == ""
        MessageBox MB_ICONEXCLAMATION "请先选择便携版所在的文件夹。"
        Abort
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} $Links != 0
    ${NSD_GetState} $DesktopBox $0
    IntOp $Links $0 + 1
  ${EndIf}
  !insertmacro Maintenance Check
  ${If} $Result != 0
    !insertmacro ReportError
  ${EndIf}
  SetErrorLevel 0
FunctionEnd

Function un.Options
  !insertmacro MUI_HEADER_TEXT "保留个人资料" "默认仅卸载当前安装版及其快捷方式和登录启动项。"
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 2u 100% 36u "保留资料后，在本机同一 Windows 用户下重新安装可以继续使用原有设置、收藏和配对。其他便携版的资料不会受影响。"
  Pop $0
  ${NSD_CreateLabel} 0 47u 100% 34u "当前用户的资料目录$\r$\n$LOCALAPPDATA\LLRemote"
  Pop $0
  ${NSD_CreateCheckbox} 0 92u 100% 14u "同时永久删除上述目录的个人资料"
  Pop $EraseBox
  StrCpy $Message "删除后将丢失登录凭据、历史、收藏和已有配对。此操作无法撤销。"
  ${If} ${FileExists} "$LOCALAPPDATA\LLRemote\virtual-display-session.json"
  ${OrIf} ${FileExists} "$LOCALAPPDATA\LLRemote\annotation-firewall.json*"
  ${OrIf} ${FileExists} "$LOCALAPPDATA\LLRemote\network-firewall\sunshine.json"
  ${OrIf} ${FileExists} "$LOCALAPPDATA\LLRemote\network-firewall\sunshine.json.pending"
  ${OrIf} ${FileExists} "$LOCALAPPDATA\LLRemote\network-firewall\sunshine-direct.active"
    EnableWindow $EraseBox 0
    StrCpy $Message "有待恢复的屏幕或防火墙记录，将保留资料。建议先运行 LL远程，恢复显示并停止接受控制后再卸载。"
  ${ElseIfNot} ${FileExists} "$LOCALAPPDATA\LLRemote\preferences.json"
    EnableWindow $EraseBox 0
    StrCpy $Message "没有可确认归属的安装版偏好文件，将保留现有资料。"
  ${EndIf}
  ${NSD_CreateLabel} 0 112u 100% 33u "$Message"
  Pop $0
  nsDialogs::Show
FunctionEnd

Function un.OptionsLeave
  ${NSD_GetState} $EraseBox $Erase
  ${If} $Erase = ${BST_CHECKED}
    MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "确定永久删除当前用户的全部安装版资料？$\r$\n$\r$\n$LOCALAPPDATA\LLRemote" IDYES confirmed
    Abort
  ${EndIf}
  confirmed:
FunctionEnd

Function Launch
  SetOutPath "$INSTDIR"
  ExecShell "open" "$INSTDIR\LLRemote.exe"
FunctionEnd

Function FindWebView
  SetRegView 32
  ReadRegStr $0 HKLM "${WV_REG}" "pv"
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKCU "${WV_REG}" "pv"
  ${EndIf}
  SetRegView 64
  ClearErrors
FunctionEnd

Section "LL远程"
  IfSilent check
  StrCmp $Online 1 check ready
  check:
    !insertmacro Maintenance Check
    ${If} $Result != 0
      !insertmacro ReportError
    ${EndIf}
  ready:
  Call FindWebView
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    MessageBox MB_YESNO|MB_ICONQUESTION "LL远程需要 Microsoft Edge WebView2。现在从微软下载并安装运行时吗？" /SD IDYES IDNO later
    DetailPrint "正在准备 Microsoft Edge WebView2…"
    !insertmacro Maintenance WebView
    Call FindWebView
    ${If} $0 == ""
    ${OrIf} $0 == "0.0.0.0"
      MessageBox MB_ICONEXCLAMATION "WebView2 未安装成功。可稍后按 LL远程启动提示安装微软官方运行时。" /SD IDOK
    ${EndIf}
  ${EndIf}
  later:
  SetDetailsPrint textonly
  DetailPrint "正在解压 LL远程及内核组件…"
  SetDetailsPrint none
  !include "payload.nsh"
  SetOutPath "$PLUGINSDIR\payload"
  File "install-files.json"
  WriteUninstaller "$PLUGINSDIR\payload\uninstall.exe"
  SetOutPath "$PLUGINSDIR"
  SetDetailsPrint textonly
  DetailPrint "正在校验并安装程序文件…"
  !insertmacro Maintenance Install
  ${If} $Result != 0
    !insertmacro ReportError
  ${EndIf}
  SetErrorLevel 0
SectionEnd

Section "Uninstall"
  DetailPrint "正在核对并移除当前安装的程序文件…"
  !insertmacro Maintenance Uninstall
  ${If} $Result != 0
    !insertmacro ReportError
  ${EndIf}
  SetErrorLevel 0
SectionEnd
