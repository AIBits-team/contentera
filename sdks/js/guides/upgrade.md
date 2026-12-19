# Upgrade a pre-alpha installation

There is no stable release series yet. Rehearse each change on a restored copy before
letting a new server connect to a database you rely on.

## Record and back up

1. Record the current commit with `git rev-parse HEAD`, the image digest, configuration,
   enabled plugins and the SDK lockfile. Keep secrets in your secret store.
2. Review the generated changelog and the full Git diff between the two revisions.
   Check migrations, environment variables and permission changes.
3. Pause writes and background publishers. Back up each PostgreSQL database, including
   separate Flex storage if configured. Use a restricted backup directory and a
   PostgreSQL connection service configured for the intended database.

```sh
umask 077
pg_dump --dbname=service=contentera --format=custom --file=before-upgrade.dump
pg_restore --exit-on-error --no-owner --dbname=service=contentera_rehearsal before-upgrade.dump
```

Configure the second service to point to an empty, isolated database with the required
roles. Verify both targets before running these commands. Keep outbound integrations
disabled in rehearsal.

## Rehearse and deploy

Start one candidate server against the copy. Startup may apply migrations. Check logs,
sign in, compare collection and item counts, test a permitted read and a denied read,
then publish a test draft. Compare the live OpenAPI document with the old one and
regenerate SDK types before compiling consumers. Verify your rollback on the copy.

Schedule a maintenance window. Stop old nodes, take a final consistent backup, repeat
the tested upgrade and smoke checks, then bring up the remaining nodes and resume writes.

## Roll back

Stop the candidate nodes and preserve the failed database for diagnosis. Restore the
final backup into a fresh database, restore matching configuration and plugin versions,
then start the previous image against that restore. Verify permissions and counts before
reopening traffic. Reconcile any writes since the backup before switching over.
