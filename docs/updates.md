# updates

The self-update Blackbird and Apex share. Blocking IO behind a reducer, so the app runs the effects off the UI thread.

```rust
let config = updates::UpdateConfig::new("apex", "Apex", "Blakintosh/apex", version, "bin/Apex.exe")
    .with_log_folder(&logs_dir);                       // updates.log
let io = updates::AppUpdateIo::new(config);
let model = updates::AppUpdater::from_config(&io.config, io.blocked_reason());
```

- **Boot, first thing in `main`:** `io.finish_previous_update(updates::platform::take_parent().as_deref())`. It waits
  (15 s) for the version that relaunched this one, then deletes the `.old` files.
- **Daily check:** `updates::check_to_record(last_check, now)` returns the time to save, or `None` when not due. Then
  `model.reduce(UpdateEvent::Check { user_asked })` and run each `UpdateEffect` with `io.run(effect, &mut send)`.
- **Exit:** `model.reduce(UpdateEvent::Exit)`. Install on close swaps; after Install now the effect is `Relaunch`.
- **What's new:** `updates::whats_new_due(running, last_seen)`, then `updates::fetch_notes(&config, version)` (a
  sentence on failure) and `notes.blocks(&config)` (headings, paragraphs, bullets; the notes' own "<App> <version>"
  title is dropped). Open `notes.url` only if `notes.has_https_url()`.

## `UpdateConfig`

| Field | Meaning | Default |
|---|---|---|
| `product_id` | release id; names the download folder | required |
| `display_name` | the app's name in texts and the log | required |
| `repository` | `owner/repo` on GitHub | required |
| `current_version` | running version without the build hash | required |
| `exe_bundle_path` | the app exe inside the bundle (`bin/Apex.exe`); installs under the running exe's name | required |
| `bundle_files` | every path the app installs; other existing files are never replaced | `[exe_bundle_path]` |
| `exe_path` | the running exe | `current_exe()` |
| `log_file` | `updates.log` | none (`with_log_folder`) |
| `feed_override` | test feed, from `GSCODE_UPDATE_FEED` | env |
| `notes_feed_override` | test feed for What's new; `{version}` is replaced | none |
| `download_folder` | where bundles download | `%TEMP%\gscode-updates\<id>` |
| `bundle_asset` / `installer_asset` | asset names; `{id}`, `{version}` | `{id}-{version}-win-x64.zip` / `{id}-setup.exe` |
| `user_agent` | HTTP User-Agent | `<id>/<version>` |

Install is allowed only when the exe sits in the bundle path's first folder (`bin`) and the folder above it has
`BlackOps3.exe` or `share`; otherwise `blocked_reason()` says why.

Tests use file feeds and temp folders; none reach GitHub or an app's real data.
