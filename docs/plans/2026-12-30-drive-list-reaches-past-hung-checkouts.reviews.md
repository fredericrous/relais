# Full reviews: drive list reaches past hung checkouts

## Full reviews (reference)
- Round 1: backend, lang:rust, tui, unix all approve-with-changes (78k/76 s, 64k/50 s, 47k/27 s, 56k/46 s); all 12 findings applied or covered.
- Round 2: backend and lang:rust approve-with-changes, tui and unix approve (49k/40 s, 63k/27 s, 22k/14 s, 46k/21 s); carried: name the caller and test call sites with a public `Gate` accessor; the read-path test must release the held read after a bounded wait, never hang; test the gate `for_open_files` builds, through the constructor it delegates to.
- Codex: approve-with-changes, one high (the two ceiling bounds contradict over 16 cores), applied.
- Backend on the final body: approve-with-changes, 33k/14 s; carried: the Picture's "at most 64" reads as the Behaviour rule.
