# Releasing Astreo

A release is made on purpose, never by a push. The workflow `Release` builds every package and
leaves a **draft**; nobody gets anything until you publish it.

## Once: the key of the updates

Installed copies only take a release whose `latest.json` is signed with your key. Make it on your
own computer, and keep it where you keep your passwords:

```sh
brew install minisign            # or your system's package manager
minisign -G -E -p astreo.pub -s astreo.key
```

`-E` asks for an Ed25519 key, which is the one Astreo checks. Minisign 2 makes another kind without
it, and older versions make this one and have no `-E`.

1. Add the second line of `astreo.pub` (it starts with `RW`) to `packaging/update.pub`, under the
   comments, and commit it. It is public. Until it is there, Astreo never looks for updates.
2. In the repository, under Settings → Environments → `release`, add the secrets
   `MINISIGN_SECRET_KEY` (the whole content of `astreo.key`) and `MINISIGN_PASSWORD`.
3. In that same environment, limit which branches and tags may use it to `main` and `v*`, and make
   yourself a required reviewer: then no other branch can read the secrets.

If the key is lost, installed copies stop updating and people have to install again by hand. If it
leaks, whoever has it and can publish a release can run code on those computers: put a new public
half in the program and release, signed with the old key one last time.

## Once, and only if you want it: signing for macOS

Without this the app is signed ad hoc: macOS says it can't check it, and the person has to allow
it in System Settings → Privacy & Security. It needs a paid Apple Developer account.

| Secret | What it is |
| --- | --- |
| `APPLE_CERTIFICATE` | A "Developer ID Application" certificate with its key, exported as `.p12`, in base64 (`base64 -i certificate.p12`) |
| `APPLE_CERTIFICATE_PASSWORD` | The password of that `.p12` |
| `APPLE_SIGN_IDENTITY` | Its name, as `Developer ID Application: Name (TEAMID)` |
| `APPLE_ID` | The account that notarizes |
| `APPLE_TEAM_ID` | Its team |
| `APPLE_APP_PASSWORD` | An app-specific password of that account |

The first three sign; the last three also notarize.

## Each release

1. Raise `version` in `Cargo.toml`, run `cargo check` so `Cargo.lock` follows, and merge it.
2. Push the tag `vX.Y.Z` on that commit, or run the workflow `Release` by hand.
3. Try the files of the draft.
4. Publish the draft, not marked as a pre-release. From then on installed copies find it, bring it
   in the background and run it the next time they start.

A published version can't be taken back from those who have it: to fix it, release a higher one.

## A PC with one command

The release also publishes `install.sh`, with the public key written into it:

```sh
curl -fsSL https://github.com/Ross-cripto/astreo/releases/latest/download/install.sh | sh
```

It checks the signature of `latest.json` with OpenSSL 3 and the SHA-256 of the tarball, installs it
for the person without `sudo`, and keeps it serving with a `systemd --user` service. Running it again
updates; `... | sh -s -- --remove` takes it away. Without a key there is no `install.sh`.

## Who updates itself

| Installed from | Updates itself |
| --- | --- |
| The `.dmg`, dragged to a folder | Yes |
| The one-line install, or the Linux tarball with `install.sh` or unpacked anywhere you can write | Yes |
| The `.deb` | No: whoever installed it does |
| A build of the source | No |

## Packaging on your computer

```sh
packaging/macos/bundle.sh                # target/dist/*.dmg and *.app.tar.gz
packaging/linux/package.sh               # target/dist/*.deb and *.tar.gz
cargo run -p astreo-ui --example icon -- packaging/icons   # only if the icon changes
```
