# Signed updates

The client downloads an installer and runs it. GitHub's checksum shows that the file arrived as it
was published, but whoever can publish a release sets the checksum too. A signature closes that
gap: it is made with a key that only an approved run of the Release workflow can read, and a client
that trusts the key installs nothing else.

**State:** the mechanism is in place. It starts working once a public key is in
[`trusted-keys.txt`](../crates/faf-app/src/infra/client_update/signature/trusted-keys.txt). Until
then releases go out unsigned and clients take them as before.

## How it works

1. `prepare` checks that the private key in the `release` environment belongs to a key in
   `trusted-keys.txt`. If the list has a key and the secret does not fit, the run stops there.
2. The build jobs report the checksum of each installer they built.
3. `sign` asks the reviewers of the `release` environment once more, compares the installers in the
   draft with those checksums, and signs each one's version, name and checksum. The result is one
   more asset, `installer-signatures.txt`. An installer the run did not build stops the release.
4. `publish` compares the installers with those checksums once more, right before the release goes
   out: the Android and Linux beta builds can write to the draft until then.
5. The client reads that file before an update. An installer without a good signature by a trusted
   key is not kept and not run. The version is part of what is signed, so an old installer cannot be
   passed off as a new release.

The signature covers the installers the updater runs: `-setup.exe`, `.msi`, `.AppImage`, `.deb` and
`.rpm`. The APK has Android's own signature. A download by hand from the release page is not checked.

The parts: `scripts/installer-signatures.mjs`, the `sign` and `publish` jobs in `.github/workflows/release.yml`
and `crates/faf-app/src/infra/client_update/signature.rs`.

## Switching it on

A maintainer does this once, on their own computer.

1. Make two keys, one to use and one as a spare, in a folder outside the repository:

   ```powershell
   node scripts/installer-signatures.mjs new-key D:\keys\faf-client-signing.txt
   node scripts/installer-signatures.mjs new-key D:\keys\faf-client-signing-spare.txt
   ```

   Each command writes the private key to the file and prints the public key.
2. Store the first private key as a secret of the `release` environment. Not of the repository: any
   workflow on any branch could read it there.

   ```powershell
   Get-Content D:\keys\faf-client-signing.txt | gh secret set UPDATE_SIGNING_KEY --env release --repo FAForeverRustClient/FAForeverRustClient
   ```

3. Keep both files where the Android key is kept, for example in the maintainers' password manager,
   and delete them from the folder. Never send them in a chat or an issue.
4. Add both public keys to `trusted-keys.txt` in a pull request.

The next release is then signed. The clients players have today do not check it. From that release
on, every client does.

## Adding to a published release

Once releases are signed, publish a new version rather than run the workflow with
`allow_existing_tag`. That run replaces the installers of a release players already see, and their
new signatures only follow when `sign` is approved. Until then clients refuse the update. If it has
to be done, approve `sign` as soon as the builds are finished.

A failed Android build does not need it: "Re-run failed jobs" adds the APK and leaves the
installers and their signatures alone.

## Changing a key

- **The key in use is lost:** store the spare as `UPDATE_SIGNING_KEY`. Clients trust it already. Make
  a new spare and replace the lost key's line in `trusted-keys.txt`.
- **The key in use is stolen:** do the same, and publish the release as a required update. Clients
  trust the stolen key until they have installed a release without it in the list.
- **Both are lost:** clients that trust them cannot update by themselves any more. Players have to
  download the next installer by hand.

Take a key out of the list only when the release that does so is signed by another key in it, or
the clients before it cannot install that release.

## What it does not do

Windows still warns about an unknown publisher the first time an installer is run by hand. That
depends on a code signing certificate from a certificate authority, which is a separate matter.

A fork that publishes its own releases needs its own keys in `trusted-keys.txt`, or an empty list.
