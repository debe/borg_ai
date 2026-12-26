# Vectors

Word matching picks the lessons for the turn-end check and misses those that share no rare word with the
work: paraphrases, other languages, renamed identifiers. Vectors add up to `BORG_VECTOR_K` (10) of these; a
model still decides what applies. Nothing else uses them, and without model or index borg falls back to
words, so a turn never fails because of them.

They are on by default and need a model, fetched once, and an index per collective. `borg setup` makes both.

- `borg vectors`: the state for this directory's collective.
- `borg vectors --fetch`: downloads the model (about 490 MB, checked by sha256).
- `borg vectors --rebuild`: builds the index, needed only for lessons older than the model or after a change of model;
  otherwise it updates itself. `borg doctor` prints the exact command for each collective.
- `BORG_VECTORS=off` turns them off.

**Company network or offline:** `--fetch` uses `curl`, so its proxy variables and `CURL_CA_BUNDLE` apply.
`BORG_VECTOR_URL` points to a mirror, `file://` too, that serves `config.json`, `tokenizer.json` and
`model.safetensors` of the pinned revision unchanged. A colleague's model directory copied to
`~/.local/share/borg/models/potion-multilingual-128M` (or `BORG_VECTOR_MODEL`) works as well.
