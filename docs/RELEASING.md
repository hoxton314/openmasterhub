# Releasing

Releases are built by `.github/workflows/release.yml` when a `v*` tag is pushed:

- **Linux:** a tarball, published to the AUR as
  [`openmasterhub-bin`](https://aur.archlinux.org/packages/openmasterhub-bin)
- **Windows:** an NSIS installer (`OpenMasterHUB_<ver>_x64-setup.exe`) with the app and the bundled
  service. It installs per user, starts the service at login and asks for no admin rights.
- **macOS:** a DMG for Apple silicon (`OpenMasterHUB_<ver>_aarch64.dmg`) with the app and the
  bundled service, signed ad hoc only (no Developer ID yet; see `docs/MACOS.md`).

Nothing is published before a manual approval.

## Cutting a release

1. Bump `version` in the root `Cargo.toml` (`[workspace.package]`), run `cargo build` so
   `Cargo.lock` follows, and merge that to `main`.
2. Tag and push:
   ```sh
   git tag v0.2.0 && git push origin v0.2.0
   ```
3. The **build** job runs on Arch Linux:
   - It checks that the tag matches the Cargo version.
   - It runs clippy and the tests.
   - It builds the release binaries and stages `openmasterhub-<ver>-x86_64.tar.gz`.
   - It renders the AUR `PKGBUILD` with the real sha256 and **builds the package with makepkg**.
   - It uploads the tarball to a **draft** GitHub release.
   In parallel, the **windows** job builds the service and the app on `windows-latest` and uploads
   the installer to the same draft (`.github/workflows/build-windows.yml`), and the **macos** job
   builds the DMG on `macos-latest` (`.github/workflows/build-macos.yml`). The publish job waits
   for both.
4. Check the draft release, then open the workflow run in *Actions*. The **publish** job waits
   for approval of the `aur` environment, so click **Review deployments → Approve**. It then:
   - publishes the GitHub release
   - verifies the public tarball against the PKGBUILD checksum
   - pushes `PKGBUILD`, `.SRCINFO` and `openmasterhub.install` to the AUR

If the build fails, fix it, delete the tag and draft release, and tag again. Nothing reaches
the AUR or the public release page before the approval.

## Pre-releases

A version with a suffix (`0.7.0-beta.1`, `0.7.0-rc.2`) goes through the same steps, so bump
`Cargo.toml` to it and push the tag `v0.7.0-beta.1`. The workflow then:

- marks the GitHub release as a **pre-release** and does not make it the latest, so the
  release page and links to the latest release keep pointing at the last stable version;
- builds the Linux tarball, the Windows installer and the macOS DMG as usual;
- skips the AUR package (makepkg does not allow `-` in `pkgver`, and AUR users should only get
  stable releases).

The publish job still waits for the `aur` approval before the pre-release becomes public.

## One-time setup

- Environment `aur` (Settings → Environments) with **Required reviewers** set to the
  maintainer and a deployment rule allowing only `v*` tags. This already exists. Without the
  protection rule the publish job would run without waiting.
- AUR credentials as **secrets of the `aur` environment**, so only the approved job can read
  them (the same values as git-twig's repository secrets):
  ```sh
  gh secret set AUR_USERNAME        --env aur -R hoxton314/openmasterhub
  gh secret set AUR_EMAIL           --env aur -R hoxton314/openmasterhub
  gh secret set AUR_SSH_PRIVATE_KEY --env aur -R hoxton314/openmasterhub < ~/.ssh/aur
  ```
  The key's public half must be registered in the AUR account. The first push creates the
  `openmasterhub-bin` package.

## Testing the packaging locally (Arch)

```sh
cargo build --release
.github/scripts/stage-release.sh 0.1.0 target /tmp/release
.github/scripts/test-pkgbuild.sh /tmp/release 0.1.0
```

## Windows installer without a release

Run **Actions → Build Windows installer → Run workflow** (also runs on pull requests that
touch the app or the service) and download the `windows-installer` artifact. The installer is
not code-signed yet, so SmartScreen warns on first run (*More info → Run anyway*).

## macOS DMG without a release

Run **Actions → Build macOS app → Run workflow** (also runs on pull requests that touch the app
or the service) and download the `macos-dmg` artifact. It is not notarised, so macOS refuses it
until you choose **Open Anyway** in System Settings › Privacy & Security (`docs/MACOS.md`).
