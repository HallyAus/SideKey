# Local action packs

Open **Action packs**, choose a preset or import a local JSON pack, then check the destination profile. The library suggests an existing matching profile where available. **Choose profile** can identify an application by its local executable path without opening it. The app-specific packs apply only to matching executables. The general packs can also target the **All apps** profile.

Review the five mouse controls. Click a row to exclude or include an assignment. **Add to draft** shows a confirmation with the destination and proposed changes. Accepting returns an unsaved copy to the SideKey editor. **Save** in the main window applies it. Closing the library without accepting leaves profiles unchanged.

**Export checked** writes the selected shortcuts to a new JSON file. To export supported assignments from the profile you started with, select **Current mouse setup**. Only recognised commands are included. The export omits executable paths, personal labels, Smart Action steps and text, arbitrary shortcuts, key mappings, startup and device settings. It is a partial preset for sharing, separate from a profile backup.

## Codex and ChatGPT

The first five of the 18 included packs cover launching an assistant and using the [default Windows controls in the ChatGPT desktop app](https://learn.chatgpt.com/docs/app/commands).

| Mouse input | Codex + ChatGPT | Codex controls | ChatGPT controls |
| --- | --- | --- | --- |
| Back | Open Codex | Switch to Codex (Alt + 3) | New chat (Ctrl + N) |
| Forward | Open ChatGPT | Side chat (Ctrl + Alt + S) | Find in chat (Ctrl + F) |
| Middle click | Keep current | Command menu (Ctrl + Shift + P) | Toggle sidebar (Ctrl + B) |
| Wheel left | Keep current | Previous chat (Ctrl + Shift + Tab) | Previous chat (Ctrl + Shift + Tab) |
| Wheel right | Keep current | Next chat (Ctrl + Tab) | Next chat (Ctrl + Tab) |

For launch buttons across apps, choose **Codex + ChatGPT** and check that the destination is **All apps**. Uncheck either button to keep its current assignment. Once saved, the buttons request a new Codex thread or the ChatGPT home page through the installed OpenAI desktop package. If that fails, SideKey opens the corresponding official website. These two fixed actions carry no prompt, clipboard contents or project path.

**Codex controls** and **ChatGPT controls** share a single desktop profile. SideKey suggests an existing profile or offers to create one from the installed desktop app. If necessary, select **Choose profile** and locate `ChatGPT.exe`. Older `app\Codex.exe` installations are eligible only when the registered package identifies that exact desktop executable. The Codex command-line tool is excluded.

To combine controls, add one pack to the draft, then open **Action packs** again and select only the rows you want to replace. Review the combined draft before saving. A side chat requires Codex mode. Custom shortcuts, the active view and the installed app version can change how a command works.

## Additional packs in 3.0

All presets are optional. Review the target executable before applying a draft. Application versions, shortcut preferences, keyboard layout and the active tool can affect the result.

| Pack | Back | Forward | Middle | Tilt left | Tilt right |
| --- | --- | --- | --- | --- | --- |
| [Codex workspace](https://learn.chatgpt.com/docs/reference/commands) | Review changes | Toggle bottom panel | Copy working folder path | Previous chat | Next chat |
| [ChatGPT workspace](https://learn.chatgpt.com/docs/app/commands) | Temporary chat | Keyboard shortcuts | Settings | Smaller text | Larger text |
| [Bambu Studio views](https://github.com/bambulab/BambuStudio/blob/master/src/slic3r/GUI/KBShortcutsDialog.cpp) | Front | Rear | Isometric | Left | Right |
| [Fusion 360 workspace](https://help.autodesk.com/view/fusion360/ENU/?contextId=GS-KEYBOARD-SHORTCUTS) | Browser | Next document | Keep current | ViewCube | Navigation bar |
| [Photoshop canvas](https://helpx.adobe.com/photoshop/using/default-keyboard-shortcuts.html) | Undo | Redo | Fit to screen | Zoom out | Zoom in |

The workspace packs share the ChatGPT desktop profile. Using the Codex folder command asks the app to copy a path to your clipboard. SideKey does not read it. In Bambu Studio uncheck Middle to preserve the existing camera drag. The Fusion pack leaves Middle untouched.

## Local JSON format

Each file contains one version identifier, one app category and exactly five optional commands in this order.

1. Back button
2. Forward button
3. Middle click
4. Horizontal wheel left
5. Horizontal wheel right

A null entry keeps the existing assignment. For example, this pack changes the middle button and both horizontal wheel directions in a Chrome profile.

```json
{
  "schema": "sidekey.actions.v1",
  "app": "chrome",
  "mouse": [null, null, "new-tab", "prev-tab", "next-tab"]
}
```

Export any built-in preset to see its exact command identifiers. A pack may use the selected app’s built-in commands and the general-purpose command set. The `chat-desktop` category enables the desktop controls. The general commands `open-codex` and `open-chatgpt` are the only two commands that can launch an app or website. Packs cannot specify a program, URL or launch arguments. The decoder rejects unknown or repeated fields, unsupported commands, incompatible scopes, empty assignments, unsupported versions and files over 8 KiB. Import reads a regular local file and stages it for review. There is no extension runtime, package download, code loading, sign-in or automatic activation.

## Compatibility

These are SideKey shortcut templates. They carry no Logitech or application-vendor endorsement. They use the app’s default Windows keyboard shortcuts. Custom keymaps and the current application mode can affect behavior.

Logitech documents C# plug-ins packaged as `.lplug4` and device profiles packaged as `.lp5`. Its [plug-in architecture](https://logitech.github.io/actions-sdk-docs/plugin-basics/) routes execution through Logi Plugin Service, included with Options+ and Loupedeck. Its [profile documentation](https://logitech.github.io/actions-sdk-docs/csharp/plugin-features/default-application-profiles/) identifies the device-specific Actions Ring profile. The documented [SDK](https://logitech.github.io/actions-sdk-docs/) does not provide a standalone Rust plug-in host. SideKey does not install or interpret those vendor packages.

The default shortcuts were checked against the documentation for [Windows](https://support.microsoft.com/en-us/accessibility/windows/keyboard-shortcuts-in-windows), [Chrome](https://support.google.com/chrome/answer/157179?hl=en), [Edge](https://support.microsoft.com/en-gb/edge/keyboard-shortcuts-in-microsoft-edge), [Teams desktop](https://support.microsoft.com/en-us/accessibility/teams/keyboard-shortcuts-for-microsoft-teams), [Word](https://support.microsoft.com/en-us/accessibility/word/keyboard-shortcuts-in-word), [Excel](https://support.microsoft.com/en-us/accessibility/excel/keyboard-shortcuts-in-excel), [PowerPoint](https://support.microsoft.com/en-gb/accessibility/powerpoint/use-keyboard-shortcuts-to-deliver-powerpoint-presentations) and [VS Code](https://code.visualstudio.com/shortcuts/keyboard-shortcuts-windows.pdf). Tests use synthetic profiles and a hidden window. They do not launch those programs or exercise real input devices.
