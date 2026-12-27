; Murmur's installer pages: one black window with one button, then a progress
; bar, then "Open Murmur". `installer.nsi` includes this where Tauri's own
; template declares the welcome, reinstall, folder and finish pages.
;
; Only what is seen when someone runs the installer lives here. Silent (/S)
; installs show no window, and passive (/P, in-app updates) ones skip straight
; to the progress bar.
;
; Positions are written for 96 DPI and scaled with `${Px}`. Text that never
; changes is drawn into the pictures in `art\` (see app/scripts/installer-art.mjs),
; so it is in Murmur's own typeface.

!include nsDialogs.nsh

!define GITHUB_URL "https://github.com/cvou7/murmur"
!define WINDOW_WIDTH 500
!define WINDOW_HEIGHT 358

; SetCtlColors takes RRGGBB; the Windows messages and DWM take BBGGRR.
!define COLOR_BG 000000
!define COLOR_TEXT E8E6E3
!define COLOR_DIM 82807D
!define COLOR_LINK A3A19E
!define BGR_BG 0x000000
!define BGR_TITLE_TEXT 0x9EA1A3
!define BGR_BORDER 0x332E2E
!define BGR_TRACK 0x2A2626
!define BGR_FILL 0x7F50E8

Var Dpi
Var ArtScale
Var Font
Var Dialog
Var StatusLabel
Var FolderLabel
Var ShortcutSwitch
Var ShortcutOn
Var GitHubLink
Var Installed ; "1" when there was a copy before this run

; The result is left in $9.
!macro Px value
  IntOp $9 ${value} * $Dpi
  IntOp $9 $9 / 96
!macroend
!define Px "!insertmacro Px"

; Puts `art\<name>` for this screen's scale into the control `hwnd`.
!macro SetPicture hwnd name
  ${NSD_SetImage} ${hwnd} "$PLUGINSDIR\${name}-$ArtScale.bmp" $8
!macroend
!define SetPicture "!insertmacro SetPicture"

; Moves a control, in 96 DPI units. Uses $5 to $9.
!macro Place hwnd x y w h
  ${Px} ${x}
  StrCpy $5 $9
  ${Px} ${y}
  StrCpy $6 $9
  ${Px} ${w}
  StrCpy $7 $9
  ${Px} ${h}
  System::Call 'user32::MoveWindow(p ${hwnd}, i $5, i $6, i $7, i $9, i 1)'
!macroend
!define Place "!insertmacro Place"

; A control of the given class on a page that nsDialogs did not create.
!macro Create out class style parent text x y w h
  System::Call 'user32::CreateWindowExW(i 0, w "${class}", w "${text}", i ${style}, i 0, i 0, i 0, i 0, p ${parent}, p 0, p 0, p 0) p .s'
  Pop ${out}
  ${Place} ${out} ${x} ${y} ${w} ${h}
  SendMessage ${out} ${WM_SETFONT} $Font 1
!macroend
!define Create "!insertmacro Create"

; Packs one picture at every scale, and unpacks the one for this screen.
!macro ArtFiles name
  ${If} $ArtScale = 100
    File "/oname=$PLUGINSDIR\${name}-100.bmp" "${TAURIDIR}\installer\art\${name}-100.bmp"
  ${ElseIf} $ArtScale = 125
    File "/oname=$PLUGINSDIR\${name}-125.bmp" "${TAURIDIR}\installer\art\${name}-125.bmp"
  ${ElseIf} $ArtScale = 150
    File "/oname=$PLUGINSDIR\${name}-150.bmp" "${TAURIDIR}\installer\art\${name}-150.bmp"
  ${ElseIf} $ArtScale = 175
    File "/oname=$PLUGINSDIR\${name}-175.bmp" "${TAURIDIR}\installer\art\${name}-175.bmp"
  ${Else}
    File "/oname=$PLUGINSDIR\${name}-200.bmp" "${TAURIDIR}\installer\art\${name}-200.bmp"
  ${EndIf}
!macroend

; Everything is centered from what it really measures on this screen: fonts and
; display scaling change both, so no width is written down for text, and a
; picture is placed by the size it loaded at.

; Push a control, pop the width of its text in pixels.
Function TextWidth
  Exch $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  System::Call 'user32::GetWindowTextW(p r0, w .r1, i ${NSIS_MAX_STRLEN})'
  StrLen $5 $1
  System::Call 'user32::GetDC(p r0) p .r2'
  System::Call 'gdi32::SelectObject(p r2, p $Font) p .r3'
  System::Call '*(i 0, i 0) p .r4'
  System::Call 'gdi32::GetTextExtentPoint32W(p r2, w r1, i r5, p r4)'
  System::Call '*$4(i .r1)'
  System::Free $4
  System::Call 'gdi32::SelectObject(p r2, p r3)'
  System::Call 'user32::ReleaseDC(p r0, p r2)'
  StrCpy $0 $1
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Push a control, pop its width in pixels.
Function ControlWidth
  Exch $0
  Push $1
  Push $2
  Push $3
  Push $4
  System::Call '*(i 0, i 0, i 0, i 0) p .r1'
  System::Call 'user32::GetWindowRect(p r0, p r1)'
  System::Call '*$1(i .r2, i, i .r3)'
  System::Free $1
  IntOp $0 $3 - $2
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Moves a control to x (pixels) and y (96 DPI) without resizing it. Uses $9.
!macro MoveTo hwnd x y
  ${Px} ${y}
  System::Call 'user32::SetWindowPos(p ${hwnd}, p 0, i ${x}, i $9, i 0, i 0, i 5)'
!macroend
!define MoveTo "!insertmacro MoveTo"

; Centers a picture that has been set, at height y. Uses $7 to $9.
!macro Center hwnd y
  Push ${hwnd}
  Call ControlWidth
  Pop $7
  ${Px} ${WINDOW_WIDTH}
  IntOp $8 $9 - $7
  IntOp $8 $8 / 2
  ${MoveTo} ${hwnd} $8 ${y}
!macroend
!define Center "!insertmacro Center"

!define MUI_CUSTOMFUNCTION_GUIINIT DarkWindow

Function DarkWindow
  InitPluginsDir
  System::Call 'user32::GetDpiForWindow(p $HWNDPARENT) i .s'
  Pop $Dpi
  ${If} $Dpi = 0
  ${OrIf} $Dpi == "error"
    StrCpy $Dpi 96
  ${EndIf}

  ; The nearest scale there are pictures for.
  ${If} $Dpi < 108
    StrCpy $ArtScale 100
  ${ElseIf} $Dpi < 132
    StrCpy $ArtScale 125
  ${ElseIf} $Dpi < 156
    StrCpy $ArtScale 150
  ${ElseIf} $Dpi < 180
    StrCpy $ArtScale 175
  ${Else}
    StrCpy $ArtScale 200
  ${EndIf}
  !insertmacro ArtFiles hero
  !insertmacro ArtFiles install
  !insertmacro ArtFiles update
  !insertmacro ArtFiles reinstall
  !insertmacro ArtFiles open
  !insertmacro ArtFiles switch-on
  !insertmacro ArtFiles switch-off

  CreateFont $Font "Segoe UI" 9 400

  ; A black title bar. Windows 10 knows only the first of these.
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 20, *i 1, i 4)'
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 34, *i ${BGR_BORDER}, i 4)'
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 35, *i ${BGR_BG}, i 4)'
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 36, *i ${BGR_TITLE_TEXT}, i 4)'

  ; Size the window for one page and center it.
  ${Px} ${WINDOW_WIDTH}
  StrCpy $0 $9
  ${Px} ${WINDOW_HEIGHT}
  StrCpy $1 $9
  System::Call '*(i 0, i 0, i r0, i r1) p .r2'
  System::Call 'user32::GetWindowLongW(p $HWNDPARENT, i -16) i .r3'
  System::Call 'user32::AdjustWindowRectEx(p r2, i r3, i 0, i 0)'
  System::Call '*$2(i .r4, i .r5, i .r6, i .r7)'
  System::Free $2
  IntOp $6 $6 - $4
  IntOp $7 $7 - $5
  System::Call 'user32::GetSystemMetrics(i 0) i .r4'
  System::Call 'user32::GetSystemMetrics(i 1) i .r5'
  IntOp $4 $4 - $6
  IntOp $4 $4 / 2
  IntOp $5 $5 - $7
  IntOp $5 $5 / 2
  System::Call 'user32::SetWindowPos(p $HWNDPARENT, p 0, i r4, i r5, i r6, i r7, i 4)'

  SetCtlColors $HWNDPARENT ${COLOR_TEXT} ${COLOR_BG}
  ; Every page is drawn into this rectangle: make it the whole window.
  GetDlgItem $2 $HWNDPARENT 1018
  System::Call 'user32::MoveWindow(p r2, i 0, i 0, i r0, i r1, i 0)'
  Call HideFrame
FunctionEnd


; The wizard's own buttons, lines and headings, which NSIS brings back on each
; page. Back, Next and Cancel stay working, so Enter and Esc still do.
Function HideFrame
  Push $0
  Push $1
  ${ForEach} $1 1 3 + 1
    GetDlgItem $0 $HWNDPARENT $1
    ShowWindow $0 ${SW_HIDE}
  ${Next}
  ${ForEach} $1 1028 1046 + 1
    ${If} $1 <> 1044
      GetDlgItem $0 $HWNDPARENT $1
      ShowWindow $0 ${SW_HIDE}
    ${EndIf}
  ${Next}
  GetDlgItem $0 $HWNDPARENT 1256
  ShowWindow $0 ${SW_HIDE}
  Pop $1
  Pop $0
FunctionEnd

!macro Text out y h color text
  ${NSD_CreateLabel} 0 0 1 1 "${text}"
  Pop ${out}
  ${NSD_AddStyle} ${out} ${SS_CENTER}
  ${Place} ${out} 20 ${y} 460 ${h}
  SendMessage ${out} ${WM_SETFONT} $Font 1
  SetCtlColors ${out} ${color} ${COLOR_BG}
!macroend

; A link just as wide as its words, its width in pixels left in $7.
!macro Link out text onclick
  ${NSD_CreateLink} 0 0 1 1 "${text}"
  Pop ${out}
  SendMessage ${out} ${WM_SETFONT} $Font 1
  SetCtlColors ${out} ${COLOR_LINK} ${COLOR_BG}
  Push ${out}
  Call TextWidth
  Pop $7
  ${Px} 4
  IntOp $7 $7 + $9
  ${Px} 18
  System::Call 'user32::MoveWindow(p ${out}, i 0, i 0, i $7, i $9, i 1)'
  ${NSD_OnClick} ${out} ${onclick}
!macroend

; A picture that can be clicked.
!macro Picture out name y
  ${NSD_CreateBitmap} 0 0 1 1 "${name}"
  Pop ${out}
  ${NSD_AddStyle} ${out} ${SS_NOTIFY}
  ${SetPicture} ${out} ${name}
  ${Center} ${out} ${y}
!macroend

!macro PageStart
  Call HideFrame
  nsDialogs::Create 1018
  Pop $Dialog
  SetCtlColors $Dialog ${COLOR_TEXT} ${COLOR_BG}
  !insertmacro Picture $0 hero 34
!macroend

Page custom PageWelcome

Function PageWelcome
  ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
  !insertmacro PageStart

  ; What is here already decides what the button says. Installing over a copy
  ; keeps its folder and its data, as an in-app update does.
  StrCpy $1 "install"
  StrCpy $2 "Version ${VERSION}"
  ReadRegStr $0 SHCTX "${UNINSTKEY}" "DisplayVersion"
  ${If} $0 != ""
    StrCpy $Installed 1
    nsis_tauri_utils::SemverCompare "${VERSION}" $0
    Pop $3
    ${If} $3 = 1
      StrCpy $1 "update"
      StrCpy $2 "Update from $0 to ${VERSION}"
    ${ElseIf} $3 = 0
      StrCpy $1 "reinstall"
      StrCpy $2 "Version ${VERSION} is already installed"
    ${Else}
      StrCpy $1 "install"
      StrCpy $2 "A newer version ($0) is installed. This installs ${VERSION} over it."
    ${EndIf}
  ${EndIf}
  !insertmacro Text $StatusLabel 182 18 ${COLOR_DIM} "$2"

  ${NSD_CreateBitmap} 0 0 1 1 "$1"
  Pop $3
  ${NSD_AddStyle} $3 ${SS_NOTIFY}
  ${NSD_SetImage} $3 "$PLUGINSDIR\$1-$ArtScale.bmp" $8
  ${Center} $3 238
  ${NSD_OnClick} $3 OnNext

  ; Where it goes, and the way to change it. A copy already here keeps its
  ; folder, so neither is shown for one.
  ${If} $0 == ""
    ; SS_PATHELLIPSIS keeps a long folder on one line, SS_NOPREFIX shows any "&".
    !insertmacro Text $FolderLabel 296 18 ${COLOR_DIM} ""
    ${NSD_AddStyle} $FolderLabel 0x8080
    Call ShowFolder
    !insertmacro Link $3 "Change folder" OnChangeFolder
    ${Px} ${WINDOW_WIDTH}
    IntOp $8 $9 - $7
    IntOp $8 $8 / 2
    ${MoveTo} $3 $8 318
  ${EndIf}

  ; In the bottom right corner.
  !insertmacro Link $GitHubLink "GitHub" OnGitHub
  ${Px} 484
  IntOp $8 $9 - $7
  ${MoveTo} $GitHubLink $8 332
  nsDialogs::Show
FunctionEnd

; The usual folder by its short name, any other one in full.
Function ShowFolder
  ${If} $INSTDIR == "$LOCALAPPDATA\${PRODUCTNAME}"
    ${NSD_SetText} $FolderLabel "Installs to AppData\Local\${PRODUCTNAME}"
  ${Else}
    ${NSD_SetText} $FolderLabel "Installs to $INSTDIR"
  ${EndIf}
FunctionEnd

Function OnNext
  Pop $0
  SendMessage $HWNDPARENT 0x408 1 0
FunctionEnd

Function OnGitHub
  Pop $0
  ExecShell "open" "${GITHUB_URL}"
FunctionEnd

Function OnChangeFolder
  Pop $0
  nsDialogs::SelectFolderDialog "Choose where to install ${PRODUCTNAME}" "$INSTDIR"
  Pop $0
  ${If} $0 == error
    Return
  ${EndIf}
  ; As the standard folder page does: Murmur gets a folder of its own.
  ${GetFileName} "$0" $1
  ${If} $1 != "${PRODUCTNAME}"
    StrCpy $2 $0 1 -1
    ${If} $2 == "\"
      StrCpy $0 "$0${PRODUCTNAME}"
    ${Else}
      StrCpy $0 "$0\${PRODUCTNAME}"
    ${EndIf}
  ${EndIf}

  ; This installer never asks for admin rights, so check it can write there.
  StrCpy $3 0
  ${IfNot} ${FileExists} "$0\*.*"
    StrCpy $3 1
  ${EndIf}
  ClearErrors
  CreateDirectory "$0"
  FileOpen $1 "$0\murmur-setup.tmp" w
  ${If} ${Errors}
    MessageBox MB_ICONEXCLAMATION "${PRODUCTNAME} can't be installed in $0. Choose a folder you can write to."
    Return
  ${EndIf}
  FileClose $1
  Delete "$0\murmur-setup.tmp"
  ${If} $3 = 1
    RMDir "$0"
  ${EndIf}
  StrCpy $INSTDIR $0
  Call ShowFolder
FunctionEnd

; The progress page is NSIS's own, rearranged.
Function ProgressShow
  Call HideFrame
  FindWindow $0 "#32770" "" $HWNDPARENT
  SetCtlColors $0 ${COLOR_TEXT} ${COLOR_BG}
  ; NSIS places its own page without sizing it.
  ${Place} $0 0 0 ${WINDOW_WIDTH} ${WINDOW_HEIGHT}

  ${Create} $1 "STATIC" 0x5000000E $0 "" 140 34 220 142
  ${SetPicture} $1 hero
  ${Center} $1 34

  ; The file name being copied, and the button that lists them all.
  GetDlgItem $1 $0 1006
  ShowWindow $1 ${SW_HIDE}
  GetDlgItem $1 $0 1027
  ShowWindow $1 ${SW_HIDE}
  GetDlgItem $1 $0 1016
  ShowWindow $1 ${SW_HIDE}

  ; A thin flat bar: the themed one takes no colors of its own.
  GetDlgItem $1 $0 1004
  System::Call 'uxtheme::SetWindowTheme(p r1, w " ", w " ")'
  System::Call 'user32::SetWindowLongW(p r1, i -20, i 0)'
  System::Call 'user32::GetWindowLongW(p r1, i -16) i .r2'
  IntOp $2 $2 & 0xFF7FFFFF
  System::Call 'user32::SetWindowLongW(p r1, i -16, i r2)'
  SendMessage $1 0x2001 0 ${BGR_TRACK}
  SendMessage $1 0x0409 0 ${BGR_FILL}
  ${Place} $1 100 254 300 4

  ${Create} $StatusLabel "STATIC" 0x50000001 $0 "Installing…" 20 270 460 18
  SetCtlColors $StatusLabel ${COLOR_DIM} ${COLOR_BG}
FunctionEnd

; NSIS runs this when the copying ends, however it ended. A failed install
; stays on this page, so say so, and let the list of what was done be read.
Function ProgressLeave
  ${IfNot} ${Abort}
    Return
  ${EndIf}
  FindWindow $0 "#32770" "" $HWNDPARENT
  ${NSD_SetText} $StatusLabel "Setup didn't finish. Close this window and try again."
  GetDlgItem $1 $0 1004
  ShowWindow $1 ${SW_HIDE}
  GetDlgItem $1 $0 1016
  SetCtlColors $1 ${COLOR_DIM} ${COLOR_BG}
  SendMessage $1 0x1001 0 ${BGR_BG}
  SendMessage $1 0x1026 0 ${BGR_BG}
  SendMessage $1 0x1024 0 ${BGR_TITLE_TEXT}
  ${Place} $1 20 296 460 50
  ShowWindow $1 ${SW_SHOW}
FunctionEnd

Function PageDone
  ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
  !insertmacro PageStart
  !insertmacro Text $StatusLabel 182 18 ${COLOR_DIM} "Installed"

  !insertmacro Picture $0 open 238
  ${NSD_OnClick} $0 OnOpen

  ; On for a new install, like the standard installer's box. Over an old copy
  ; it shows what is there, so a shortcut someone deleted stays deleted. A
  ; change is made at once, so closing the window keeps what the switch shows.
  ${If} $NoShortcutMode <> 1
    StrCpy $ShortcutOn 1
    ${If} $Installed == 1
      ${IfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
        StrCpy $ShortcutOn 0
      ${EndIf}
    ${EndIf}
    StrCpy $1 "switch-off"
    ${If} $ShortcutOn = 1
      Call CreateOrUpdateDesktopShortcut
      StrCpy $1 "switch-on"
    ${EndIf}
    ${NSD_CreateBitmap} 0 0 1 1 ""
    Pop $ShortcutSwitch
    ${NSD_AddStyle} $ShortcutSwitch ${SS_NOTIFY}
    ${NSD_SetImage} $ShortcutSwitch "$PLUGINSDIR\$1-$ArtScale.bmp" $8
    ${NSD_OnClick} $ShortcutSwitch OnShortcut
    ${NSD_CreateLabel} 0 0 1 1 "Desktop shortcut"
    Pop $0
    ${NSD_AddStyle} $0 ${SS_NOTIFY}
    SendMessage $0 ${WM_SETFONT} $Font 1
    SetCtlColors $0 ${COLOR_DIM} ${COLOR_BG}
    ; The switch and its words are centered as one.
    Push $ShortcutSwitch
    Call ControlWidth
    Pop $2
    Push $0
    Call TextWidth
    Pop $3
    ${Px} 2
    IntOp $3 $3 + $9
    ${Px} 10
    StrCpy $4 $9
    ${Px} 18
    System::Call 'user32::MoveWindow(p r0, i 0, i 0, i r3, i $9, i 1)'
    ${Px} ${WINDOW_WIDTH}
    IntOp $5 $9 - $2
    IntOp $5 $5 - $4
    IntOp $5 $5 - $3
    IntOp $5 $5 / 2
    ${MoveTo} $ShortcutSwitch $5 309
    IntOp $5 $5 + $2
    IntOp $5 $5 + $4
    ${MoveTo} $0 $5 309
    ${NSD_OnClick} $0 OnShortcut
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function OnShortcut
  Pop $0
  ${If} $ShortcutOn = 1
    StrCpy $ShortcutOn 0
    !insertmacro IsShortcutTarget "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $1
    ${If} $1 = 1
      Delete "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}
    ${SetPicture} $ShortcutSwitch switch-off
  ${Else}
    StrCpy $ShortcutOn 1
    Call CreateOrUpdateDesktopShortcut
    ${SetPicture} $ShortcutSwitch switch-on
  ${EndIf}
FunctionEnd

Function OnOpen
  Pop $0
  Call RunMainBinary
  SendMessage $HWNDPARENT 0x408 1 0
FunctionEnd
