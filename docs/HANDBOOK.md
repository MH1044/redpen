# Redpen handbook

The user guide. It grows with the app: each module adds the pages for what you can now do, and
every example in it has been run.

## Version 0.1.0

Installing Redpen ("Installing, starting with the computer and updates", below) or building it
from source (see `README.md`) gives:

- **Sign in with publik** when Redpen starts ("The first start", below): like every app on
  publik, an installed Redpen opens once you have signed in with publik;
- a tray icon whose menu holds **Open Settings**; once publik API is set up on this computer, a
  greyed-out line with how much of your plan is left (below); **Pause Redpen**; and **Quit**; and,
  when a newer version is out, a first line such as **Redpen 0.5.0 is available**. Until you have
  signed in it holds only **Sign in with publik** and **Quit Redpen**;
- the check shortcut, Ctrl+Alt+R: select text in any app, press it, and the popup opens next to
  the text with Harper's findings, the six rewrite actions and **Plagiarism check** (below). This works on Windows and
  on Linux with X11; on Linux with Wayland you copy the text first and paste the result yourself
  ("Reading and replacing a selection on Linux", below);
- a welcome window the first time Redpen starts, and a Settings window (below);
- a personal dictionary of words Harper leaves alone, style presets for rewrites, and an honest
  answer for text that is not English ("Your dictionary, style presets and other languages",
  below);
- a plagiarism check that searches the web for at most eight short phrases of your selection
  and shows which sentences already appear there, with sources and citations ("Checking for
  plagiarism", below);
- the `redpen` command-line tool, which checks a text on this computer (below), sends one
  message to an AI provider when you ask it to (below), rewrites a text with one of the six
  actions (below), plans or runs a plagiarism check (below), answers `redpen --version --json` with
  `{"name":"redpen","version":"0.1.0"}`, and refuses an unknown argument with
  `error: unknown argument <arg>. Run redpen --help.`

## Installing, starting with the computer and updates

**Windows 10 (1809 or later) and 11.** Download `Redpen_<version>_x64-setup.exe` from the
release page and run it. The installer is not signed yet, so SmartScreen shows "Windows protected
your PC": click **More info**, then **Run anyway**. It installs for your user only and asks for
no administrator password. On a Windows 10 computer without the WebView2 runtime it downloads
that from Microsoft first. To remove Redpen, use Settings → Apps → Installed apps.

**Linux.** Download `Redpen_<version>_amd64.AppImage`, make it executable
(`chmod +x Redpen_<version>_amd64.AppImage`) and run it; or install the `.deb` with
`sudo apt install ./Redpen_<version>_amd64.deb` and remove it with `sudo apt remove redpen`.

Some antivirus tools flag unsigned apps that send keystrokes. Redpen types the text you accept
into the app you were in, so a warning there is expected until the installers are signed.

**Start Redpen when I sign in** (Settings → General) is off until you turn it on. Redpen then
adds one entry for your user, in the registry on Windows and in your autostart folder on Linux,
and turning it off removes the entry. When the system refuses, the box stays as it was and
Settings says "Redpen could not change whether it starts when you sign in. Try again." With the
AppImage, the entry points at the file where it is: move the file, and turn the setting off and
on again.

**Check for updates** (Settings → General) is on until you turn it off. When Redpen starts, and
once a day after that, it asks GitHub which version is the newest. The request says which
version of Redpen is asking and nothing else: nothing about you, your computer or your writing.
When there is a newer version, the tray menu gains a first line, **Redpen 0.5.0 is available**;
click it and the release page opens in your browser. Nothing is downloaded and nothing is
installed for you: download the new installer and run it over the old one, and your settings
stay. When the question fails, for example without a connection, nothing is shown and Redpen
asks again the next day. Turned off, the setting takes effect at the next daily check, and
Redpen asks nothing from then on.

## The first start

**Sign in with publik.** Every app on publik opens with Sign in with publik, and so does an
installed Redpen, every time it starts, before any window of its own and before the check shortcut
works. A small window, **Sign in with publik**, says "Connecting to publik…" while Redpen sets this
computer up with publik (the first time) and asks publik whether you have signed in. Once you
have, the window closes and Redpen starts, and on later starts that takes a moment and nothing
more. Otherwise it says "Redpen opens once you sign in with publik. The grammar check stays free
and runs on this computer." with **Sign in with publik** and **Quit Redpen**.

**Sign in with publik** opens publik's own page in a separate window, "Sign in with publik", where
you sign in or create a publik account; meanwhile the small window says "Finish signing in in the
publik window." That window keeps nothing once it closes, opens no other window, and its page can
do nothing in Redpen. When you have signed in it closes by itself and Redpen starts. Close it
yourself and Redpen asks publik again; if you have not signed in, **Sign in with publik** is
offered again.

When publik cannot be reached (no connection, or publik does not answer), the window says "publik
is not reachable. Check your connection." with **Retry**; when publik refuses, it shows publik's
message with **Retry**. Redpen never tries again by itself, and there is no other way in: without
a connection to publik, Redpen does not start, also for the grammar check, which otherwise needs
no connection at all. Close the small window and Redpen stays in the tray, whose menu then holds
only **Sign in with publik** (which shows the window again) and **Quit Redpen**.

Signing in sends none of your text. What it sends is listed under "publik API" below.

**The welcome window.** The first time Redpen starts, once you have signed in, a small window says:
"Redpen checks your writing on this computer. Nothing you type leaves it until you ask for a
rewrite, or for a check that needs the internet. Password fields and apps you block are never
read." It shows the check shortcut and a **Close** button, and it never appears again. It asks for
no choice: nothing about AI is asked until you press a rewrite button. Besides signing in and
counting its use for publik ("Privacy", below), an installed Redpen asks one thing on its own,
which version is the newest (above), and Settings → General turns that off.

## Checking a selection

Select text in any Windows app and press **Ctrl+Alt+R**. Redpen reads the selection through the
clipboard (and puts your clipboard back; see "Reading and replacing a selection on Windows"
below), checks it with Harper on this computer, and opens the popup under the text cursor, or at
the mouse when the app shows no text cursor; above it when there is no room below, and always
inside the screen the text is on.

The popup shows your text (twelve lines, then it scrolls) with each finding underlined, and the
list of findings: the category (Spelling, Grammar, Punctuation or Style), Harper's message and
one button per fix. A fix changes the text in the popup and checks it again; nothing is typed into
your app yet. A text with nothing to fix says "No issues found."

| Key or button | What it does |
|---|---|
| **Accept** (Enter) | types the text, with the fixes you applied, over your selection |
| **Copy** (Ctrl+Shift+C) | puts it on the clipboard instead |
| 1 to 6 | the six rewrite actions (below) |
| **Close** (Esc) | closes the popup; the text is dropped from Redpen's memory |
| **Undo last replace** | for two minutes after an Accept, the next popup offers to take it back |

Enter on a focused button presses that button. When the popup can't read the selection it says
why, with the messages of "Reading and replacing a selection on Windows" below, and Esc closes it.
Press the shortcut again with the popup in front and nothing happens; press it in another app and
the popup moves to the new selection.

**Changing the shortcut.** Settings → General → **Change shortcut**, then press the new
combination (Esc cancels). It needs Ctrl, Alt or the Windows key, with Shift if you like, and a
letter, a digit, F1 to F24 or Space. Redpen refuses a combination another app holds ("Ctrl+Alt+K
is already used by another app. Choose another shortcut.") and, on keyboard layouts where Ctrl+Alt
is AltGr (Polish Ctrl+Alt+C types ć, German Ctrl+Alt+E types €), one that types a character
("That shortcut types a character on your keyboard layout. Choose another."); the old shortcut
keeps working. When another app already held Ctrl+Alt+R as Redpen started, Settings → General
says so until you choose another shortcut, or set the same one again once it is free.

**Pause Redpen** (in the tray menu, or Settings → General) lets go of the shortcut and greys the
tray icon until you turn it off; Redpen remembers it across restarts.

## Rewriting a selection

The six buttons under the findings, or keys 1 to 6, rewrite the text (with any fixes you applied):
**Fix grammar**, **Clearer**, **Shorter**, **More formal**, **Friendlier** and **Custom**, which
asks for an instruction first (at most 300 characters; while you type it, digits are just
digits). Nothing is sent until you press one, and then one request to the provider you chose
(below). While it runs the popup says, for example, "Rewriting… (publik-balanced)", with
**Cancel**, which stops waiting (the request is not sent again).

The result shows the changes word by word, deletions struck through and insertions highlighted,
with any warning above it (the table in "Rewriting a text" below). Under it:

- the footer: on publik API the tier and how much of your plan is left, for example
  `publik-fast · 82% of your plan left`; with your own key `Your own key · example-chat`; with a
  local model `Local · qwen2.5:14b`. Redpen never shows an amount of money for publik;
- **Accept** (Enter, unless a warning says to check the result first; Ctrl+Enter always),
  **Copy** (Ctrl+Shift+C), **Another version**, which asks for a different rewrite (not for Fix
  grammar), and **Back** (Esc) to the findings.

**When something goes wrong** the popup shows one message and at most one way out, and your
findings stay usable under it:

| After | The way out |
|---|---|
| an answer that could not be used, publik API busy, no answer in time, your provider's own error | **Try again** |
| publik API disconnected this computer | **Reconnect** |
| no plan, or no use left on it (the message is publik's own) | **Get a plan** and **Use my own key**, with publik's reasons when it gives them ("publik API", below); when publik offers no plan page, one link instead, **Add a plan or pack** (or **Sign in with publik** while not linked), then "or use your own key or a local model in Settings" |
| a key refused, an unknown model, Ollama not running or without a model | **Open Settings**, at the right section |
| Accept could not type into your app, or another app had the clipboard | **Copy** |
| no connection, too many requests, a selection over 1,500 words | none: the message says what to do |

## Choosing how Redpen uses AI

Checking never needs AI. The first time you press a rewrite button, and only then, the popup
asks **Choose how Redpen uses AI**, with the text quoted under "publik API" below, and three
buttons: **Continue with publik API**, **Use my own key** and **Use a local model** ("You can
change this at any time in Settings → Providers."). The action you pressed waits.

- **Continue with publik API** makes publik API your AI provider, and the action you pressed runs
  at once. Signing in happened when Redpen started, so this sends nothing more; if publik needs a
  plan first, its answer says so and offers **Get a plan** ("publik API", below).
- **Use my own key** and **Use a local model** open Settings → Providers there; when it is set up,
  press **Try again** in the popup.

**Settings → Providers** holds the same choice:

- **publik API**: how much of your plan is left ("82% of your plan left · 40% prepaid left"), "This
  month: 312 actions" (how many actions this computer sent through publik API this month),
  **Sign in with publik** or **Add a plan or pack**, **Sign out of publik**, and Rewrite quality,
  Standard or Best (Best uses `publik-smart` once the computer is linked). After publik refused an
  action for want of a plan, it shows that message with **Get a plan** and **Use my own key**.
  Choosing it on a computer that is not set up shows the same consent text first. Opening Settings
  asks publik API how much is left, only while it is your chosen provider; meanwhile it says
  "Checking…", and "Can't reach publik API right now." when it can't.
- **Your own key**: the base URL (it must start with `https://`, or be `http://localhost` for a
  server on this computer: "Use an https:// address (or http://localhost for a server on this
  computer)."), the key and the chat model, then **Save**; **Test** lists the provider's models
  ("Key works: 12 models available.") and **Remove key** forgets it. The key goes to
  `secrets.json` and never comes back to the window.
- **Local model**: whether Ollama runs on this computer and which model Redpen will use ("Ollama
  is running. Redpen will use qwen2.5:14b."), with **Check Ollama**; you can pick another of its
  models instead of the automatic choice.

## Privacy

What leaves this computer, and when:

- **Checking**: nothing, ever.
- **A rewrite**: when you press its button, the selected text (after the markers below), the
  action's instructions and your dialect go to the provider you chose; never the rest of the
  document, the window's title, the app's name or your clipboard.
- **A plagiarism check**: when you press its button, at most eight phrases of at most twelve
  words each go to the web search you chose, none of them holding an email address, a phone
  number, an IBAN, a card number or a long number; never the rest of the selection. Redpen
  never opens a result page.
- **Signing in with publik**, when Redpen starts: setting this computer up with publik (the first
  time) and asking whether you have signed in; none of your text ("publik API", below).
- **Counting your use for publik**, once you have signed in: when Redpen starts and every 30
  minutes while it runs, it tells publik that it is running: the app, its version, Windows or
  Linux, the processor type, and a random number for this computer, shared by every publik app on
  it. Never your text.
- **Test** and **Check Ollama**: one request each, when you press them (Ollama's stays on this
  computer).

Settings → Privacy:

- **Replace emails, phone numbers, IBANs and long numbers with markers before anything is sent**
  (on by default); the answer gets them back.
- **Apps Redpen never reads**: the password managers by default; add a program by its name (for
  example `notes.exe`) or remove one. Redpen refuses to read or type in those apps.
- **Remember AI answers**: 7 days or Off, and **Clear now**. A remembered answer costs nothing.
  Search results of a plagiarism check are remembered the same way.
- **Keep a log of what was sent** (off by default): each request's time, provider, action, model
  and exactly the text sent, kept for seven days, with **Clear the log**. A plagiarism check
  adds one line per search, with the phrase that was searched.
- **Count my use for publik** (on by default, in an installed Redpen): "When Redpen starts, and
  every 30 minutes while it runs, it tells publik that it is running: the app, its version,
  Windows or Linux, and a random number for this computer. Never your text. This switch is shared
  by every publik app on this computer." Turning it off writes `"usage": false` into `consent.json`
  in the publik folder (`%LOCALAPPDATA%\publik\` on Windows, `~/.config/publik/` on Linux), which
  every publik app reads; the next count is not sent. When `DO_NOT_TRACK` is set (to anything but
  empty, `0` or `false`) or `PUBLIK_TELEMETRY` is `0`, `false` or `off` in your environment, nothing
  is counted, and the switch shows off and greyed out with "Turned off by DO_NOT_TRACK or
  PUBLIK_TELEMETRY in your environment."

Besides signing in and counting your use for publik, the update check ("Installing, starting with
the computer and updates", above) is the one request Redpen makes without a button: one question
a day about the newest version, which you can turn off in Settings → General.

Settings → About shows the version, the licence (MIT OR Apache-2.0) and, under **Third-party
licences**, everything Redpen is built with: each library, tool and model with its licence and
what it is used for, grouped as in `THIRD_PARTY.md` in the source. The list is put into the app
when it is built, so it is the list of the version you run.

## Checking a text on this computer

Redpen checks English with Harper, a grammar checker that runs on this computer: the check needs
no key and no connection, and nothing of it leaves the computer (an installed Redpen signs in
with publik when it starts; the command-line tool never does). The command-line tool runs the same check on
a file. Save a text in a UTF-8 file, then:

```sh
redpen check note.txt
```

(from a source checkout: `cargo run -q -p redpen-cli -- check note.txt`). For a `note.txt` that
holds `I saw teh cat.` it prints one line of JSON, shown here spread out:

```json
{"findings": [{"id": "6-9-spelling-57a49948", "category": "spelling", "harper_kind": "Typo",
  "message": "Did you mean the definite article?",
  "span": {"chars": [6, 9], "bytes": [6, 9], "utf16": [6, 9]},
  "suggestions": [{"kind": "replace", "text": "the"}]}]}
```

Each finding has:

- a **category**, one of four (table below), and Harper's own name for the kind of problem;
- Harper's **message**;
- **suggestions**, each a `replace` (put the text in place of the span), a `remove` (delete the
  span) or an `insert_after` (add the text just after the span);
- the **span** it covers, counted three ways: in characters, in UTF-8 bytes, and in UTF-16 units
  (what JavaScript counts). An emoji such as a thumbs-up is one character, four bytes and two
  UTF-16 units, so the three can differ;
- an **id** made of the span, the category and a short fingerprint of the text under the span.

`redpen fix-all note.txt` applies the first suggestion of every finding, checks the result again,
and repeats until nothing is left to fix (at most 10 rounds). For the note above it prints
`{"text":"I saw the cat."}`. The fixes never take a text past 20,000 characters: a round that
would is left out and the text from before it is printed, so the result can always be checked
again.

**Dialects.** `--dialect` chooses the English the text is checked against: `american` (the
default), `british`, `australian`, `canadian` or `indian`, the five Harper offers. With
`--dialect british`, `The colour of the sky is blue.` has no findings; with `american`, `colour`
is a spelling finding with `color` first. In the app, Settings → General → Dialect chooses it,
and the categories below can be switched off there.

**Turning a category off.** `--disable spelling` (repeat it for more) drops that category's
findings and keeps the others. `redpen check --disable spelling note.txt` prints
`{"findings":[]}`.

**Categories.** Harper names more than twenty kinds of problem; Redpen groups them into four:

| Category | Harper kinds |
|---|---|
| Spelling | Spelling, Typo, BoundaryError |
| Grammar | Agreement, Grammar, WordOrder, Usage, Nonstandard, Malapropism, Eggcorn, Repetition, Miscellaneous |
| Punctuation | Punctuation, Capitalization, Formatting |
| Style | Style, WordChoice, Redundancy, Readability, Enhancement, Regionalism |

Miscellaneous holds corrections such as "a" or "an", so it counts as Grammar; Capitalization and
Formatting sit with Punctuation as the mechanics of the text.

**Limits and messages.**

- A text over 20,000 characters is not checked: "This selection is too long to check (over
  20,000 characters). Select less text." The command-line tool prints it as
  `{"error":{"kind":"TooLong","message":"…","chars":20001}}` and exits with code 2.
- In the popup, a fix whose text has changed since the check is refused with "That suggestion no
  longer fits the text. Check again.", and a fix that is no longer offered with "That suggestion
  is not available any more."
- An empty file has no findings: `{"findings":[]}`.

## Talking to an AI provider

The rewrite actions (below) go through one client that speaks to any OpenAI-compatible provider.
`redpen chat` shows whether a provider answers. It sends exactly one message, only when you run it,
and prints the answer:

```sh
redpen chat --provider local --message "Say hello."
```

**A local model** (`--provider local`) runs on this computer, so nothing leaves it. Redpen asks
Ollama at `http://localhost:11434` which models it has, leaves out embedding models (their names
contain `embed`), and uses the largest one up to 15B parameters (the 14B class, which Ollama
reports as, for example, 14.8B); between two of the same size, the first by name. A local address
must be this computer: `localhost`, `127.0.0.1` or `::1`. Any other address is refused before
anything is sent.

**Your own key** (`--provider own-key`) works with any OpenAI-compatible server. The command line
reads the key, the base URL (for example `https://api.example.com/v1`) and the chat model from
`REDPEN_OWN_KEY`, `REDPEN_OWN_BASE_URL` and `REDPEN_OWN_MODEL`; without all three it stops with
`error: --provider own-key needs REDPEN_OWN_KEY, REDPEN_OWN_BASE_URL and REDPEN_OWN_MODEL.` The key
is sent only in the `Authorization` header and is never printed or logged.

The answer is one line, `{"content":"...","from_cache":false}`. When the call fails, the command
prints `{"error":{"kind":"...","message":"..."}}`, repeats the message as `error: ...`, and exits
with code 3. With Ollama stopped, for example:

```json
{"error":{"kind":"LocalNotRunning","message":"Ollama isn't running. Start it, or choose another provider."}}
```

The messages a provider call can end with:

| Kind | Message |
|---|---|
| `NotConfigured` | Choose an AI provider in Settings → Providers. |
| `OwnKeyRefused` | Your key was refused (401). Check it in Settings → Providers. |
| `ModelUnknown` | Your provider does not know the model “example-chat” (404). Check the model name in Settings. |
| `RateLimited` | Your provider says you are sending too many requests (429). Wait a moment and try again. |
| `ProviderError` | Your provider had a problem (502). Try again later. |
| `Timeout` | No answer from your own key's server after 30 seconds. Try again. (120 seconds for a local model) |
| `Offline` | No connection. Rewrites need a connection or a local model; checking still works. |
| `LocalNotRunning` | Ollama isn't running. Start it, or choose another provider. |
| `LocalNoModel` | Ollama has no chat model installed. Install one in Ollama, or choose another provider. |
| `LocalNotLocal` | A local model must run on this computer (localhost). |
| `InvalidAnswer` | The AI answer could not be used. |

When your own key's server or the local model times out, is busy (429) or fails (5xx), Redpen tries
twice more, after half a second and then a second. A refused key or an unknown model is not
retried. publik API calls are never retried, because a call it has started may still be charged.

`--recording recording.json` answers from a file of recorded answers instead of the network (the
format is in `docs/TESTING.md`), which is how the tests run.

**What the app will keep.** When the app uses this client, answers are remembered on this computer
for up to seven days (Settings → Privacy; at 0 days nothing is written to disk, but answers are
still kept in memory until Redpen closes), so the same request never goes out twice; a count of
calls per day and action is kept for the usage line in Settings; and, only if you turn on
Settings → Privacy → "Keep a log", a log of exactly what was sent, deleted after seven days.
Your own key is kept in `secrets.json` in your user's settings folder, readable only by you.

## Rewriting a text

The popup's six rewrite buttons run on the engine below; `redpen rewrite` runs it on a text file.
Nothing is sent until you run it, and then exactly one request.

```sh
redpen rewrite --action fix-grammar --dialect british --redact --provider own-key note.txt
```

**The actions.** `fix-grammar` fixes spelling, grammar and punctuation and changes nothing else;
`clearer`, `shorter`, `more-formal` and `friendlier` rewrite the text in that direction, keeping
its facts, names, numbers, formatting and language; `custom` follows the instruction you type with
`--instruction "..."` (at most 300 characters), and may change the language when you ask it to.
`--dialect` chooses the spelling (as for checking). `--provider` is `local`, `own-key` (as for
`redpen chat`) or `publik-env`, which uses the publik API key in `PUBLIK_API_KEY`. On publik API,
Fix grammar goes to `publik-fast` and the other five to `publik-balanced`; with Settings →
Providers → "Rewrite quality" set to Best on a linked computer, the app sends those five to
`publik-smart`.

**Private details.** With `--redact` (in the app, Settings → Privacy, on by default) email
addresses, phone numbers, IBANs, card numbers and other runs of 8 or more digits are replaced by
markers before anything is sent, and put back in the answer. `redpen redact` shows what would be
replaced; dates and times are left alone:

```sh
redpen redact contact.txt
```

```json
{"text":"Call [PHONE_1] or write to [EMAIL_1] before 2026-09-29 at 10.30.","entities":[{"marker":"[PHONE_1]","kind":"phone","value":"020 7946 0958"},{"marker":"[EMAIL_1]","kind":"email","value":"ana@example.com"}]}
```

An answer that drops a marker, or adds one that was not sent, is not used. `redpen prompt` takes
the same options as `rewrite` (without `--provider`) and prints the exact request a rewrite would
send to publik API, after redaction, without sending it.

**The result.** For `note.txt` holding `Their going to send the report tomorow, please forward it
to ana@example.com when it arrive.`, Fix grammar prints one line, shown here spread out:

```json
{"text": "They're going to send the report tomorrow. Please forward it to ana@example.com when it arrives.",
 "diff": [{"delete": "Their"}, {"insert": "They're"}, {"equal": " going to send the report "},
          {"delete": "tomorow, please"}, {"insert": "tomorrow. Please"},
          {"equal": " forward it to ana@example.com when it "},
          {"delete": "arrive"}, {"insert": "arrives"}, {"equal": "."}],
 "warnings": [], "accept_default": true, "unchanged": false, "from_cache": false,
 "charge_micros": null}
```

The diff runs word by word; `redpen diff old.txt new.txt` prints the diff of two files, for `the
cat sat` and `the dog sat` `[{"equal":"the "},{"delete":"cat"},{"insert":"dog"},{"equal":" sat"}]`.
`charge_micros` is what publik API charged for the call in millionths of a dollar (`null` on other
providers and from the cache). `unchanged` means the answer is your text as it was: the popup
says "No changes needed." The answer is cleaned before you see it: a line such as "Here is the
corrected text:", quotes around the whole answer, and spaces or line breaks at its edges are
removed, and your own leading and trailing whitespace is put back, so the result fits where the
selection was. In the app, the same request is answered from the answer cache rather than sent
again; **Another version** asks for a new one.

**Warnings.** A result can come with a warning, and Enter will then not accept it in the popup (the
Accept button still does):

| Warning | When |
|---|---|
| This changes more than a grammar fix should (6 of 10 words). Check it before accepting. | Fix grammar changed more than 35% of your words, and at least 4 |
| The answer is in French, but your text is in English. | both texts have 40 characters or more and their languages are recognised with confidence; not for Custom when you asked for another language |
| This is not shorter than your text. | Shorter's answer has as many words as your text, or more (Enter still accepts it) |

**Refusals.** These stop a rewrite before anything is sent, or after an answer that cannot be
used. The command line prints them as `{"error":{"kind":"...","message":"..."}}` and exits with
code 3, as provider errors do:

| Kind | Message |
|---|---|
| `Empty` | Select some text first. |
| `TooLong` | Select at most 1,500 words for a rewrite (this selection has 1,812). |
| `InstructionTooLong` | Keep the instruction under 300 characters. |
| `InstructionMissing` | Type an instruction for Custom first. |
| `RedactionCollision` | This text already contains a marker like [EMAIL_1], so redaction can't run safely. Turn off redaction in Settings → Privacy, or edit the text. |
| `PlaceholderDropped` | The AI answer dropped [PHONE_1], so it was not used. Try again, or turn off redaction for this text. |
| `PlaceholderInvented` | The AI answer added a marker that was not in your text, so it was not used. |
| `InvalidAnswer` | The AI answer could not be used. |

After an answer that could not be used, **Try again** in the popup asks publik API for a fresh
answer rather than a repeat of the unusable one, at the usual price; an unusable answer is never
kept.

## publik API

publik API is one of the three ways Redpen rewrites text: it needs no key of your own and is
paid through your publik plan. Your own key and a local model stay just as available for
rewrites, and checking never needs any of them. The screens are in "The first start" and
"Choosing how Redpen uses AI" above; underneath them, this is how it works.

**At launch.** An installed Redpen signs in with publik every time it starts ("The first start",
above): the first time it sets this computer up (below), then it asks publik once whether you
have signed in (`GET /wallet`), again each time publik's sign-in window closes, and again on
**Retry**. None of these carries your text, and none is sent again by itself. Once you have
signed in it counts its use for publik (below). Redpen also asks publik how much of your plan is
left when Settings opens while publik API is your AI provider. Which AI provider rewrites your text
is still asked at the first AI action, never at launch, on a screen titled **Choose how Redpen uses
AI**:

> Checking is done on this computer and needs no AI. Only the text you select and the action you
> choose go through publik's servers, and only when you press a rewrite button.
>
> Requests go through publik's servers to a shared AI model account. publik does not train on
> them and keeps no request bodies beyond a 24-hour fingerprint that stops a request being
> charged twice. The AI provider's own abuse monitoring applies.

**Setting up this computer.** The first start sends one request, `POST /installs`, with Redpen's
name and version, `windows` or `linux`, the processor type, the label `Windows PC` or `Linux PC`
(never your computer's name), a random install id, and which disclosure version Redpen shows.
The key it gets back is kept at `%LOCALAPPDATA%\publik\apps\redpen.json` on Windows and
`~/.config/publik/apps/redpen.json` on Linux, readable only by you. It travels only in the
`Authorization` header of publik API requests and is never shown, logged, written to the status
file or handed to Redpen's window. **Continue with publik API**, at your first AI action, makes
publik API your AI provider and sends nothing more.

**How much is left.** Redpen shows your publik use only as a share, never as an amount of money:
"82% of your plan left", "40% prepaid left", or both, joined by " · " (whole numbers, rounded
down), as publik reports them. Without a plan or prepaid money there is no line. The tray menu
shows it, greyed out, under **Open Settings**, and so do the footer of a result, the plagiarism
report and Settings → Providers. How many actions went through publik API is counted per day and
action on this computer ("This month: 312 actions").

**When publik needs a plan.** When publik refuses an action because there is no plan, or nothing
left on it, the popup shows publik's message and, when publik says why, "Why you may need credit",
its reason, "Credit powers these features:" and the list it gives. **Get a plan** shows publik's
plan page in the same kind of separate window as the sign-in; when you close it Redpen asks publik
again how much is left and offers **Try again**. **Use my own key** opens Settings → Providers at
your own key. The plan page's address stays in memory for 30 minutes and is never written to
disk; after that **Get a plan** asks publik for a fresh one. When publik sends no plan page, the
popup shows one link instead, to publik's page in your browser.

**Counting your use for publik.** Once you have signed in, Redpen sends publik one short message
when it starts (`app_opened`) and one every 30 minutes while it runs (`active_session`):
`POST https://publikhq.com/api/v1/telemetry` with this computer's key and exactly
`{"v": 1, "app": "redpen", "install_id": "<random id>", "event": "app_opened", "app_version":
"0.1.0", "os": "windows", "arch": "x64"}`. The id is a random number kept in `telemetry.json` in the
publik folder and shared by every publik app on this computer. Publik's answer is ignored and
nothing is sent again. Settings → Privacy → **Count my use for publik**, `DO_NOT_TRACK` and
`PUBLIK_TELEMETRY` turn it off ("Privacy", above). With `PUBLIK_TELEMETRY_DEBUG=1` Redpen prints
one line per message to the terminal it was started from, for example
`publik-telemetry: app_opened -> 204`.

**Sign out of publik** (Settings → Providers) asks publik API to revoke this computer's key, then
forgets the key even when publik does not answer, closes Redpen's windows, lets go of the check
shortcut and shows **Sign in with publik** again. The install id stays, so signing in again does
not count as a new computer.

**When something goes wrong.** A publik API request is never sent again by itself: publik may
still charge a call it has started, so a failure offers **Try again** instead.

| When | Message |
|---|---|
| no plan, or nothing left on it | publik's own message, with its reasons, **Get a plan** and **Use my own key** (above); when publik sends no plan page, one link (**Sign in with publik** while the computer is not linked, **Add a plan or pack** after), then "or use your own key or a local model in Settings" |
| publik API no longer accepts this computer's key | publik API disconnected this computer. (with **Reconnect**) |
| too many requests | publik's own message |
| publik API is busy | publik API is busy; try again in a moment |
| any other error | publik API 500: The model returned an error. (the code and publik's message) |
| no answer within 30 seconds | publik API did not answer within 30 seconds. Try again. |
| no connection | No connection. Rewrites need a connection or a local model; checking still works. |
| the build has no app token | This build has no publik API app token. Use your own key for now. |
| setting up fails | publik's own message, or "publik API could not set up this computer (500). Use your own key for now.", or "publik API is unreachable right now. Use your own key for now." |

**Builds from source.** A build can set up publik API only with the project's app token, which
the maintainer adds once (`docs/PUBLIK-INTEGRATION.md` §2). Until then every build says "This
build has no publik API app token. Use your own key for now." and your own key and a local model
work as usual. Such a build has no sign-in at start, counts nothing and shows no "Count my use
for publik" switch.

**Checking a build.** With `PUBLIK_SELF_TEST` set, the app prints one line and exits before it
opens anything. With a token it sets up this computer for real and reads the balance; without
one, it sends nothing:

```sh
PUBLIK_SELF_TEST=1 cargo run -p redpen-app
```

```text
publik self-test: failed: This build has no publik API app token. Use your own key for now.
```

A build with the token prints `publik self-test: ok redpen 0.1.0 (install 5f0c8a52)`, the last
part being the start of this computer's install id. Without the variable the check never runs.

## Reading and replacing a selection on Windows

Underneath the shortcut and the popup, this is how Redpen reads the text you selected in any
Windows app and types a result back. It goes through the
clipboard, the one route every app that can copy and paste supports, and leaves your clipboard as
it found it.

**Before any key is sent**, Redpen looks at the window in front and stops, in this order, when:

1. the app is on the blocklist (Settings → Privacy). By default it holds the password managers
   1Password, Bitwarden, KeePass, KeePassXC, Dashlane, Enpass, NordPass and Proton Pass:
   "Redpen is turned off for this app (Settings → Privacy).";
2. the window runs as administrator, which Windows does not let a normal app read or type into:
   "This window runs as administrator, so Windows doesn't let Redpen read or type into it.";
3. the field you are in is a password field: "Redpen doesn't read or type into password fields."

Then it waits for you to let go of Ctrl, Alt, Shift and the Windows key, for up to a second
("Release the shortcut keys, then try again."), sends Ctrl+C, and gives the app 400 ms to copy
(`capture.copy_timeout_ms` in `settings.json`). When nothing arrives: "Nothing was copied. Select
some text first."

**Accept** brings back the window you started in, waits a moment, checks it again (the field may
have become a password field while the rewrite ran), and pastes with Ctrl+V. When it can't:

| When | Message |
|---|---|
| that window has closed | The window you started in has closed. Copy the text instead. |
| it will not come back to the front | The window you started in is no longer in front, so nothing was typed. Copy the text instead. |
| another app has the clipboard open | Another app is using the clipboard. Try again. |
| Windows refuses a call (the number is Windows' own error code) | Windows refused the request (code 5). |

**Undo**, for two minutes after Accept, sends one Ctrl+Z to that window. When the window has
closed, will not come back to the front, or now has a password field in front, the text you had
selected goes on the clipboard instead, so you can paste it yourself. After two minutes, or with
nothing replaced: "There is nothing to undo." **Copy** puts the result on the clipboard as an
ordinary entry.

**Your clipboard.** Before it copies or pastes, Redpen saves every format on the clipboard and
puts each back afterwards, byte for byte. The text it pastes is marked so that clipboard history
(Win+V) and the cloud clipboard leave it out. Not kept:

- pictures held as drawing objects rather than data: bitmaps in their drawing-object form (Windows
  makes them again from the image data, which is kept), metafiles and enhanced metafiles, palettes,
  owner-drawn entries, and the private and drawing-object format ranges some programs use;
- a format the app that copied it no longer provides (apps can put a format on the clipboard as a
  promise and supply it only when asked; one that has closed can't);
- everything except the text, when the clipboard holds more than 64 MB in all (a very large
  image, say); the log records only the size left out.

The Ctrl+C is the app's own copy, so when clipboard history is on, the text you selected appears
in Win+V like anything you copy yourself.

**Limits.**

- Apps running as administrator are refused, as above.
- Some apps ignore keys that another program sends; Redpen can't read or type there.
- Terminals: Windows Terminal copies a selection with Ctrl+C, but the classic console treats
  Ctrl+C as "stop", so Redpen can't read a selection there.
- Text goes on the clipboard with Windows line endings and comes off it with plain ones.

## Reading and replacing a selection on Linux

Linux has two kinds of desktop session, and Redpen tells which one it is in from the session's
environment (`XDG_SESSION_TYPE`, else `WAYLAND_DISPLAY`).

### X11

On X11 Redpen works as on Windows. Ctrl+Alt+R looks at the window in front, refuses it if it must
not be read, copies your selection with Ctrl+C, and puts the clipboard back as it was. Accept
brings that window to the front again, checks it again, and pastes the result with Ctrl+V; Undo
sends one Ctrl+Z within two minutes.

**What Redpen refuses**, before any key is sent, at capture and again at Accept:

- **Password managers**: 1Password, Bitwarden, KeePassXC and Passwords and Keys (Seahorse), by
  program name (`1password`, `bitwarden`, `keepassxc`, `seahorse`). Settings → Privacy → Apps
  Redpen never reads lists them; add any program by the name `ps -o comm` shows for it, without
  a path.
- **Password fields**, with "Redpen doesn't read or type into password fields." Redpen asks the
  desktop's accessibility service (AT-SPI) what the focused field is, and waits at most 150 ms
  for the answer.

**When password fields can't be detected.** Some desktops run no accessibility service, and some
apps do not describe their fields to it. While the service cannot be reached, Settings → Privacy
says "On Linux, Redpen can't always detect password fields. Keep your password manager in the
blocklist." The blocklist works without it. An app that does not answer within 150 ms is treated
as having no password field in focus.

**The clipboard** is put back after every capture and replace: its text with its formatted (HTML)
form, or its picture when it held no text. The clipboard keeps one of these at a time, so a
picture copied together with text comes back as the text; files and other kinds of content are
not put back. Redpen's own temporary text for a paste is marked so clipboard managers that honour
the mark (KDE's Klipper among them) keep it out of their history. After a restore Redpen holds the clipboard
until another app copies something or Redpen quits.

**Limits on X11.**

- An app installed as a Flatpak or Snap may report a process number that means nothing outside
  its sandbox, so its program name can't be read and the blocklist does not match it. Password
  fields are still refused where the accessibility service describes them.
- In a terminal Ctrl+C stops the running program instead of copying, so don't press the shortcut
  there; add your terminal's program name to the blocklist if you might press it by habit.
- If the desktop has no window manager that names the active window, the shortcut answers
  "Nothing was copied. Select some text first."
- A system problem shows as "The desktop refused the request (x11)." with one of Redpen's own
  short words (`x11`, `xtest`, `clipboard`, `portal`, `wayland`) for the part that refused.

### Wayland

A Wayland desktop does not let one app see another app's windows or send it keys. Redpen
therefore never sends a key there, and reads only what you copied:

1. Select your text and **copy it** (Ctrl+C).
2. Press the shortcut. The popup opens with the copied text checked. With nothing copied it says
   "On Wayland, copy the text first (Ctrl+C), then press the shortcut."
3. Fix or rewrite as usual. **Accept** puts the result on the clipboard and the popup says "On
   Wayland, Redpen can't type into other apps. The text is on your clipboard: press Ctrl+V." The
   popup stays open until you close it (Esc).
4. Switch back to your app and paste (Ctrl+V).

There is nothing to undo, since Redpen typed nothing: your app's own Undo takes back the paste.
Redpen cannot tell which app is in front on Wayland, so the blocklist and the password-field
check have nothing to judge there; nothing is read but the text you copied yourself.

**The shortcut on Wayland** is bound through the desktop's own global-shortcuts service (the
desktop portal). The desktop may ask you to confirm it the first time, and may let you choose
different keys there; Ctrl+Alt+R is what Redpen asks for. Where the desktop does not offer that
service, Settings → General says "This desktop doesn't offer global shortcuts to apps, so the
check shortcut is off." Everything else in Settings still works there.

The clipboard is reached through the desktop's X11 compatibility layer (XWayland), which the
common desktops run by default.

## Your dictionary, style presets and other languages

### Your dictionary

Harper flags a word it does not know as a spelling finding: a name, a product, a term of your
trade. Your personal dictionary holds the words it should leave alone.

**From the popup.** Every Spelling finding has an **Add to dictionary** button beside its fixes
(and on its own when Harper has no fix to offer). Press it and the word under the finding goes
into your dictionary, the text is checked again, and the finding is gone, here and in every later
check. The other categories have no such button: a grammar finding is not about a word.

**In Settings → Dictionary** you see your words in alphabetical order, each with **Remove**; a
field with **Add** for a new word; and **Import…** and **Export**. Removing a word makes Harper
flag it again from the next check on.

An entry is one word: letters, digits, apostrophes and hyphens (`Kubernetes`, `co-op`, `O'Neill`,
`B2B`), with no spaces. Capitals matter to the list, so `Redpen` and `redpen` are two entries.
Settings says what is wrong with a word it will not take:

| You typed | Message |
|---|---|
| a word that is already there | That word is already in your dictionary. |
| nothing | A dictionary entry needs a word. |
| `red pen`, `C++`, `a.b` | A dictionary entry is one word. |

**Import and export** use plain UTF-8 text with one word per line. On the way in, blank lines and
lines starting with `#` are ignored, and a line that is already in your dictionary or is not one
word is skipped. Importing a file that holds

```text
# names
Redpen
Siobhán
Kubernetes
Redpen
red pen
```

into an empty dictionary answers "Added 3 words, skipped 2." **Export** shows your words in the
window, to copy, and offers them as the file `redpen-dictionary.txt`: every word on its own
line, sorted without regard to capitals (`Kubernetes`, `Redpen`, `Siobhán`), ready to import on
another computer. Importing never removes a word.

The dictionary is the file `dictionary.json` in Redpen's settings folder, next to
`settings.json`, with the day each word was added. It never leaves this computer: Harper checks
here, and no rewrite sends your dictionary anywhere. If a newer Redpen wrote the file, this one
reads it but changes nothing, and says "The dictionary was written by a newer Redpen."

**On the command line**, `redpen check --dictionary words.txt note.txt` checks with the words of
a file in the same one-word-per-line format. For a `note.txt` that holds `Zorbleflax is here.`,
`redpen check note.txt` reports one finding, a Spelling finding on `Zorbleflax` with the message
"Did you mean to spell `Zorbleflax` this way?"; with a `words.txt` that holds `Zorbleflax` it
prints

```json
{"findings":[]}
```

### Style presets

Clearer, Shorter, More formal, Friendlier and Custom can follow a style:

| Preset | What the rewrite is asked for |
|---|---|
| Own (the default) | Keep the author's own style. |
| Plain English | Plain English: short sentences, everyday words, active voice, no jargon. |
| Academic | Academic: precise and formal, no contractions, hedged only where the text hedges. |
| Business | Business: concise and courteous, the request or decision first, no filler. |

**Settings → General → Default style** sets the preset every rewrite starts with. In the popup,
the result of a rewrite has a **Style** selector under the changes: pick another preset and the
same action runs again in that style (one more request, at the usual price, unless Redpen
remembers the answer). **Another version** and **Try again** keep the style you picked. The next
selection starts from your default again.

**Fix grammar** takes no style: it fixes mistakes and keeps your own way of writing, so its
result shows no selector and its request is the same whatever the default is.

On the command line, `--style` takes `own`, `plain-english`, `academic` or `business`:

```sh
redpen prompt --action clearer --style plain-english note.txt
```

prints the request with "Style: Plain English: short sentences, everyday words, active voice, no
jargon." in its instructions, and sends nothing. Any other name is refused: `Unknown style
"formal". Use own, plain-english, academic or business.`

### Text in other languages

Harper checks English only. When your selection is in another language, the popup says so in
place of the findings:

> Checks are available for English only. Rewrites work in your text's language.

The six rewrite buttons work as usual, and the rewrite is asked to keep your language: for a
French paragraph the request says "Use standard French spelling." where an English one names
your dialect ("Use British English spelling."). If the answer comes back in another language all
the same, the result carries the warning of "Rewriting a text" above ("The answer is in English,
but your text is in French.") and Enter does not accept it.

Redpen decides the language on this computer, from the text itself, and only when the text has
at least 40 characters and the language is clear. A shorter selection, or one whose language is
not clear, is treated as English: it is checked, and a rewrite names your dialect.

## Checking for plagiarism

Select at least 40 words (at most 1,500), press the check shortcut, and in the popup press
**Plagiarism check** (key 7). The button's tooltip says how much it searches: "Up to 8 searches
with publik API". Nothing is searched until you press it.

### What is searched

Redpen never sends your text. It cuts the selection into sentences and, for each sentence of
8 words or more, picks one phrase of at most 12 words in a row, the one with the most long
words. It searches for that phrase in double quotes, so the search looks for those exact words.
At most eight phrases are searched in one check; in a longer text the eight are spread evenly
from the first sentence to the last.

Some sentences are never searched, and the report says how many:

| Sentence | The report says |
|---|---|
| under 8 words | "3 sentences too short to check (fewer than 8 words)" |
| at least four fifths of it inside quotation marks (`"…"`, `“…”`, `«…»`) | "2 sentences quoted, not checked" |
| every possible phrase holds an email address, a phone number, an IBAN, a card number or another run of 8 or more digits | "1 sentence not checked: contains private details" |
| not among the eight | "15 sentences not checked (a check searches 8)" |

A phrase never includes one of those private details: Redpen picks another part of the sentence,
or leaves the sentence out. A selection with nothing left to search answers "No sentence could be
checked." and sends nothing. Too little or too much text is refused before anything is sent:
"Select at least 40 words for a plagiarism check (this selection has 23)." or "Select at most
1,500 words for a plagiarism check (this selection has 1,812)."

### Choosing how Redpen searches the web

The first time you press Plagiarism check, the popup asks **Choose how Redpen searches the web**:

> A plagiarism check sends up to eight short phrases from the text you selected, each at most
> twelve words, to a web search, and nothing else. It runs only when you press Plagiarism check.

- **Continue with publik API** (or **Use publik API**, once this computer is set up, with "Each
  search uses some of your publik plan, at most 8 a check."). The check runs at once; if publik
  needs a plan first, the report says so and offers **Get a plan** ("When a search fails",
  below).
- **Use my own search key** opens Settings → Providers → Web search, where you paste a Brave
  Search API key into "Brave Search API key (for plagiarism checking)" and press **Save search
  key**. **Test search key** sends one search for the word `redpen` and answers "Works." or the
  reason it did not. A saved key always comes first, even when publik API is set up; **Remove
  search key** forgets it.
- **Cancel** sends nothing: "Plagiarism checks need publik API or a Brave Search API key
  (Settings → Providers)."

A local model cannot search the web, so choosing Local for rewrites does not turn this on.

### The report

While it searches, the popup says "Searching 3 of 8… (publik API)" or "Searching 3 of 8… (your
Brave Search API key)", with **Cancel**: no further search is sent, and what has finished is
shown.

The report shows your text with each searched sentence marked: a red underline for **Found on the
web**, an amber one for **Similar text**, none when nothing matched. Above it, one line sums up:
"Found on the web: 2 of 8 checked sentences · Similar text: 1". Click a marked sentence to list
its sources, strongest first: the page's title, its site, its date when the search gave one, and
the label, with three buttons:

- **Open** opens the page in your browser.
- **Copy link** puts its address on the clipboard.
- **Copy citation** puts a citation on the clipboard, in the style of the menu beside it: APA 7,
  MLA 9 or Chicago 18. Redpen remembers the style.

Below the sources, always: "Redpen compares your text with search result snippets and does not
open the pages. A match means the words appear on the web, not that they were copied. Check a
citation against the page before you use it." Redpen compares your phrase with the few lines of
text each search result shows; it never downloads a page. "Found on the web" means at least six
tenths of the phrase's three-word runs are in a result's text, "Similar text" at least three
tenths.

For a page titled "Coral reefs of the world" at `https://www.example.org/reefs/coral`, dated
2026-09-30 and looked up on 26 October 2026, the citations are:

| Style | Citation |
|---|---|
| APA 7 | Coral reefs of the world. (2026, September 30). example.org. https://www.example.org/reefs/coral |
| MLA 9 | "Coral reefs of the world." example.org, 30 Sept. 2026, www.example.org/reefs/coral. Accessed 26 Oct. 2026. |
| Chicago 18 | "Coral reefs of the world." example.org. September 30, 2026. https://www.example.org/reefs/coral. |

When the search gave no date, APA writes "(n.d.)" in its place, MLA leaves the date out, and
Chicago writes "Accessed October 26, 2026." in its place. A citation is built from the search result alone, so check the title and the date against
the page.

The last line says who searched and how much: "Searched with publik API · 8 searches · 82% of your
plan left", or "Searched with your Brave Search API key · 8 searches". Redpen remembers search
results as long as it remembers AI answers (Settings → Privacy), so checking the same text again
sends nothing.

### When a search fails

Redpen never repeats a search on publik API by itself. When something goes wrong the report keeps
what finished and says "Stopped after 2 of 8 searches", with the reason:

| What happened | The report says |
|---|---|
| publik needs a plan, or nothing is left on it | publik's own message, with its reasons, **Get a plan** (then **Try again** once the plan page closes) and **Use my own key**, which opens your Brave Search API key's section; when publik sends no plan page, one link (**Sign in with publik**, or **Add a plan or pack** once linked), and "Or use your own search key in Settings." |
| the search provider behind publik API failed for one sentence | "The search provider failed for this sentence; nothing was charged." The check goes on, and **Try again** searches only that sentence |
| publik API disconnected this computer | "publik API disconnected this computer." with **Reconnect** |
| publik API is busy, or did not answer | "publik API is busy; try again in a moment" or "publik API did not answer within 30 seconds. Try again.", with **Try again** |
| Brave Search refused your key | "Brave Search did not accept the key. Check it in Settings → Providers." |
| Brave Search answered with an error | "Brave Search answered 429. Try again later." (after two more tries) |
| no connection | "No connection. A plagiarism check needs a connection; checking still works." |

### On the command line

`redpen plagiarism --plan-only essay.txt` prints the plan and sends nothing: every sentence with
its place in the text, its word count and what will happen to it. For a file that holds the two
sentences "The harbour was quiet today. Two fishing boats waited beside the stone pier." (and
enough more to reach 40 words) the plan begins

```json
{"plan":{"sentences":[{"index":0,"start":0,"end":28,"words":5,"state":{"state":"too_short"}},{"index":1,"start":29,"end":76,"words":8,"state":{"state":"search","query":"\"Two fishing boats waited beside the stone pier\""}}
```

With a provider it prints the plan and the report:

```sh
REDPEN_SEARCH_KEY=... redpen plagiarism --provider own-key-env --style mla9 essay.txt
PUBLIK_API_KEY=... redpen plagiarism --provider publik-env essay.txt
```

`--style apa7`, `mla9` or `chicago18` adds a `citation` to each source (`--accessed 2026-10-26`
sets the access date; today otherwise). A text that is too short or too long prints
`{"error":{"kind":"TooFew","message":"…"}}` and exits with code 1.
