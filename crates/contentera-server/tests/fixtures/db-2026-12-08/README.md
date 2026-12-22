# Database of 8 December 2026

What the oldest public version (`3167860`, before the project was renamed) left behind: `main.sql` and `flex.sql` are
`pg_dump --inserts` of its two databases, without comments. `tests/upgrade.rs` starts the current server on them.

The data was made through that version's API and is all invented. The accounts, the tokens and the encryption key are
test values that also stand in `upgrade.rs`.

Never edit the dumps, not to make a test pass either: they stand for databases that people have. When a release
changes what is stored, add another directory with a dump of the release before it.
