# Module 07 references

Where the expected values of module 07's tests come from. None of them was taken from Redpen's own
output. The tests are:

- `crates/redpen-core/tests/07_platforms.rs`: the platform rules with fakes, on every operating
  system (bullets 2 to 7, the two new errors, the defaults per platform, the portal trigger);
- `crates/redpen-os/tests/07_linux.rs`: the real X11 clipboard under `xvfb-run` (bullet 1), and
  that the Linux capture is compiled in (bullet 8).

A test named `tNN_…` covers acceptance bullet NN; `e_…` an error path the Scope introduces; `s_…`
a Scope bullet or a Design note the numbered list leaves implicit.

Module 07 adds no command-line command, so this folder holds no golden case.

| Bullet | Tests |
|---|---|
| 1 | `07_linux.rs`: `t01_text_and_html_are_identical_after_a_save_and_restore_cycle`, `t01_plain_text_…`, `t01_a_restored_clipboard_survives_a_second_cycle` |
| 2 | `t02_keepassxc_in_front_is_blocklisted_and_no_copy_is_sent`, `t02_the_shortcut_opens_no_session_for_a_blocklisted_app`, `t02_every_default_linux_name_is_refused`, `t02_process_names_are_trimmed_and_lower_case` |
| 3 | `t03_a_password_text_role_is_refused_and_no_copy_is_sent`, `t03_only_the_password_role_marks_a_password_field` |
| 4 | `t04_a_field_that_became_a_password_field_is_not_typed_into`, `t04_the_role_is_checked_again_once_the_window_is_in_front`, `t04_accept_refuses_a_blocklisted_process_on_linux` |
| 5 | `t05_xdg_session_type_wayland_is_wayland`, `t05_deliver_on_wayland_only_sets_the_clipboard`, `t05_accept_on_wayland_reports_on_clipboard_and_remembers_no_undo`, `t05_the_wayland_messages_are_the_spec_strings`, `t05_delivered_serialises_as_typed_or_on_clipboard` |
| 6 | `t06_the_password_note_is_for_x11_without_the_accessibility_bus`, `t06_without_the_bus_the_blocklist_still_refuses` |
| 7 | `t07_the_check_hotkey_is_ctrl_alt_r_on_every_platform`, `t07_wayland_display_set_is_wayland`, `t07_platform_for_follows_the_session_type_then_the_display` |
| 8 | `07_linux.rs`: `t08_the_linux_capture_is_compiled_in`; the rest is the `verify` job on `ubuntu-latest` |

Bullets 2 and 3 keep invariant 3 on Linux (nothing is copied from a blocklisted process or a
password field); bullet 4 keeps invariant 4 (the same checks run again before a paste).

## Messages

The spec's Scope and Design notes, compared character for character:

| Name | Text |
|---|---|
| `WAYLAND_COPY_FIRST`, `CopyFirst` | On Wayland, copy the text first (Ctrl+C), then press the shortcut. |
| `WAYLAND_ON_CLIPBOARD` | On Wayland, Redpen can't type into other apps. The text is on your clipboard: press Ctrl+V. |
| `LINUX_PASSWORD_NOTE` | On Linux, Redpen can't always detect password fields. Keep your password manager in the blocklist. |
| `PORTAL_UNAVAILABLE` | This desktop doesn't offer global shortcuts to apps, so the check shortcut is off. |
| `System("portal")` | The desktop refused the request (portal). |

`PasswordField` and `Blocklisted` keep the messages of docs/ARCHITECTURE.md §8. `System` carries
its code as `code`, one of `x11`, `xtest`, `clipboard`, `portal`, `wayland`; `CopyFirst` has no
field. Neither is a refusal. `Os("5")` is still "Windows refused the request (code 5)."

## Facts and the window in front

- The window: X11 id `0x04200007`, process id 4242 (bullet 2), cursor at (300, 200). All invented.
- `/proc/<pid>/comm` holds the process name followed by a newline, so the fixtures are
  `keepassxc\n`, `gedit\n`, `firefox\n`; `process_name` trims and lower-cases (Design notes).
- The password role is `password text` (Scope). The rule is "trimmed and lower-cased, equals",
  so `Password Text` and a padded upper-case spelling count, and `password`, `password text
  field`, `text`, `entry`, an empty role, `NoFocus` and `Unreachable` do not.
- On Linux `secure_input` and `elevated` are false and there is no caret (Design notes).
- A refused capture makes no `read_selection` call (no Ctrl+C) and never waits for the modifier
  keys: docs/ARCHITECTURE.md §3 puts the refusals before both, as on Windows
  (tests/cases/05-capture-and-replace-windows/REFERENCE.md, Order of the checks).

## Platform detection

The Design notes' rule for `platform_for(os, env)`, as a table:

| `os` | `XDG_SESSION_TYPE` | `WAYLAND_DISPLAY` | Platform |
|---|---|---|---|
| `windows` | anything | anything | `Windows` |
| `linux` | unset | unset | `LinuxX11` |
| `linux` | `wayland`, or ` Wayland` with a newline | unset | `LinuxWayland` |
| `linux` | `x11` or `X11` | unset | `LinuxX11` |
| `linux` | `x11` | `wayland-0` | `LinuxX11` |
| `linux` | `tty` | `wayland-0` | `LinuxWayland` |
| `linux` | `tty` | unset | `LinuxX11` |
| `linux` | empty | `wayland-1` | `LinuxWayland` |
| `linux` | unset | empty | `LinuxX11` |

`detect_platform(env)` is `platform_for(std::env::consts::OS, env)`: with `WAYLAND_DISPLAY` set it
is `LinuxWayland` on Linux (bullet 7) and `Windows` on Windows. `Platform` serialises as `windows`,
`linux_x11`, `linux_wayland`.

## Defaults

- The check hotkey is `Ctrl+Alt+R` on every platform (bullet 7, docs/ARCHITECTURE.md §4).
- The Linux blocklist is `1password`, `bitwarden`, `keepassxc`, `seahorse` (Scope); the Windows
  list is the eight names of docs/ARCHITECTURE.md §4, unchanged. `Settings::default()` and
  `for_locale` keep the Windows list; `for_platform(Windows, locale)` equals `for_locale(locale)`.
- A settings file with no `privacy.blocklist` gets the platform's list; a list the user wrote,
  an empty one included, is kept as written.
- The password note is given for `LinuxX11` with the accessibility bus unreachable and in no
  other case (six combinations checked).

## Accept

- Where Redpen can type, `deliver` makes the calls of module 05 in the same order (`inspect`,
  `foreground`, `focus`, `modifiers_down`, `foreground`, `paste`) with the 250 ms restore delay of
  docs/ARCHITECTURE.md §4, and reports `typed`. `can_type` is not among the recorded calls.
- Where it cannot (`can_type()` false), `deliver` makes exactly one call,
  `set_clipboard_text(text)`, reports `on_clipboard`, and nothing is remembered for Undo, so Undo
  answers `NothingToUndo`.
- The Wayland fake reports the window in front as the default `Foreground` (window 0, no
  process), as the Design notes say the Wayland capture does, and its `read_selection` is
  scripted with the copied text or with `CopyFirst`.
- The selected text is corpus sentence `c01` of `tests/cases/01-harper-check/corpus.jsonl`,
  `I went to teh store yesterday.`; Accept without a rewrite delivers it unchanged.
- The fake clock starts at 1 790 000 000 000 ms, as in modules 02 to 06. The fake transport has no
  entries, so any request would fail the test; each session test also asserts that none was made.

## Portal trigger

The Design notes' rule: modifiers as `CTRL`, `ALT`, `SHIFT`, `LOGO` (for Win or Super), in that
order, joined with `+`, then the key: a letter in lower case, a digit or `F1` to `F12` as written;
anything else has no trigger.

| Setting | Trigger |
|---|---|
| `Ctrl+Alt+R`, `Ctrl+Alt+r`, `Alt+Ctrl+R` | `CTRL+ALT+r` |
| `Shift+Alt+Ctrl+K` | `CTRL+ALT+SHIFT+k` |
| `Win+Shift+1` | `SHIFT+LOGO+1` |
| `Super+K` | `LOGO+k` |
| `Ctrl+Shift+F5` | `CTRL+SHIFT+F5` |
| `Ctrl+Alt+F1`, `Ctrl+Alt+F12`, `Ctrl+Alt+7` | `CTRL+ALT+F1`, `CTRL+ALT+F12`, `CTRL+ALT+7` |
| `Ctrl+Alt+F13`, `Ctrl+Alt+F0`, `Ctrl+Alt+Space`, `Ctrl+Alt+,`, `Ctrl+Alt+`, `Ctrl+Alt`, empty | none |

## The X11 clipboard (bullet 1)

The test puts its own contents on the CLIPBOARD through `X11Clipboard`, so what must come back is
true by construction:

- before the cycle: the HTML `<b>keep me</b>` with the plain text `keep me`;
- between the save and the restore: the plain text `hello wrold`, as a capture's copy would
  leave it;
- after the restore: the text is `keep me` and the HTML is `<b>keep me</b>`, both read back from
  the same clipboard object, which still owns the selection.

A text-only clipboard (`keep me`) comes back as the same text and with no HTML. A second cycle
from the restored contents gives them back again.

These tests replace the clipboard, so they run only with `REDPEN_DESKTOP_TESTS=1`; without it
each prints "Set REDPEN_DESKTOP_TESTS=1 to run the desktop tests; they replace the clipboard." and
passes. CI runs them on `ubuntu-latest` in a step after `verify`: `dbus-run-session -- xvfb-run -a
cargo test -p redpen-os --test 07_linux -- --test-threads=1`. They hold one lock, so two never run
at once.

## Left to the manual checklists

docs/TESTING.md §8 (the X11 list and the Wayland list): Ctrl+C and Ctrl+V through XTest into real
apps, the active window and its process on a desktop with a window manager, the AT-SPI role of a
real password field, the portal's shortcut binding, and each default blocklist name against the
installed app.

## The interface half of bullets 5 and 6

The popup's notice line and the note in Settings → Privacy are drawn by the interface from the
values tested above, and each has a test beside the code that draws it:

- bullet 5: `app/src/windows/popup.test.tsx` (an Accept answered `on_clipboard` shows the Wayland
  message and keeps the result open) and the `accept` command's result in
  `app/src-tauri/src/commands/session.rs`;
- bullet 6: `app/src/windows/settings.test.tsx` (the note that `settings_get` carries is shown
  above the blocklist, and nothing is shown when it carries none) and `settings_get`'s
  `privacy_note` in `app/src-tauri/src/commands/settings.rs`.

Both messages are written out in those tests from the Messages table above.
