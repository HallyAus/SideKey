# SideKey

SideKey is a native Windows app for the **MX Master 3S** and **MX Keys S** on a single **Logi Bolt** receiver. Remap buttons, customise thumb gestures, create shortcuts for different apps and check both batteries from the tray. The interface and HID++ controller run in one Rust executable.

![SideKey showing the two supported devices with example battery levels](docs/sidekey.png)

This independent project is distributed under the [MIT licence](LICENSE). It has no affiliation with Logitech. Product names identify the supported devices. The illustrations in this repository are original vector drawings.

## Build and run

Use 64-bit Windows, Rust with rustup, the MSVC C++ build tools and a Windows SDK with `rc.exe`. The toolchain is pinned in `rust-toolchain.toml`. Run the following in PowerShell.

```powershell
git clone https://github.com/HallyAus/SideKey.git
Set-Location SideKey
cargo build --release --locked -j1
.\target\release\SideKey.exe
```

To keep using it, put the executable in a permanent folder before enabling sign-in. The app uses your existing SideKey settings if it finds them. If SideKey is already running, exit it from the tray before switching builds.

## Before using the hardware controls

* Start with one binding. Wake both devices and exit conflicting input managers before activating hardware buttons. Keep the physical Easy-Switch buttons available when changing channels.
* The two supported models use a shared Bolt receiver. Direct Bluetooth device management, firmware installation and Bolt pairing are outside SideKey. See [device tools](#action-packs-and-device-tools).
* SideKey stores profiles locally. No account, background service or embedded browser is required. Sending clipboard text, files or profiles through OneDrive is optional and requires confirmation. Hardware links can open your browser or Windows Settings. Keep exported profiles private.

## Getting started

1. Open **SideKey** and select the mouse or keyboard image. If only the Bolt receiver is shown, wake the device and select **Refresh**.
2. Select a button label or key. Use the action search or choose **Custom shortcut**. **Add application** creates a profile tied to the full executable path. Profiles can change the five standard mouse inputs, Windows keyboard shortcuts and gesture actions. Hardware button assignments and named routines are shared. Each app can have its own ring, press actions and vertical scroll settings.
3. **Save changes** activates your draft. **Discard edits** returns to the saved configuration. Each direct hardware adjustment and Windows pointer change has its own confirmation. Saving a profile never applies its saved Options+ DPI or switches a paired channel.
4. Closing the window keeps enabled shortcuts, notifications, an armed edge switch or an active pointer effect in the tray. Right-click the tray icon to pause, resume or quit. Start at sign-in is optional. It only runs a saved active configuration.

## Changes in 3.0.1

* **Quieter background checks.** SideKey checks for competing input managers before hardware actions and every two seconds while the listener runs. On supported Windows 11 systems it uses the [compact process list](https://learn.microsoft.com/windows/win32/api/winternl/nf-winternl-ntquerysysteminformation). If the list is unavailable or incomplete it uses the original Windows Tool Help check. Neither path stores process names.
* **Reliable editing.** Pressing Ctrl+S again leaves the previous backup intact. Undo includes accepted synced profiles. Changing only **Start with Windows** leaves the device listeners running.
* **Mouse and keyboard.** An unrelated click or a change of focused control cancels a pending tap. Rapid repeats keep their completed clicks. Fine scrolling carries fractional movement through direction changes. Mouse shortcuts for the microphone now use the same optional status indicator as keyboard shortcuts.
* **Shortcut review.** Studio checks the ring used by each app and warns when a ring slot or a Smart Action uses the precision shortcut. Choose **View details** for the full explanation. The guide shows your custom keys, including F keys and Shift combinations.
* **Device readings.** A sleeping device no longer hides a valid result that arrived for its partner. Each device can request a fresh reading after reconnecting. A busy receiver keeps previous readings marked **Last** and hides the tray percentage until the next live reading.

## SideKey 3.0

The new home screen separates the profile being edited from the one currently active. Open **Studio** for mouse behaviour, shortcut review, alerts and process statistics. Existing profiles keep their assignments on upgrade.

![Studio in a demonstration profile](docs/studio.png)

### Mouse controls

* In **Press & scroll**, choose a single press, double press or hold on Back, Forward or Middle click. A double press waits up to 300 ms for the second tap. A hold takes 500 ms. Unconfigured buttons keep their original behaviour. Assigning a second action to Middle click takes over its native drag, so leave double and hold off for CAD controls that need it.
* Choose **Shortcut guide** as a hold action. Hold the button to see the current app's mapped controls, then release to hide the guide. **Studio > Preview** shows a draft for four seconds without changing your buttons.
* Choose from six vertical scroll speeds between 50% and 300% or reverse scrolling for one app. Windows pointer and wheel settings remain separate.
* Choose an app profile and **Edit ring** to customise its eight slots. Other apps keep following **All apps**. Use **Use global ring** to remove an override. Smart Action routines stay shared.

![Press options and vertical scrolling](docs/presses.png)

### Alerts and battery

On **Notifications**, preview each lock key and pick one of nine positions, size, opacity, duration and animation. Motion respects Windows animation settings. **Presentation mode** hides alerts without stopping shortcuts. Operational warnings remain available. The optional **Battery in tray** icon shows the lowest available live reading. Hover for individual readings and the time of the last check. Appearance and tray preferences stay on this PC.

![Notification controls using a sample profile](docs/notifications.png)

### Editing and diagnostics

* Studio checks the draft for shortcut conflicts. Windows can still refuse a registration when saving. **Undo** or **Ctrl + Z** outside the picker steps back through recent edits. History is limited to 16 changes or 512 KiB of saved drafts, whichever comes first. Saving changes or discarding the draft clears the history.
* **Restore previous save** loads the local settings backup into the editor for review, preserving your current Windows startup choice. Review any routine text before saving. It cannot reverse hardware, pointer or channel changes.
* Studio samples private resident RAM, total working set and CPU while the page is visible. CPU uses one logical processor as 100%. The displayed 5 MB line is an idle target. Sample an active tray session separately to measure idle use. One MB is 1,000,000 bytes. The network card uses the same Windows history as **Battery & privacy**. No traffic record means usage is unknown.
* There are 18 local action packs, including Bambu Studio, Fusion, Photoshop and two additional Codex and ChatGPT workspaces. [See the full controls](src/extensions/README.md). New packs and mappings are optional.

## Changes in 2.3.0

### Notifications

Open **Settings > Notifications > Customise** or right-click the tray icon and choose **Notifications**. Select Caps Lock, Num Lock, Scroll Lock and low battery independently. Previewing an alert leaves the actual keyboard state unchanged. Save to apply your choices. Editing just these settings keeps active mouse and keyboard mappings running.

![Examples of SideKey lock and status indicators](docs/lock-alerts.png)

* Lock indicators appear briefly on the active display without taking focus. They replace each other when you toggle quickly. With lock alerts enabled, SideKey reads just the three Windows toggle states every 75 ms. Two transitions within a single sampling interval can still be missed. Pausing shortcuts also pauses live alerts. Preview remains available.
* The low battery setting sends one Windows notification at 15% or below. That device needs a reading of at least 20% before the warning can trigger again. Windows notification settings can suppress it.
* Use **Other indicators** for optional profile, DPI, battery check and default microphone status. These are the same preferences shown in **Battery & privacy**.
* To open the app without activating saved shortcuts in that session, start `SideKey.exe --paused`. Select **Resume** when ready. This option does not change your sign-in preference.

### Codex and ChatGPT

Choose **Action packs**, review the destination and checked buttons, then select **Add to draft** and **Save changes**. A draft does not launch an app or change your live buttons.

* **Codex + ChatGPT** offers Codex on Back and ChatGPT on Forward. Uncheck either assignment to keep its current action. You can also choose **Open Codex** and **Open ChatGPT** individually in the regular action picker, including for keyboard shortcuts and gestures.
* **Codex controls** and **ChatGPT controls** are for the combined desktop app. They share the same executable profile. Choose one pack or mix selected rows, including the new workspace options. Applying both in full would replace the first set of assignments. The [action pack guide](src/extensions/README.md) lists the controls.
* The launch actions request a new local Codex thread or ChatGPT home. If the installed OpenAI package lacks the requested route, SideKey uses the corresponding official website in your default browser. Neither action includes a prompt, clipboard contents or project path.
* Check the [desktop app's Windows shortcuts](https://learn.chatgpt.com/docs/app/commands) if you have customised them. Precision hold reserves Ctrl + Alt + P when enabled, which also pins or unpins a chat in the desktop app.

![Reviewing the two optional launch buttons in Action packs](docs/assistant-actions.png)

### Reconnecting

When a device misses a check, SideKey verifies it again before resuming assignments. A fresh battery reading or a recognised button report can bring the next check forward. A press received while the device is offline is never replayed.

## Changes in 2.2.0

* **Reconnect after sleep or USB removal.** SideKey rechecks the receiver on wake and retries unavailable devices at increasing intervals from 2 seconds to a minute. It handles the two devices independently, so a sleeping keyboard can reconnect while the mouse keeps working. Hover over the tray icon to see which device is missing. A competing input manager or uncertain change can still pause shortcuts for review.
* **App gestures.** Choose a profile on the mouse's **Gestures** page. Override just the tap or any of the four directions. Other gestures follow **All apps**. Choose **Use All apps** to remove the overrides for that profile.

### Battery & privacy

Open this page from Home or the tray menu. The three switches start off. Choose **Save changes** to apply them on this PC. These switches and local readings stay out of profile transfers.

![Battery and privacy with simulated discharge curves and an example missing network record](docs/insights.png)

* **Battery history** records percentages and times beside your settings in `battery-history.json`. With history on, SideKey checks every five minutes while active and keeps up to 60 days of readings. Estimates need at least four readings over a day and a drop of at least three percentage points across two or more distinct falls. A rise or a long gap starts a new estimate. Turning history off stops collection. To erase past readings, exit SideKey and delete that file.
* **Precision hold** reserves Ctrl + Alt + P after confirmation. Use an explicit DPI above the mouse minimum. Hold the keys for a slower pointer, then release to restore your speed. SideKey picks the closest supported lower setting to half your current DPI and attempts restoration after 30 seconds at most. It shows both DPI changes on screen. A disconnect or forced shutdown can interrupt restoration. If that happens, check **Mouse settings** before using precision again. The original DPI stays in `pending-dpi.bin` until restoration is verified or you confirm you have checked the mouse. SideKey never applies that file to another mouse automatically.
* **On-screen indicators** show profile changes, confirmed DPI changes, requested battery checks and the default microphone's mute state after its shortcut. Meeting apps may have independent mute controls. SideKey checks the Windows setting without recording audio.
* **Windows network totals** are read on demand when you open or refresh this page. The window covers 30 days through the last complete half hour. Windows can attribute traffic to any executable named `SideKey.exe`. Browser and OneDrive activity has separate attribution. A missing record or an incomplete query cannot establish zero traffic. These counters show byte counts only and SideKey captures no packets.

## Changes in 2.1.4

* Hover over the tray icon to see the shortcut state and the time of the last battery check. Right-click and choose **Check batteries** to request a fresh reading. An unavailable reading means SideKey did not get a level for that device. It never substitutes a previous percentage. The tooltip uses the last check, with no new background timer.
* A battery check in the tray skips DPI, backlight, channel and hardware configuration queries. SideKey requests those readings when you open the relevant page.
* If you select **Resume** during a receiver check, SideKey waits until the check finishes. Choose **Cancel resume** in the tray to keep shortcuts paused. Wait for any hardware change to finish before resuming.
* SideKey preserves complete button reports that arrive as a read times out. When the button listener restarts, SideKey ignores actions and failures still queued by the previous listener.
* Device tools shows when Options+ is unavailable. The other pairing and recovery links remain accessible.

## Move existing assignments

With Options+ still installed, the explicit `--stage-options` argument writes a new draft to %LOCALAPPDATA%\SideKey\options-import.json. It refuses to replace an existing draft. It leaves active assignments and startup preferences unchanged. Use the graphical import for interactive review.

**Settings > Import Options+ mappings** previews the supported actions from the active desktop profile. It skips unsupported mappings and preserves current SideKey assignments. Review the summary, then save if wanted. Device details show saved Options+ references separately from live readings in teal. The desktop profile reader queries a narrow list of fields from the existing local database in read-only mode. It does not import vendor macros, custom text, app-specific profiles or account information.

**Settings > Export** saves the draft to a new JSON file. It contains executable paths and plain text from your routines. Keep it private. **Import** accepts a validated SideKey JSON file and leaves the sign-in preference alone. Only use backups you trust. Review imported routines before saving.

## Buttons and keyboard

* Windows back, forward, middle click and horizontal scroll assignments apply across mice. Left and right click pass through. F1 through F11 and the six media keys use Windows shortcut registration across keyboards. Windows reserves F12. A conflicting shortcut can be refused. App profiles select their keyboard map on foreground changes.
* **Special keys**, the thumb paddle and the top button require Bolt hardware reporting. Exit the Options+ agent before using them. A running competing agent blocks activation. If the MX Master 3S still reports thumb gestures after Options+ exits, SideKey can use that exact self-mapped thumb configuration with **Desktop gestures** without writing to the device. It also accepts the exact self-mapped MX Keys S event reports for dictation, emoji, microphone mute and capture. SideKey never changes reports it borrows. Other pre-existing diversions block activation. For neutral controls SideKey checks capabilities and requests temporary reporting only for the chosen inputs. Pause or quit to release them. If a button stops responding after a disconnect, power cycle the device and check the assignments.
* **Gestures** supports tap, left, right, up and down. Assign Desktop gestures to a compatible button, hold it, move and release. An empty direction uses its built-in desktop action.
* **Actions Ring + Smart Actions** opens the eight-segment ring and six named routines. Each routine can contain up to eight shortcut or plain-text steps with delays. Assign the ring or a routine from the action picker. Keep the target window and input focus steady during playback. Never put secrets into a routine. See [the action editor guide](src/actions/README.md).
* **Spotlight** offers Highlight, Digital laser and Magnify. Select one to start. Press Escape or repeat the same command to stop. The lens draws a transient magnified view without writing images to disk.
* **Notifications** lets you choose individual lock key alerts and the low battery warning. Use **Customise** to preview the on-screen indicator.

## Devices and switching

**Point and scroll** edits Windows pointer and wheel settings for all mice. **Mouse settings** and **Keyboard** show controls advertised by the connected devices. Available choices depend on the firmware and lighting mode. A hardware change rechecks the model and current setting, requests the selected change and reads it back. A failed readback is an uncertain result. Refresh before retrying. Options+ can reapply its own settings.

**Easy-Switch** shows current and paired channels and firmware. A switch requires a verified destination and explicit confirmation. A channel number is not a computer identity. Check which computer each device has paired to that number. The combined switch requests the keyboard first and then the mouse. A partial switch is possible. Use the physical Easy-Switch buttons to return. Pause hardware button assignments before switching.

**Set up edge switch** arms a single move to a chosen paired channel for up to five minutes. Start inside the desktop, hold Ctrl against the selected outer edge for about a second, then release Ctrl there. Cancel with Escape or the tray menu. The switch sends no files or clipboard contents and cannot confirm that another PC received input.

## Share & sync

Open **Share & sync** on each PC using the same SideKey version and personal OneDrive. No network listener or clipboard monitor runs. Windows supplies the personal sync location through OneDriveConsumer. On the first confirmed send, SideKey creates a SideKey folder there. It never selects a business tenant as a fallback.

* **Clipboard** captures the current plain text when you click, up to 1 MiB in UTF-8. Confirm to send it. On receipt, confirm again before replacing the local clipboard.
* **File** shares one selected file up to 128 MiB. Save a received copy under a new name. SideKey never opens it. Treat synced files as untrusted. CSV files are excluded.
* **Profiles** publishes a snapshot of the current draft, including application paths and any routine text. Loading a snapshot replaces your unsaved edits and preserves local start at sign-in. Check application paths, shortcuts and Smart Actions before saving. Different snapshots stay separate. There is no automatic merge.
* **Refresh** can fetch online-only transfers. The initial view skips online-only items. SideKey examines up to 24 recent packages and displays up to 12 complete items, four per page. Windows handles OneDrive sync. A local save cannot confirm arrival on another PC.

Each transfer is a readable .skx package. A SHA-256 checksum detects corruption. It does not authenticate the sender or encrypt content. Keep passwords out of transfers. Anyone with access to this folder can read or change its contents. To retire transfers, remove the corresponding packages in OneDrive. The local tests use an isolated directory and two separate Windows processes.

## Action packs and device tools

**Action packs** includes 18 local shortcut templates and an import and export dialog. A selected template creates a draft mapping. Save and activate it after review. See the [action pack guide](src/extensions/README.md). Vendor Marketplace packages and external plug-in code are unsupported.

**Device tools** reads the firmware identifiers over Bolt. Wake either device and select **Refresh** if needed. Select a firmware card to open its release notes. The offline references checked on 22 December 2026 are [MX Master 3S 22.2.9](https://support.logi.com/hc/en-us/articles/30414245927063-Firmware-Release-Notes-MX-Master-3S) and [MX Keys S 81.2.17](https://support.logi.com/hc/en-us/articles/39066494614423-MX-Keys-S-Firmware-Release-Notes). The former addresses wheel scrolling and the latter prepares the keyboard for Enhanced Easy-Switch. These are published releases. An eligibility check for a particular device requires Options+.

**Open Options+** checks the installed application's Windows signature and publisher before launching it. Use Options+ to pair a Bolt device or apply a vendor firmware update. Use Windows Bluetooth Settings for Bluetooth pairing. SideKey provides the official guides and recovery link. It never starts pairing or flashes a device itself.

## Remaining differences from Options+

This release targets the MX Master 3S and MX Keys S over Bolt. Direct Bluetooth management, Logitech accounts, Marketplace plug-ins, automatic Flow networking and following a physical Easy-Switch press on the other device remain outside its capabilities. Transfer and profile actions are manual and independent of the edge switch. The local routine editor supports shortcuts, text and delays. It does not execute scripts, launch arbitrary applications or expand vendor macro formats.

## Storage and recovery

The per-user settings file is %LOCALAPPDATA%\SideKey\settings.json. A previous version is kept beside it as settings.bak. Close SideKey before restoring a backup. If removing the app, clear Start at sign-in and save first, then exit via the tray. The installed program and its shortcut are independent of Options+. Keep your settings folder if you wish to reinstall. Changes applied directly to Windows persist until changed again.

## Measure a running copy

Start SideKey, let your devices connect, then close the window to the tray. From the source folder run the optional Rust observer for two minutes.

```powershell
cargo run --release --locked -j1 --example measure -- 120
```

The observer runs separately and exits after the requested time (1 to 1800 seconds). It reports private resident RAM, private committed memory, total working set and CPU as a percentage of one logical processor. It samples about every 50 milliseconds. Brief peaks between samples can be missed. One MB is 1,000,000 bytes.

* Use the same mappings and device state for both builds. **Ready** means that SideKey reported all required hardware listeners online at that check. **Unconfirmed** includes profiles with no hardware assignments, sleeping devices and paused shortcuts. Readiness does not prove physical input delivery.
* A tray observation returns exit code 2 if any private resident sample reaches 5 MB. Window measurements are labelled separately and have no idle budget. A restart or a change in window visibility invalidates the run. Exit code 1 means the observation failed.
* The observer prints to the terminal. It never opens the receiver or reads your settings.

## Development and validation

Run these in the SideKey folder. After the first build, the checks can use Cargo's local dependency cache.

~~~powershell
cargo fmt --all -- --check
cargo clippy --locked --offline --release --all-targets -j1 -- -D warnings
cargo test --locked --offline --release -j1 -- --test-threads=1
cargo test --locked --offline --release -j1 --example measure
cargo build --locked --offline --release -j1
~~~

The build renders the three SVGs in `assets/` with resvg. It does not need an Options+ installation or any external device artwork. The test suite writes view captures to `target/verification/`.

The default suite uses generated input, a hidden Windows editor, real drawing surfaces and mock hardware. For optional read-only views with live device data, local usage totals and a check that Windows exposes the microphone status, set SIDEKEY_LIVE_VIEW to 1 before running the ordinary suite. The release flag `--self-test` exercises native window creation and drawing without installing remaps or changing settings.

Seven tests are intentionally excluded from the ordinary suite. Five perform live read-only queries. One can temporarily change mouse DPI. The other checks temporary mouse or keyboard reporting with the Options+ agent stopped. Run hardware tests individually only on a device you control. Do not run all ignored tests together. Live captures can contain device preferences and should stay private.

Protocol references are listed in the [battery reader](src/battery.rs), [device controls](src/battery/hardware.rs) and [special button listener](src/special.rs). Third-party dependencies retain their own licences.
