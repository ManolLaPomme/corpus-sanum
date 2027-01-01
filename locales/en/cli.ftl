## Command line program.
cli-bad-json = The JSON given is not a valid object.
cli-bad-field = “{ $text }”: write name=value.
cli-error = Error: { $detail }
cli-refused = Refused: { $detail }
cli-warning = Warning: { $detail } (key: { $key })
cli-confirm-hint = Nothing changed. Run again with --yes to accept, or --confirm <key>.
cli-notice = Good to know: { $detail }
cli-warning-plain = Warning: { $detail }
cli-done = Done: { $action }.
cli-created = Data created in { $path }.
cli-action-line = { $id } — { $label }: { $help }
cli-setting-line = { $id } — { $label }: { $value } { $unit } ({ $layer })
cli-layer-shipped = shipped value
cli-layer-tuned = tuned value
cli-layer-person = your value
cli-value-yes = yes
cli-value-no = no
cli-settings-version = Settings version: { $value }
cli-conflicts = { $count ->
       [0] No pending choice.
       [one] One pending choice.
       *[other] { $count } pending choices.
    }
cli-sync-written = Changes written to { $path }.
cli-bad-sync-file = This is not an exchange file.
cli-sync-ok = Changes received.
cli-sync-resend = This file is old: ask the other device for a new one.
cli-sync-sender-obsolete = This file dates from before “Delete everything”: nothing was taken. The other device will erase itself when it gets a file from here.
cli-sync-wiped = Everything was deleted here too, as on the other device.
cli-sync-sender-must-rejoin = The other device was removed: it must start again from a copy (invite).
cli-sync-removed = This device was removed from your devices: nothing was taken. Start it again from a copy (invite, from another device).
cli-audit-found = Found in { $path }
cli-audit-count = { $count ->
       [0] Text not found in the files.
       [one] Text found in one file.
       *[other] Text found in { $count } files.
    }
cli-help-about = The app without a screen: everything it can do.
cli-help-init = Create a person in the folder.
cli-help-actions = List the actions.
cli-help-describe = Describe the actions (JSON): fields, limits, labels.
cli-help-do = Run an action: corpus do goal.add title=Trail deadline=2027-06-12
cli-help-show = Show the data (all, one kind, or one record).
cli-help-settings = Show the settings and where each value comes from.
cli-help-conflicts = Show pending choices.
cli-help-export = Export everything to a readable JSON file.
cli-help-import = Import an export (into empty data).
cli-help-backup = Put today's copy in a folder.
cli-help-wipe = Delete everything.
cli-help-erase = Erase something for good.
cli-help-invite = Pair a new device: create its folder from this one.
cli-help-sync-out = Write what another device lacks to a file.
cli-help-sync-in = Read a file written by another device.
cli-help-forget-backup = Stop using a backup folder (what it holds stays there).
cli-help-audit = Look for a text in every file of the folder, raw and decoded.
cli-help-languages = Available languages.
cli-help-arg-store = Folder holding one person's data on this device.
cli-help-arg-today = Today's date (YYYY-MM-DD); otherwise the system date (UTC).
cli-help-arg-time = Time (HH:MM).
cli-help-arg-lang = Language of the messages (a language folder name, or qps-ploc).
cli-help-arg-locales = Folder of the language folders.
cli-help-arg-author = Who acts: person, ai_approved, connector, migration, app.
