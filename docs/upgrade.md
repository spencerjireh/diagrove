# Upgrading, backing up and restoring Diagrove

This guide is for someone who runs a Diagrove server installed as described in
[install.md](install.md). It covers how versions are named, how to move to a newer
one, what to check afterwards, how to go back, and how to back up and restore your
data.

Read [Backups](#backups) first if you have not set any up: Diagrove does not back
anything up by itself.

## Versions and tags

- Releases are git tags of the form `vMAJOR.MINOR.PATCH` on the `main` branch, for
  example `v0.5.0`. List them, newest last, with:

  ```bash
  git tag --sort=version:refname
  ```

  The text after each tag name in `git tag -n1` says what the release brought.
- `main` is the development branch. It is expected to work, but it changes daily
  and has had less testing than a tag.
- The `prod` branch belongs to the maintainer's own deployment
  ([deploy.md](deploy.md)); ignore it.
- Diagrove is at version 0: releases may change behaviour, settings and the
  database without a compatibility promise. Read the tag message and the "Change
  log" at the end of [TRACKER.md](../TRACKER.md) for the release you move to.
- There are no published container images and no packaged binaries yet. A version
  is a commit of this repository, and you build the image from it.

A running server reports the commit it was built from (if the build was given one)
at `/version.json`:

```bash
curl -fsS http://localhost:8080/version.json
```

To see which commit your checkout is on, and the nearest tag:

```bash
git describe --tags --always
```

## Before you upgrade

1. **Take a backup** ([Backups](#backups)). An upgrade may change the database in
   a way the old version cannot read, and the only way back is then a restore.
2. Note the commit you are on now, so you can return to it:

   ```bash
   git rev-parse HEAD
   ```

3. See whether the new version changes the database. This lists the migration
   files added between your version and the one you are moving to (here from
   `v0.4.0` to `v0.5.0`); no output means none:

   ```bash
   git fetch --tags origin
   ```

   ```bash
   git diff --stat v0.4.0 v0.5.0 -- migrations
   ```

4. Compare the example settings file, in case settings were added or renamed:

   ```bash
   git diff v0.4.0 v0.5.0 -- .env.example docker-compose.yml
   ```

## Upgrading

Fetch the new version. To follow releases, check out the tag:

```bash
git fetch --tags origin
```

```bash
git checkout v0.5.0
```

(To follow `main` instead, use `git pull` on the `main` branch.)

Rebuild the image and restart:

```bash
SOURCE_COMMIT=$(git rev-parse HEAD) docker compose up -d --build
```

If you run the minimal install, name the services as you did when installing:

```bash
SOURCE_COMMIT=$(git rev-parse HEAD) docker compose up -d --build diagrove postgres
```

What happens:

- The build takes a few minutes; the running server keeps serving during it.
- Compose then replaces the `diagrove` container. Postgres, SeaweedFS and Valkey
  keep running unless their own definition changed. Expect a few seconds during
  which the site does not answer.
- When the old server is told to stop, it saves every document that is being
  edited live and closes the editing connections. Open editors reconnect to the
  new server by themselves.
- **Database migrations run automatically when the new server starts**, before it
  accepts any request. The migration files are compiled into the server. There is
  no separate migration command and no way to skip them. A failed migration stops
  the server with a `storage error` line in its log.

## What to check afterwards

1. The services are up and the server is healthy:

   ```bash
   docker compose ps
   ```

2. The server answers and reaches the database (prints `ok`):

   ```bash
   curl -fsS http://localhost:8080/healthz
   ```

3. It runs the commit you built:

   ```bash
   curl -fsS http://localhost:8080/version.json
   ```

4. The log shows a clean start: a `starting` line with the settings (secrets left
   out), a `storage` line, a `listening` line, and no `error` lines:

   ```bash
   docker compose logs --since 10m diagrove
   ```

5. In a browser, through your public address: the editor loads, you can sign in,
   open a document you had before, change it, and see the change still there after
   a reload. If two people open the same document, each sees the other's changes;
   this exercises the WebSocket path through your proxy.

The repository also has a scripted check of the public pages. It needs `bash` and
`curl`, and checks the health endpoint, the editor and viewer files, a sample
diagram, the provider list and that the API refuses a signed-out caller:

```bash
SMOKE_PROVIDERS=github deploy/smoke.sh https://diagrams.example.com --mode public
```

Set `SMOKE_PROVIDERS` to the comma-separated provider ids you have switched on.

## Rollback

Going back means building the older commit again:

```bash
git checkout <the commit or tag you noted>
```

```bash
SOURCE_COMMIT=$(git rev-parse HEAD) docker compose up -d --build
```

This works cleanly **only if the newer version did not add database migrations**.
The limits:

- Migrations only go forward. There are no "down" migrations, and the server
  cannot undo one.
- An older server checks the database when it starts. If it finds a migration it
  does not know (one applied by the newer version), it refuses to start and logs a
  `storage error` saying a migration was applied before but is missing. It will
  not run against a newer database.
- So after an upgrade that added migrations, the way back is: stop the stack,
  restore the database backup you took before the upgrade
  ([Restoring](#restoring)), then start the older version. Everything written
  since that backup is lost.
- Images are stored apart from the database and are never changed in place, so an
  image backup that is newer than the database backup is harmless.

If you only need the previous image back quickly and nothing in the database
changed, the rebuild is fast, because the build caches still hold most of the
older build.

## Backups

**Diagrove has no built-in backup or restore.** Nothing in the stack copies your
data anywhere, there is no backup command, and no scheduled job. Until that is
built, backing up is your job, with the standard tools below. Test a restore
before you rely on it.

A deleted document is deleted for good at once (there is no bin), and a deleted
account's documents are removed 30 days later. A backup is the only way to get
either back.

### What to back up

| What | Where it lives | How |
|---|---|---|
| Accounts, documents, version history, sharing, tokens, settings changed by an admin, the audit log | Postgres, on the `postgres-data` volume | `pg_dump` |
| Images placed in diagrams | The `seaweedfs-data` volume with the bundled SeaweedFS, or `images/` on the `diagrove-data` volume in the minimal install, or your own bucket | Copy the volume; or your storage provider's tools |
| Your `.env` file and any changes to `docker-compose.override.yml` | The host | Copy them somewhere safe; `.env` holds the secrets |

The `valkey-data` volume holds only rate-limit counters and needs no backup.

Documents refer to images by content hash. A database restored without its images
shows diagrams with broken pictures; images restored without the database are of
no use. Take both at about the same time, the database first.

### Backing up the database

This writes a compressed dump of the whole database to a file on the host, while
the server keeps running. Use your own `POSTGRES_USER` and `POSTGRES_DB` if you
changed them from `diagrove`:

```bash
docker compose exec -T postgres pg_dump -U diagrove -d diagrove -Fc > "diagrove-$(date +%F).dump"
```

A dump taken this way is consistent: it shows the database as it was at one
moment. For a backup you intend to roll back to, such as the one before an
upgrade, stop the server first. When it is told to stop, the server saves every
document that is being edited live, so nothing is in flight:

```bash
docker compose stop diagrove
```

```bash
docker compose exec -T postgres pg_dump -U diagrove -d diagrove -Fc > "diagrove-before-upgrade.dump"
```

```bash
docker compose start diagrove
```

### Backing up the images

Volumes are named `<project>_<volume>`, where the project is by default the name
of the directory that holds `docker-compose.yml`. List yours with:

```bash
docker volume ls
```

With the bundled SeaweedFS, stop it (image uploads and reads fail while it is
down; everything else keeps working), copy its volume into a tar file, and start
it again. Replace `diagrove_seaweedfs-data` with your volume's name:

```bash
docker compose stop seaweedfs
```

```bash
docker run --rm -v diagrove_seaweedfs-data:/from:ro -v "$PWD":/to alpine tar czf /to/diagrove-images-$(date +%F).tar.gz -C /from .
```

```bash
docker compose start seaweedfs
```

In the minimal install the images are files under `images/` on the
`diagrove-data` volume. They are only ever added or removed, never rewritten, so
they can be copied while the server runs:

```bash
docker run --rm -v diagrove_diagrove-data:/from:ro -v "$PWD":/to alpine tar czf /to/diagrove-images-$(date +%F).tar.gz -C /from .
```

Volume snapshots of your host or storage system work as well, as long as the
database and the images are captured close together.

Keep the files somewhere other than the server, and keep more than one generation.

### Restoring

Restoring replaces what the server has with what the backup holds. Do it on a
stopped server.

1. Use the same version of Diagrove that made the backup, or a newer one (a newer
   server migrates the restored database forward when it starts; an older one
   refuses it).
2. Stop the server, and keep Postgres running:

   ```bash
   docker compose stop diagrove
   ```

3. Replace the database with the dump. This drops the database, creates it empty
   and loads the dump:

   ```bash
   docker compose exec -T postgres dropdb -U diagrove --force diagrove
   ```

   ```bash
   docker compose exec -T postgres createdb -U diagrove diagrove
   ```

   ```bash
   docker compose exec -T postgres pg_restore -U diagrove -d diagrove --no-owner < diagrove-2027-01-31.dump
   ```

4. Restore the images into a **new, empty** volume; do not unpack a backup over
   a volume that already has data in it. With the bundled SeaweedFS: remove its
   container and its volume, let Compose create both again without starting the
   service, unpack the archive into the new volume, and start the service.
   Replace `diagrove_seaweedfs-data` with your volume's name. The second command
   deletes the current image data, so be sure you have the right volume and a
   good archive first:

   ```bash
   docker compose rm -sf seaweedfs
   ```

   ```bash
   docker volume rm diagrove_seaweedfs-data
   ```

   ```bash
   docker compose create seaweedfs
   ```

   ```bash
   docker run --rm -v diagrove_seaweedfs-data:/to -v "$PWD":/from:ro alpine tar xzf /from/diagrove-images-2027-01-31.tar.gz -C /to
   ```

   ```bash
   docker compose start seaweedfs
   ```

   In the minimal install the images are on the server's own volume, so the same
   five steps apply with the service `diagrove` and the volume
   `diagrove_diagrove-data`; leave out the last one, because the next step starts
   the server.

5. Start the server and check it as after an upgrade
   ([What to check afterwards](#what-to-check-afterwards)):

   ```bash
   docker compose start diagrove
   ```

### Restoring onto a new host

Install Diagrove on the new host as in [install.md](install.md), with your saved
`.env`, but do not start it yet. Then:

1. Build the image and create the containers and their empty volumes without
   starting anything:

   ```bash
   docker compose build
   ```

   ```bash
   docker compose create
   ```

2. Unpack the image archive into the new volume (`docker volume ls` shows its
   name):

   ```bash
   docker run --rm -v diagrove_seaweedfs-data:/to -v "$PWD":/from:ro alpine tar xzf /from/diagrove-images-2027-01-31.tar.gz -C /to
   ```

3. Start Postgres alone and load the dump with the three database commands of
   step 3 above:

   ```bash
   docker compose up -d postgres
   ```

4. Start everything:

   ```bash
   docker compose up -d
   ```

Sign-in sessions are stored in the database, so people who were signed in at the
time of the backup stay signed in. If the new host has a new address, change
`DIAGROVE_PUBLIC_URL` and the callback URLs registered with your sign-in
providers.

### What is not covered

- No point-in-time recovery: you can return only to the moment of a dump.
- No automatic schedule, retention or off-site copy: use your host's scheduler
  and storage for those.
- No check that a backup is complete or restorable: test it yourself.
- No per-document or per-account restore from a backup. The whole instance is
  restored. (Within the running server, each document has a version history that
  its editors can restore from, and a person can download all their documents as
  a zip; see [admin.md](admin.md#account-export-and-deletion).)
