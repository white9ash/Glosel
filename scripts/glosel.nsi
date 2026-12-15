Unicode true
RequestExecutionLevel user
SetCompressor zlib
Name "Glosel"
OutFile "${OUTPUT}"
!include LogicLib.nsh
!include x64.nsh
!include WordFunc.nsh
LoadLanguageFile "${NSISDIR}\Contrib\Language files\SimpChinese.nlf"

; 验收包单独编译，不允许通过运行参数重定向正式包的安装位置或注册表。
!ifdef C19_ROOT
    !define HOME "${C19_ROOT}\Programs\Glosel"
    !define LINK "${C19_ROOT}\Glosel.lnk"
    !define ARP "Software\Glosel_C19_${C19_ID}\Uninstall"
    !define RUN "Software\Glosel_C19_${C19_ID}\Run"
!else
    !define HOME "$LOCALAPPDATA\Programs\Glosel"
    !define LINK "$SMPROGRAMS\Glosel.lnk"
    !define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\Glosel"
    !define RUN "Software\Microsoft\Windows\CurrentVersion\Run"
!endif
!define APP "$INSTDIR\glosel.exe"
!define UN "$INSTDIR\Uninstall.exe"
; 第 2 版卸载器可以继续核验后续三段式版本，旧原型的卸载器只认原版。
!define OWNER "Glosel.PerUser.x64.2"
!define TRANSITION "${VERSION}/${SHA256}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Glosel"
VIAddVersionKey "FileDescription" "Glosel 当前用户安装程序"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Glosel contributors"
Page instfiles
UninstPage instfiles

Var Hash
Var FileName
Var AppHash
Var LinkHash
Var UnHash
Var Installed
Var Pending
Var Staged

; 用只读文件句柄计算三个固定文件的 SHA-256。拒绝目录、重解析点与异常大小。
!macro HashFunction Prefix
Function ${Prefix}HashFile
    StrCpy $Hash ""
    System::Call 'kernel32::GetFileAttributesW(w "$FileName") i.r0'
    IntOp $0 $0 & 0x410
    StrCmp $0 0 0 done
    ClearErrors
    FileOpen $0 "$FileName" r
    IfErrors done
    FileSeek $0 0 END $1
    IfErrors close
    FileSeek $0 0 SET
    IfErrors close
    ${If} $1 <= 0
    ${OrIf} $1 > 67108864
        Goto close
    ${EndIf}
    System::Alloc $1
    Pop $2
    StrCmp $2 0 close
    System::Call 'kernel32::ReadFile(p r0, p r2, i r1, *i .r3, p 0) i.r4'
    StrCmp $4 0 free
    StrCmp $3 $1 0 free
    System::Alloc 32
    Pop $3
    StrCmp $3 0 free
    System::Call 'crypt32::CryptHashCertificate2(w "SHA256", i 0, p 0, p r2, i r1, p r3, *i 32) i.r4'
    ${If} $4 != 0
        System::Call 'crypt32::CryptBinaryToStringW(p r3, i 32, i 0x4000000c, w .r5, *i 65) i.r4'
        StrCmp $4 0 +2
        StrCpy $Hash $5
    ${EndIf}
    System::Free $3
free:
    System::Free $2
close:
    FileClose $0
done:
FunctionEnd
!macroend
!insertmacro HashFunction ""
!insertmacro HashFunction "un."

!macro Fail Text
    MessageBox MB_ICONSTOP|MB_OK "${Text}" /SD IDOK
    SetErrorLevel 1
    Quit
!macroend

!macro Initialize
    SetShellVarContext current
    SetRegView 64
    ; 同会话内的安装和卸载不能交错。进程退出时由系统关闭互斥体句柄。
    System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\Glosel.PerUser.Setup") p.r0 ?e'
    Pop $1
    ${If} $0 == 0
    ${OrIf} $1 == 183
        !insertmacro Fail "另一个安装或卸载进程正在运行。"
    ${EndIf}
    ${IfNot} ${IsNativeAMD64}
        !insertmacro Fail "仅支持 Windows x86_64。"
    ${EndIf}
    ; 不允许 /D 或移动后的卸载器改写目标。
!ifndef C19_ROOT
    ${If} $LOCALAPPDATA == ""
    ${OrIf} $SMPROGRAMS == ""
        !insertmacro Fail "无法定位当前用户的本地应用目录或开始菜单。"
    ${EndIf}
!endif
    StrCpy $INSTDIR "${HOME}"
    StrLen $0 $INSTDIR
    ${If} $0 > 235
        !insertmacro Fail "安装路径过长。"
    ${EndIf}
    StrLen $0 "${LINK}"
    ${If} $0 > 259
        !insertmacro Fail "开始菜单路径过长。"
    ${EndIf}
!macroend

Function .onInit
    !insertmacro Initialize
    MessageBox MB_YESNO|MB_ICONQUESTION "将 Glosel ${VERSION} 安装到 $INSTDIR 并创建开始菜单快捷方式？$\r$\n请先退出 Glosel。安装不会自动运行程序或开启登录启动。" /SD IDYES IDYES next
    SetErrorLevel 2
    Quit
next:
FunctionEnd

Function un.onInit
    !insertmacro Initialize
    MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "从 $INSTDIR 卸载 Glosel？$\r$\n请先退出程序。保留配置、收藏、词库及系统凭据。" /SD IDYES IDYES next
    SetErrorLevel 2
    Quit
next:
FunctionEnd

!macro ReadHash Prefix Path RegValue
    StrCpy $FileName "${Path}"
    Call ${Prefix}HashFile
    ReadRegStr $0 HKCU "${ARP}" "${RegValue}"
    StrCmp $Hash "" conflict
    StrCmp $Hash $0 0 conflict
!macroend

; 包含断开的链接在内，只有明确不存在的路径才可以使用。
!macro RequireAbsent Path
    System::Call 'kernel32::GetFileAttributesW(w "${Path}") i.r0 ?e'
    Pop $1
    StrCmp $0 -1 0 conflict
    ${If} $1 != 2
    ${AndIf} $1 != 3
        Goto conflict
    ${EndIf}
!macroend

!macro CheckHome
    System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR") i.r0'
    IntOp $0 $0 & 0x410
    StrCmp $0 16 0 conflict
    !insertmacro RequireAbsent "$INSTDIR\glosel.portable"
    !insertmacro RequireAbsent "$INSTDIR\GloselData"
!macroend

; 安装和卸载共用的归属检查。主程序在切换中断时还可能是待提交的版本。
!macro CheckOwner Prefix
    !insertmacro CheckHome
    ReadRegStr $0 HKCU "${ARP}" "GloselOwner"
    StrCmpS $0 "${OWNER}" 0 conflict
    ReadRegStr $0 HKCU "${ARP}" "InstallLocation"
    StrCmpS $0 "$INSTDIR" 0 conflict
    ReadRegStr $0 HKCU "${ARP}" "UninstallString"
    StrCmpS $0 '"${UN}"' 0 conflict
    ReadRegStr $0 HKCU "${ARP}" "DisplayIcon"
    StrCmpS $0 "${APP}" 0 conflict
    ReadRegStr $0 HKCU "${ARP}" "DisplayName"
    StrCmpS $0 "Glosel" 0 conflict
    ReadRegStr $Installed HKCU "${ARP}" "DisplayVersion"
    StrCmp $Installed "" conflict
    ReadRegStr $Pending HKCU "${ARP}" "GloselUpgrade"
    ReadRegStr $AppHash HKCU "${ARP}" "AppSHA256"
    StrCmp $AppHash "" conflict
    ; 除了切换后补登记的情况，版本和摘要必须仍与上次提交的记录一致。
    ${If} $Pending == ""
        ReadRegStr $0 HKCU "${ARP}" "GloselBuild"
        StrCmpS $0 "$Installed/$AppHash" 0 conflict
    ${EndIf}
    !insertmacro ReadHash "${Prefix}" "${UN}" UninstallSHA256
    !insertmacro ReadHash "${Prefix}" "${LINK}" LinkSHA256
!macroend

!macro RemoveRegistration
    DeleteRegValue HKCU "${ARP}" "GloselOwner"
    DeleteRegValue HKCU "${ARP}" "InstallLocation"
    DeleteRegValue HKCU "${ARP}" "DisplayVersion"
    DeleteRegValue HKCU "${ARP}" "DisplayIcon"
    DeleteRegValue HKCU "${ARP}" "UninstallString"
    DeleteRegValue HKCU "${ARP}" "AppSHA256"
    DeleteRegValue HKCU "${ARP}" "GloselBuild"
    DeleteRegValue HKCU "${ARP}" "LinkSHA256"
    DeleteRegValue HKCU "${ARP}" "UninstallSHA256"
    DeleteRegValue HKCU "${ARP}" "DisplayName"
    DeleteRegKey /ifempty HKCU "${ARP}"
!macroend

Section "Glosel"
    ; 已存在的同名登记项即使没有任何值，也不能当成可写的新项目。
    System::Call 'advapi32::RegOpenKeyExW(p 0x80000001, w "${ARP}", i 0, i 0x20119, *p .r1) i.r0'
    StrCmp $0 2 fresh
    StrCmp $0 0 0 conflict
    System::Call 'advapi32::RegCloseKey(p r1)'
    !insertmacro CheckOwner ""
    StrCpy $FileName "${APP}"
    Call HashFile
    StrCmp $Hash "" conflict
    ; 只由同一目标包继续未完成的切换。新文件已就位时只补登记。
    StrCmp $Pending "" normal
    StrCmpS $Pending "${TRANSITION}" 0 conflict
    StrCmp $Hash "${SHA256}" finishUpgrade
normal:
    StrCmp $Hash $AppHash 0 conflict
    ${VersionCompare} "${VERSION}" "$Installed" $0
    StrCmp $0 1 upgrade
    StrCmpS $Installed "${VERSION}" 0 conflict
    StrCmp $Hash "${SHA256}" success conflict
upgrade:
    ; 不运行旧程序，也不打开用户数据库。已核验的快捷方式和卸载器保持不变。
    ClearErrors
    GetTempFileName $Staged "$INSTDIR"
    IfErrors upgradeFailed
    File /oname=$Staged "glosel.exe"
    IfErrors stageFailed
    StrCpy $FileName $Staged
    Call HashFile
    StrCmp $Hash "${SHA256}" 0 stageFailed
    ClearErrors
    WriteRegStr HKCU "${ARP}" "GloselUpgrade" "${TRANSITION}"
    IfErrors stageFailed
    System::Call 'kernel32::MoveFileExW(w "$Staged", w "${APP}", i 9) i.r0'
    StrCmp $0 0 moveFailed
!ifdef C19_ROOT
!ifdef C20_STOP
    ; 仅供隔离测试，在文件切换成功、登记尚未提交时退出。
    SetErrorLevel 86
    Quit
!endif
!endif
finishUpgrade:
    ClearErrors
    WriteRegStr HKCU "${ARP}" "AppSHA256" "${SHA256}"
    WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${ARP}" "GloselBuild" "${TRANSITION}"
    IfErrors upgradeFailed
    DeleteRegValue HKCU "${ARP}" "GloselUpgrade"
    IfErrors upgradeFailed
    Goto success
moveFailed:
    DeleteRegValue HKCU "${ARP}" "GloselUpgrade"
stageFailed:
    Delete "$Staged"
upgradeFailed:
    !insertmacro Fail "升级未完成。请退出 Glosel、检查权限及磁盘空间，再用同一安装包重试。"
fresh:
    ; 卸载后可以留下手动词库。只允许使用空闲的三个目标路径。
    !insertmacro RequireAbsent "${LINK}"
    !insertmacro RequireAbsent "${APP}"
    !insertmacro RequireAbsent "${UN}"
    ClearErrors
    CreateDirectory "$INSTDIR"
    IfErrors conflict
    !insertmacro CheckHome
    ClearErrors
    SetOutPath "$INSTDIR"
    IfErrors rollback
    SetOverwrite off
    File "glosel.exe"
    IfErrors rollback
    StrCpy $FileName "${APP}"
    Call HashFile
    StrCmp $Hash "${SHA256}" 0 rollback
    StrCpy $AppHash $Hash
    WriteUninstaller "${UN}"
    IfErrors rollback
    StrCpy $FileName "${UN}"
    Call HashFile
    StrCmp $Hash "" rollback
    StrCpy $UnHash $Hash
    CreateShortcut "${LINK}" "${APP}"
    IfErrors rollback
    StrCpy $FileName "${LINK}"
    Call HashFile
    StrCmp $Hash "" rollbackLink
    StrCpy $LinkHash $Hash
    ClearErrors
    WriteRegStr HKCU "${ARP}" "GloselOwner" "${OWNER}"
    WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${ARP}" "DisplayIcon" "${APP}"
    WriteRegStr HKCU "${ARP}" "UninstallString" '"${UN}"'
    WriteRegStr HKCU "${ARP}" "AppSHA256" "$AppHash"
    WriteRegStr HKCU "${ARP}" "GloselBuild" "${VERSION}/$AppHash"
    WriteRegStr HKCU "${ARP}" "LinkSHA256" "$LinkHash"
    WriteRegStr HKCU "${ARP}" "UninstallSHA256" "$UnHash"
    WriteRegStr HKCU "${ARP}" "DisplayName" "Glosel"
    IfErrors rollbackReg
    Goto success
rollbackReg:
    !insertmacro RemoveRegistration
rollbackLink:
    Delete "${LINK}"
rollback:
    SetOutPath "$TEMP"
    Delete "${UN}"
    Delete "${APP}"
    RMDir "$INSTDIR"
    !insertmacro Fail "安装失败。请检查可用空间和当前用户权限。"
conflict:
    !insertmacro Fail "安装目录、程序版本、快捷方式或登记项冲突。请先核对原文件，未覆盖现有安装。"
success:
    SetErrorLevel 0
SectionEnd

; 先检查所有文件能否删除，避免快捷方式或卸载器被占用时先删除主程序。
!macro CheckRemoval Path
    System::Call 'kernel32::GetFileAttributesW(w "${Path}") i.r0'
    IntOp $0 $0 & 1
    StrCmp $0 0 0 busy
    System::Call 'kernel32::CreateFileW(w "${Path}", i 0x10000, i 7, p 0, i 3, i 0, p 0) p.r0'
    StrCmp $0 -1 busy
    System::Call 'kernel32::CloseHandle(p r0)'
!macroend

Section "Uninstall"
    !insertmacro CheckOwner "un."
    StrCmp $Pending "" 0 conflict
    !insertmacro ReadHash "un." "${APP}" AppSHA256
    !insertmacro CheckRemoval "${APP}"
    !insertmacro CheckRemoval "${LINK}"
    !insertmacro CheckRemoval "${UN}"
    SetOutPath "$TEMP"
    ClearErrors
    Delete "${APP}"
    IfErrors busy
    ; 与应用层一致，只有带引号的完整路径严格相同时才移除登录项。
    StrCpy $3 1024
    System::Call 'advapi32::RegGetValueW(p 0x80000001, w "${RUN}", w "Glosel", i 0x10000002, *i .r1, w .r2, *i r3 r3) i.r0'
    ${If} $0 == 0
    ${AndIf} $1 == 1
        StrLen $4 '"${APP}"'
        IntOp $4 $4 + 1
        IntOp $4 $4 * 2
        StrCmp $3 $4 0 skip
        StrCmpS $2 '"${APP}"' 0 skip
        DeleteRegValue HKCU "${RUN}" "Glosel"
    ${EndIf}
skip:
    Delete "${LINK}"
    Delete "${UN}"
    IfErrors busy
    !insertmacro RemoveRegistration
    IfErrors busy
    RMDir "$INSTDIR"
    SetErrorLevel 0
    Goto done
conflict:
    !insertmacro Fail "文件或登记项归属不符，已停止卸载。请检查程序、开始菜单和卸载记录。"
busy:
    !insertmacro Fail "无法完成卸载，请退出程序并检查文件占用和权限。"
done:
SectionEnd
