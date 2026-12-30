# Publish a release of io-local

People who have no relay get io-local from the releases of the public repository. Lens takes the
newest one, checks its signature, and uses it for a first install and for updates.

## Once: make the signing key

The key stays on your own computer, outside the repository. Two commands:

```bash
mkdir -p -m 700 ~/.config/io-local && (umask 077; openssl genpkey -algorithm ed25519 -out ~/.config/io-local/release-key.pem)
openssl pkey -in ~/.config/io-local/release-key.pem -pubout -outform DER | tail -c 32 | base64
```

The first makes the private key. Keep a copy offline: without it you cannot sign, and whoever has it can
sign in your name. The second prints the public key. Put that line in `ReleaseKeys.all` in
`ios/Lens/OnPhone/Install/PublishedRelease.swift`, and give out a new Lens. Until then Lens fetches no
release.

To change the key, first give out a Lens that has both public keys. Remove the old one later.

## Each release

1. Run `io-local/build-candidate.sh`, update your own glasses with that build, and wear them for a while.
2. Make the files. `--min-lens` is the build number of the oldest Lens that may use the release (Lens,
   TestFlight). `--earlier` is the `release.json` of the release before; leave it out the first time.

   ```bash
   STOCK_ZIP=/path/to/the-stock-update.zip python3 io-local/tools/make_release.py \
       --key ~/.config/io-local/release-key.pem --min-lens 202612291500 \
       --notes "What is new" --earlier ~/io-local-releases/last/release.json --out ~/io-local-releases/new
   ```

   It stops if a file holds a private name or RayNeo's code, or if Lens would not build the audited
   package from the files. It takes the home folder out of the source paths in the firmware. So the
   published firmware differs from the build that you wore, in those texts and in its checksum only.
3. On GitHub, make a new release. Its tag is the one the tool prints, such as `io-local-261229.2155`. Lens
   finds the files by this tag, so it must be exact.
4. Attach these four files, with these names, and no others:

   - `io-local-mux.bin`
   - `io-local-payload.bin`
   - `release.json`
   - `release.json.sig`

5. Add the licence notices to the text of the release: a link to `NOTICE` and `LICENSE` in the repository.
6. Publish it as the latest release, not as a pre-release or a draft. The signature is over the exact
   bytes of `release.json`: do not edit it.
7. On a phone with no relay address, open Maintenance. It must show the new version.

Keep older releases on GitHub. Lens offers them under "Other versions". To take a bad release back, delete
it on GitHub. The one before it is then the latest. Lens does not offer it by itself to glasses that
already have the bad one, so publish a corrected build with a newer version.

**Never publish** the whole package (`io-local-dual-1.0.8.22.zip`, or what `--keep-package` writes),
`nuttx_ap.bin` or `bt_radio.bin`. They hold RayNeo's firmware.

## The address of RayNeo's file

Lens can download RayNeo's 1.0.8.22 file from RayNeo's own server. The address belongs in
`StockFile.rayNeoAddress` (`ios/Lens/OnPhone/Install/StockFile.swift`) and is empty now, so Lens offers only
"Choose the file". It must be the plain https address, with no sign-in, key or signature in it. Lens checks
the file against the hash that is built into it, whatever the address.

## Tests

```bash
python3 -B io-local/tools/test_make_release.py
./ios/InstallHarness/test.sh
./io-local/tools/test_lens_link.sh
```
