# minimal-container-01
# Minimal filing submission for manifest construction

`submission.txt` is a complete, if tiny, SEC SGML submission: a `<SEC-HEADER>`
with the filing identity and one `<DOCUMENT>` block holding the inline member.
It is small enough to read end to end and still exercises the real ingestion
path — declared document count, document fields and `<TEXT>` retention — rather
than a header-only shortcut.

`member-a.html` is the same document body on its own, for readers who want to
look at the inline XBRL without the SGML around it.
