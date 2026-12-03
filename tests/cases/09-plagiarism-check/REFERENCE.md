# Module 09 references

Where the expected values of `tests/cases/09-plagiarism-check/`,
`crates/redpen-core/tests/09_plagiarism.rs` and `app/src/state/09-plagiarism.test.ts` come from.
None of them was taken from Redpen's own output: every query, state, label, strength and citation
below was worked out by hand from the rules of docs/modules/09-plagiarism-check.md, and every text
is written for this repository (CC0), with invented pages on the reserved example domains. The
one exception is `corpus/`, the paid gate's essays, whose quoted sentences come from the
public-domain works its own README names.

## Sources

- **The spec**: every message, the thresholds, the selection formula and the citation table of
  Scope 8.
- **Unicode UAX #29**: sentence boundaries (a full stop, optional closing marks, a space, then a
  capital letter ends a sentence; a full stop followed directly by a lower-case letter, as in
  `example.com`, does not) and word boundaries (`ana@example.com` is the two words `ana` and
  `example.com`, because `@` joins nothing and a full stop between letters does; a run of digits
  is one word). The fixtures use plain words without hyphens or apostrophes so that every count
  below can be checked by eye.
- **FIPS 180-4**: SHA-256, computed with `sha256sum` over the exact strings given below (written
  with `printf '%s'`, so there is no trailing newline).
- **Module 03's hand-written publik answers** (`tests/cases/03-publik/*.fake.json`) for the error
  responses, and **module 04's redaction corpus** (`tests/cases/04-rewrite-engine/redaction.jsonl`)
  for the redaction spans.

## Conventions the golden files fix

- A sentence's `start` and `end` are byte offsets of the sentence itself, without the white space
  between it and its neighbours, so the underline of Scope 7 never runs under a space. The tests
  in the code compare the trimmed span, so they hold either way; only the golden files pin it.
- A sentence's `state` is the tagged object of the Design notes, nested under the key `state`:
  `"state": {"state": "search", "query": "\"…\""}`.
- `result_id` counts through the whole report in the order the sources are listed (`p1`, `p2`, …),
  so `copy_citation {session_id, result_id, style}` names one source.
- A source's `site` and `age` are the search result's own; only a citation removes the leading
  `www.` and reads the date.
- On the command line the fake provider answers as publik API (`POST /search`, `provider`
  `"publik"`), and the footer has no balance part, which only the app knows:
  `Searched with publik API · 8 searches · $0.08`.
- Values that are absent are `null` (`label`, `failed`, `age`, `stopped_after`, `stop`).

## Request hashes of `t07-two-found-one-similar/recording.json`

`request_sha256` is SHA-256 of `POST /search\n` followed by the canonical body
`{"count":5,"q":"\"<phrase>\""}`. For the first phrase the hashed string is

```
POST /search
{"count":5,"q":"\"Coral reefs grow slowly in warm shallow water near the coast\""}
```

| Sentence | Phrase | SHA-256 |
|---|---|---|
| 0 | Coral reefs grow slowly in warm shallow water near the coast | `90a257674b1ec707ab8943cfd81f0a551fd5633a8a02b58df668a440a635c5f8` |
| 1 | A single reef can shelter thousands of different fish species | `0e75d85d680de8400868f69ecabbe21cc98e870fda5a5c3379edd5fdbd20aedf` |
| 2 | Storms break the fragile branches and scatter them across the lagoon | `106759af669054aa3dfde3589b630c24313efefe6694d8985fbac6b461b9f99f` |
| 3 | Divers measured the damaged sections every spring for eleven years | `760b1431e373e9eba69c20599d3cfd4b527f5a4781ae0a76187dd83fab836a7f` |
| 4 | Warmer seasons bleach the coral and leave pale skeletons behind | `79b457ed57e7a379328772bc6b6c951b8e11fe7674d650cee75cbf3a1eec48b9` |
| 5 | Local fishing crews agreed to rest the northern banks each winter | `13d08800e8fd49f461a558d7cb197654a9b394659501cd86a283f5c6c442eb62` |
| 6 | Young coral settled on the cleared rock within three seasons | `c1ec19c7276e4a7766659dfa1b4dcbe2bef746fccda5d407e60c3e1dc1c9ae7b` |
| 7 | The survey team published its tables for anyone to check | `03291e0ee6255b3dcf0994fe23fdb0dd7e314fff67f42c7bdab8b8ab8fd9c4c6` |

Each entry is hand-written and charges one cent (`charge_micros` 10000, the example of
docs/PUBLIK-CONTRACT.md §6a).

## The cases

### t01: the limits (bullet 1)

`t01-too-few/input.txt` has 12 + 11 = 23 words; `t01-too-many/input.txt` has 151 lines of the
same 12-word sentence, 151 × 12 = 1,812 words. The messages are Scope 1's own examples. The
command line prints `{"error": {"kind", "message"}}` and exits 1 (Design notes).

### t02: sentence states (bullet 2)

| Sentence | Words | State |
|---|---|---|
| The harbour was quiet today. | 5 | `too_short` (fewer than 8) |
| Two fishing boats waited beside the stone pier. | 8 | `search`; L = min(12, 8) = 8, so the one window is the sentence |
| We saw in the end that seventeen … tides were calm. | 20 | `search`, the window worked out under t03 |
| Remember “the river keeps its own slow patient counsel always”. | 10 | `quoted`: 9 of its 10 words are between the marks, 90% |

5 + 8 + 20 + 10 = 43 words, so the selection passes the lower limit.

### t03: the phrase (bullet 3)

**The 20-word sentence.** Its words, numbered from 0, with the long ones (6 characters or more)
in capitals:

```
0 We  1 saw  2 in  3 the  4 end  5 that  6 SEVENTEEN  7 NORTHERN  8 HARBOURS  9 THROUGH
10 SEVERAL  11 WINTERS  12 QUIETLY  13 GATHERED  14 REMARKABLE  15 MERCHANTS  16 BECAUSE
17 tides  18 were  19 calm
```

L = 12, so there are nine windows, starting at words 0 to 8. Their scores (long words inside):

| Start | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 |
|---|---|---|---|---|---|---|---|---|---|
| Score | 6 | 7 | 8 | 9 | 10 | 11 | 11 | 10 | 9 |

Windows 5 and 6 tie at 11; the earlier wins: `that seventeen northern harbours through several
winters quietly gathered remarkable merchants because`.

**The sentence with an address.** 24 words; `ana` is word 12 and `example.com` word 13. A window
starting at s covers words s to s + 11, so it overlaps the address for every s from 1 to 12; only
the window at 0 is a candidate: `We had to ask if you can send the new list to` (score 0).
Without the rule the window at 12 would win with 11 long words (`example.com before Thursday
morning because several northern customers requested corrected invoices`), so the case fails if
the redaction spans are ignored.

**The sentence with a number.** 15 words with `123456789` (9 digits, a number to the redaction
detector: module 04's corpus line r10) as word 8. The four windows start at 0 to 3 and each
covers word 8, so there is no candidate: `private_details`.

### t04: eight of twenty-three (bullet 4)

23 sentences of the pattern `The <noun> near the old harbour was painted bright <colour> again.`:
11 words each, so each one's only window is the sentence. The searched indices are the spec's
own, round(i × 22 / 7) for i = 0 to 7: 0, 3.14 → 3, 6.29 → 6, 9.43 → 9, 12.57 → 13, 15.71 → 16,
18.86 → 19, 22. The other 15 are `not_selected`, and `not_searched` is 15.

The code tests add nine sentences, round(i × 8 / 7): 0, 1.14 → 1, 2.29 → 2, 3.43 → 3, 4.57 → 5,
5.71 → 6, 6.86 → 7, 8, which leaves index 4.

### t07: two found, one similar (bullet 7), and t08: citations (bullet 8)

Eight sentences of 10 or 11 words, each its own phrase. Strength is shared word 3-grams over the
query's, as an integer per mille (shared × 1000 / total, rounded down). A query of 11 words has
9 word 3-grams, one of 10 words has 8.

| Sentence | Result (in search order) | Words shared, in a row | 3-grams | Per mille | Shown as |
|---|---|---|---|---|---|
| 0 | ocean.example.net | `reefs grow slowly in warm` (5) | 3 of 9 | 333 | Similar text |
| 0 | ferry.example.com | none | 0 of 9 | 0 | not shown |
| 0 | www.example.org | the whole phrase, inside `<strong>` tags (11) | 9 of 9 | 1000 | Found on the web |
| 1 | museum.example.org | none | 0 of 8 | 0 | not shown |
| 2 | weather.example.com | `the fragile branches and scatter them` (6) | 4 of 9 | 444 | Similar text |
| 4 | www.reefwatch.example | `seasons bleach the coral and leave pale` (7) | 5 of 8 | 625 | Found on the web |

Sentences 3, 5, 6 and 7 get no results. Sentence 0 takes the label of its strongest result and
lists the strongest first, so the summary is `Found on the web: 2 of 8 checked sentences ·
Similar text: 1`, and eight searches at one cent make `charge_micros` 80000.

The citations of `t08-citations-*` follow the patterns of Scope 8's table with an access date of
2026-10-26. `www.example.org` and `www.reefwatch.example` lose their `www.`; the ages
`2026-09-30` and `2025-03-04` are ISO dates and give `September 30, 2026` / `2026, September 30`
/ `30 Sept. 2026` and `March 4, 2025` / `2025, March 4` / `4 Mar. 2025` (a day has no leading
zero in any of the three guides); `3 days ago` and a missing age are no published date; the title
`How fast do reefs grow?` gets no added full stop.

## Fixtures in the code tests

- `words(n)`: n words in sentences of seven, so the count is exact and no sentence is searchable.
- The harbour sentences are t04's, by index; `copy_of(i)` is a result whose snippet holds
  sentence i whole (strength 1000).
- The 12-word sentence `Silver herring crowded the narrow channel before every autumn storm
  reached land.` has 10 word 3-grams, so k words shared in a row give (k − 2) × 100 per mille:
  4 words → 200 (not shown), 5 → 300 (Similar text), 7 → 500 (Similar text), 8 → 600 (Found on the
  web). Two results at 600 are listed in search order.
- The query over 400 characters: twelve words of 40 letters are 12 × 40 + 11 spaces + 2 quotes =
  493 characters; dropping words from the end, ten are 411 and nine are 370, so nine remain.
- The search cache key is SHA-256 of the canonical JSON
  `{"input":{"count":5,"q":"\"<phrase>\""},"model":"search","prompt":"search","prompt_version":1,"provider":"publik"}`,
  computed in the test with SHA-256 over that literal string.
- The clock reads 2026-10-26T12:00:00Z: 1,767,225,600 s at 2026-01-01T00:00:00Z plus 298 days and
  12 hours is 1,793,016,000 s.
- A stopped check's summary is the Design notes' `Stopped after N of M searches`, then ` · ` and
  the usual summary over the N searches that finished.
- Brave's request is matched whether a space in `q` is sent as `%20` or as `+`; the tests read
  the query string back and compare the decoded phrase.
