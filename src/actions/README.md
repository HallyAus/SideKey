# Actions Ring and Smart Actions

The editor works on a draft. **Done** returns the changes to SideKey. Save the profile in the main window to apply them. **Cancel** closes the editor without applying the draft.

To set up an Actions Ring, choose one of the eight segments in the preview, then choose a command, custom shortcut, named Smart Action or Spotlight tool. Assign **Actions Ring** to an available button or key. The floating ring opens at the pointer and stays inside the monitor's work area. Click the centre to dismiss it, or click a segment to run that action.

Each of the six Smart Actions holds a name and up to eight steps. Choose an action for each step and set the wait **before** it. Use **Move up** or **Move down** to reorder. Empty steps are skipped. Each wait can be up to five seconds and the total configured wait can be up to fifteen seconds. The scheduler leaves at least 80 ms between steps.

**Insert text** accepts one line of up to 256 UTF-16 units. It uses Unicode keyboard input and leaves the clipboard alone. The text is readable in local settings, backups and exports. Never enter passwords or secrets. Standard Windows password edit fields are checked, but websites and custom controls can represent their own fields.

A change of target window or focused control stops the routine. This includes shortcuts that open a dialog or move to a different window. A modifier or Escape held at a timer check also stops it. Triggering another ring or routine while one is running cancels the previous one. Escape and clicks outside the ring can still reach the foreground application because the ring does not take keyboard focus.

## Integration

Call `configure`, `trigger` and `cancel` on the thread that owns the main SideKey window. Pass the foreground window captured at the triggering input to `trigger`. Cancel on pause, configuration changes and exit. Validate `Actions::compatible` for every keyboard profile to prevent media output from activating another mapped key.

The tests use synthetic settings, a hidden editor and generated input structures. They do not send shortcuts, type text or activate a live ring or Spotlight. The hidden editor test renders its two views under `target/verification`.
