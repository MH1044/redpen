# Module 08 references

Where the expected values of `tests/cases/08-dictionary-styles-and-languages/`,
`crates/redpen-core/tests/08_dictionary_styles_languages.rs` and `app/src/08-dictionary.test.ts`
come from. None of them was taken from Redpen's own output. Each case directory is named after the
acceptance test it covers (`t01-…` is test 1 of docs/modules/08-dictionary-styles-and-languages.md).

## Harper with a user dictionary (tests 1, 2 and 9)

The findings come from Harper's own command-line linter at the version Redpen pins, the reference
of module 01 (`tests/cases/01-harper-check/REFERENCE.md`): `harper-cli 3.0.0`, built from the Harper
repository at tag `v3.0.0`. Each text is written as UTF-8 with no trailing newline and run with

```sh
harper-cli lint --format json --dialect us \
  --user-dict-path <the dictionary, or a file that does not exist> \
  --file-dict-path <an empty folder> <text>.txt
```

`--user-dict-path` is Harper's own personal dictionary: one word per line, each loaded into a
`MutableDictionary` with default word metadata and merged after the curated dictionary, which is
what the spec's Design notes give `Checker::with_words`. For the runs with a dictionary the file
held exactly the words the case's `dictionary.txt` gives in the import format.

| Text | Dictionary | Reference lints (`kind`, characters, message, suggestions) |
|---|---|---|
| `Zorbleflax is here.` | none | Spelling 0–10, "Did you mean to spell `Zorbleflax` this way?", none |
| `Zorbleflax is here.` | `Zorbleflax` | none |
| `Zorbleflax met Quibblenork at the zorbleflax stall.` | none | Spelling 0–10 `Zorbleflax`, no suggestion; Spelling 15–26 `Quibblenork`, "Did you mean to spell `Quibblenork` this way?", `Quibbler`, `Quibblers`; Spelling 34–44 `zorbleflax`, "Did you mean to spell `zorbleflax` this way?", none |
| the same | `Zorbleflax` | Spelling 15–26 `Quibblenork` as above; Spelling 34–44 `zorbleflax`, "Did you mean `Zorbleflax`?", `Zorbleflax` |
| `Siobhán deployed Kubernetes with Redpen.` | none | Spelling 0–7 `Siobhán`, "Did you mean `Siphon`?", `Siphon`; Spelling 33–39 `Redpen`, "Did you mean to spell `Redpen` this way?", `Reopen`, `Redden`, `Repel` |
| the same | `Redpen`, `Siobhán`, `Kubernetes` | none |

The second run of the second text shows that a dictionary word is known exactly as written: the
lower-case `zorbleflax` is still a finding, and Harper now offers the dictionary's spelling for it.

`Zorbleflax is here.` gives the same single lint in all five dialects (`us`, `gb`, `au`, `ca`,
`in`). `Merci beaucoup, ami.` and `Le marché du village se tient chaque samedi.` each give lints in
every dialect (three and six), which is why a text whose language is not reliably known still shows
findings.

From the reference output to `expected.json`, as in module 01: `category` is the category table
applied to the kind (`Spelling` → `spelling`); `span.chars` is `char_start` and `char_end`, with
`bytes` and `utf16` the same boundaries in UTF-8 bytes and UTF-16 units (`Siobhán` is 7 characters
and 8 bytes); `id` is `{start}-{end}-{category}-{first 8 hex of SHA-256 of the span text}`
(`Zorbleflax` → `c84c1a8f`, `Quibblenork` → `419dd3e4`, `zorbleflax` → `ce20d062`, `Siobhán` →
`d67a755e`, `Redpen` → `c91b192a`, computed with Python's `hashlib`); `Replace with: “x”` becomes
`{"kind": "replace", "text": "x"}`.

| Case | Command | Expected |
|---|---|---|
| `t01-unknown-word` | `redpen check --dialect american input.txt` | row 1 |
| `t01-in-dictionary` | `… --dictionary dictionary.txt input.txt` | row 2 |
| `t01-two-unknown-words` | `redpen check --dialect american input.txt` | row 3 |
| `t01-one-of-two-in-dictionary` | `… --dictionary dictionary.txt input.txt` | row 4 |
| `t01-names` | `redpen check --dialect american input.txt` | row 5 |
| `t01-names-in-dictionary` | `… --dictionary dictionary.txt input.txt` | row 6 |

The dictionary file of `t01-names-in-dictionary` is in the import format on purpose: a comment, a
blank line, a line with spaces around its word, `Redpen` twice and the two-word line `red pen`. By
the import rules it holds exactly `Redpen`, `Siobhán` and `Kubernetes`.

The two findings the core test names from module 01 are that module's reference: `I went to teh
store yesterday.` (`10-13-spelling-57a49948`) and `She will recieve an book tomorrow.`
(`9-16-spelling-02f6c95a`, `17-19-grammar-ea325d76`).

## Import and export (tests 3, 4 and 9)

True by the spec's rules. The import of test 3 has seven lines: three new words, `Redpen` again
(skipped), `red pen` (skipped), a blank line and `# note` (both counted nowhere), so 3 added and 2
skipped. Export sorts by the lower-cased term and then by the term: `kubernetes` < `redpen` <
`siobhán`, and in the second fixture `Apple` < `apple` and `Banana` < `banana` because an
upper-case ASCII letter comes before its lower-case one. The file fixtures are the example of
docs/ARCHITECTURE.md §4, with fields no version of Redpen writes (`note`, `synced`, `tags`,
`groups`) standing for unknown ones.

The day entries carry is `2026-09-21`, the UTC day of the fixed instant 1,790,000,000,000 ms used
since module 02.

## Request bodies with a style (tests 5 and 6)

docs/PUBLIK-INTEGRATION.md §6 gives the `{style}` values:

| Preset | `--style` | Cache name | `{style}` |
|---|---|---|---|
| Own | `own` | `own` | `Keep the author's own style.` |
| Plain English | `plain-english` | `plain_english` | `Plain English: short sentences, everyday words, active voice, no jargon.` |
| Academic | `academic` | `academic` | `Academic: precise and formal, no contractions, hedged only where the text hedges.` |
| Business | `business` | `business` | `Business: concise and courteous, the request or decision first, no filler.` |

Each `t05-prompt-<action>-<style>` case is module 04's `t01-prompt-<action>` case (the §6 body,
see `tests/cases/04-rewrite-engine/REFERENCE.md`) with `--style <style>` added to the command and,
in the system content, `Style: Keep the author's own style.` replaced by `Style: ` and the preset's
value. Nothing else in the body changes: a preset is the value of a placeholder. That is 5 actions
× 3 presets = 15 cases, plus:

- `t05-prompt-clearer-own`: `--style own` gives module 04's body unchanged.
- `t05-prompt-clearer-plain-underscore`: `--style plain_english`, the cache name, gives the same
  body as `plain-english`.
- `t05-prompt-fix-grammar-<style>` (four cases): Fix grammar's prompt has no `{style}`, so each is
  module 04's `t01-prompt-fix-grammar` body unchanged.

The cache key is K of docs/ARCHITECTURE.md §4 (SHA-256 of the canonical `{provider, model, prompt,
prompt_version, input}`); the core test computes it from the request's cache input and checks that
the four presets give four keys. Fix grammar's key for `Their going to the libary.` stays the K of
`tests/cases/03-publik/REFERENCE.md`.

## Languages (test 7)

A reference run of `whatlang` 0.18.0 (`whatlang::detect`, the version in `Cargo.lock`) on the
fixtures, each written for this repository (CC0):

| Text | Characters | Language | `is_reliable()` |
|---|---|---|---|
| `Le marché du village se tient chaque samedi matin sur la place de l'église. Les habitants y achètent des légumes, du fromage et du pain frais, puis prennent un café ensemble avant de rentrer chez eux.` | 200 | French | true |
| `The village market is held every Saturday morning in the church square. People buy vegetables, cheese and fresh bread there, and then they have a coffee together before going home.` | 180 | English | true |
| `Le marché du village se tient chaque samedi.` | 44 | French | false |

So the first is `standard French`, an English answer to it is a change of language ("The answer is
in English, but your text is in French.", the sentence of docs/PUBLIK-INTEGRATION.md §6.1 step 4),
and the third, although over 40 characters, keeps the dialect's name because the guess is not
reliable. `Merci beaucoup, ami.` has 20 characters and is never judged. The 40 paragraphs of
`tests/cases/04-rewrite-engine/languages.jsonl` are detected as their own language, reliably
(module 04's reference run), which the core test uses for the other six languages.

| Case | Command | Expected |
|---|---|---|
| `t07-prompt-clearer-french` | `redpen prompt --action clearer --dialect british input.txt` | §6.2 body with `Use standard French spelling.` and the paragraph as `{text}` |
| `t07-prompt-clearer-french-american` | the same with `--dialect american` | the same body: the language replaces the dialect |
| `t07-prompt-clearer-french-business` | the same with `--style business` | that body with the Business value |
| `t07-prompt-fix-grammar-french` | `redpen prompt --action fix-grammar --dialect british input.txt` | §6.1 body with `Use standard French spelling and punctuation.` |
| `t07-prompt-clearer-short-french` | `redpen prompt --action clearer --dialect british input.txt` on the 44-character text | §6.2 body with `Use British English spelling.` |

The paragraph has 36 words, so `max_tokens` is `clamp(2 × 36 + 100, 256, 4096)` = 256, as for the
§6 examples. It holds nothing redaction matches. The input files have no trailing newline.

## The interface (test 8, and the interface halves of tests 2 and 7)

The reducer's events and effects are the spec's Design notes: `{type: 'style', style}` in the
result view gives the `rewrite` effect for the same action with that `style` and `variant` 0;
Another version keeps the style; after Fix grammar the event does nothing; `{type:
'add-to-dictionary', finding_id}` gives `{call: 'add_to_dictionary', args: {session_id,
finding_id}}`, answered as `fix-applied`. The sessions in the fixtures hold the reference findings
above; the outcomes are hand-written, and each diff joins back into both of its texts.
