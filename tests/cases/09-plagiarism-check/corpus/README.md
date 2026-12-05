# The plagiarism gate's corpus

`essays.jsonl` is what `scripts/gates.sh eval-plagiarism` checks (docs/TESTING.md §4,
docs/modules/09-plagiarism-check.md Scope 14). The gate spends money (at most 10 × 8 searches,
$0.80 on publik API) and is the maintainer's to run; the normal test suite only reads this file
and plans each essay, which sends nothing.

## Format

One essay a line: `{"id": "e01", "sentences": [{"text": "…", "copied": true}, …]}`. The essay
that is checked is its sentences joined by single spaces.

- `"copied": true`: the sentence is quoted word for word from the public-domain work named
  below, with the spelling, capitals and punctuation of the edition named. The gate expects at
  least 80% of these to be labelled Found on the web or Similar text.
- `"copied": false`: the sentence was written for this repository (CC0) and quotes nothing. The
  gate expects at most 10% of these to be labelled at all.

Every essay has eight sentences, four of each kind, and every sentence has at least eight words,
is not inside quotation marks and holds nothing the redaction detector would match, so a check
plans exactly eight searches an essay: 80 searches, 40 on quoted sentences and 40 on original
ones.

## Sources

Each essay quotes one work. The Project Gutenberg texts are of works whose authors died more
than a century ago; the Constitution is a work of the United States and in the public domain.
The ebook number is Project Gutenberg's (`https://www.gutenberg.org/ebooks/<number>`).

| Essay | Work quoted | Author, first published | Text used |
|---|---|---|---|
| e01 | On the Origin of Species, chapters 3 and 14 | Charles Darwin, 1859 | Project Gutenberg ebook 1228 (the first edition) |
| e02 | Pride and Prejudice, chapters 1, 5 and 24 | Jane Austen, 1813 | Project Gutenberg ebook 1342 |
| e03 | Moby-Dick; or, The Whale, chapters 1 and 12 | Herman Melville, 1851 | Project Gutenberg ebook 2701 |
| e04 | A Tale of Two Cities, book 1 chapters 3 and 5, book 3 chapter 15 | Charles Dickens, 1859 | Project Gutenberg ebook 98 |
| e05 | Walden, "Economy", "Where I Lived, and What I Lived For" and "Conclusion" | Henry David Thoreau, 1854 | Project Gutenberg ebook 205 |
| e06 | Frankenstein; or, The Modern Prometheus, chapters 5 and 23 | Mary Shelley, 1818 | Project Gutenberg ebook 84 (Shelley's revised text of 1831) |
| e07 | An Inquiry into the Nature and Causes of the Wealth of Nations, book 1 chapters 1, 2, 5 and 10 | Adam Smith, 1776 | Project Gutenberg ebook 3300 |
| e08 | On Liberty, chapters 1, 2 and 3 | John Stuart Mill, 1859 | Project Gutenberg ebook 34901 |
| e09 | "Self-Reliance", in Essays: First Series | Ralph Waldo Emerson, 1841 | Project Gutenberg ebook 2944 |
| e10 | The Constitution of the United States, the Preamble and Articles I, III and IV | 1787 | The National Archives' transcription, `https://www.archives.gov/founding-docs/constitution-transcript` |

Three quoted sentences are spoken by a character or a narrator inside quotation marks in the
source (two in e02, the last of e04); they are given here without the marks around the speech,
because a sentence inside quotation marks is reported as "Quoted, not checked" and never
searched.

The four sentences of e10 were compared with the National Archives' transcription on 2026-12-03
and match it exactly. The 36 quoted sentences of e01 to e09 were compared with the Project
Gutenberg plain-text files (`https://www.gutenberg.org/cache/epub/<number>/pg<number>.txt`) on
2026-12-05: each occurs exactly once in its book, character for character once line breaks are
read as spaces, curly apostrophes and dashes included, and each starts and ends where a sentence
of the source does.

## Changing it

Keep ten essays, each between 40 and 1,500 words, so the cost the gate states holds; a test in
`crates/redpen-cli/src/cmd/eval_plagiarism.rs` reads this file and fails otherwise. A new quoted
sentence is copied from a public-domain text, checked against it word for word, and its source
added to the table above. No sentence comes from a work still in copyright.
