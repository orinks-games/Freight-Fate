# Release channels and sealed careers

Choose the update channel under Settings, Updates. Stable follows stable releases. Beta offers newer betas and stable releases, including for players with a legacy `dev` preference. Alpha offers only newer alphas until the player switches channels. All offers must pass the signature, game, platform and version checks. Older copies can still use the separately signed `dev` manifests published with each beta.

Earlier alphas also offered newer betas. A player who accepted one keeps their Alpha preference. Publish a soundscape alpha with a newer update version than that beta so those players can return without a downgrade.

## Branch builds

For a soundscape alpha, run the snapshot workflow from `feat/soundscape` and select Alpha. The workflow on that branch defaults to `feat/soundscape` for Alpha and `dev` for Beta. The branch override is optional. Check the workflow ref as well as the source branch as older workflow versions can default to a different branch.

Hearken's `update-source` action validates the channel mapping and branch name. The prepare job pins the selected source commit for all platforms. Pushes to `dev` and the nightly fallback can publish Beta prereleases. Alpha uses separate timestamped tags. Only stable releases use GitHub's Latest slot. The updater installs signed release archives.

Before publishing alpha, integrate this updater, packaging code and the identical workflow into the chosen source branch. The workflow's existing stale-file check enforces this. Use a dry run first. Set the source branch workspace version to its intended upcoming release line (for example, 2.0.0) before publishing alpha. An alpha built with an older package version will not be offered over newer stable or beta versions. Selecting a channel does not migrate careers between incompatible release lines or permit a version downgrade.

## Local save sealing

The profile save path wraps the existing compressed, HMAC-signed container in Hearken's authenticated encryption. Legacy careers retain their existing integrity checks before migration. Migration preserves a plain-backup copy. A witness prevents a plain replacement being accepted after a slot was sealed. Locked or forged files are left intact; use the released game or a verified cloud restore to recover.

Cloud upload content and driver-board validation remain portable profile JSON. Server signatures are verified before restoring; the restored profile is locally signed and sealed. Local sealing is not proof of honest play and does not replace server-side validation.

## Activation and key recovery

Freight Fate now has a persistent seal-id and repository secret configured. The key is backed up in Dropbox under `Hearken key backup/seal-keys/freight-fate.key`; retain it for future releases.

For a new game only, run `cargo tools seal-key --new` once with owner approval. Back up the generated private key securely, record only its printed seal-id under workspace.metadata.release, and provision the file's contents as the repository HEARKEN_SEAL_KEY secret. Never commit or log the key. Desktop and iOS release packaging checks its ID before compiling; a missing or different key fails the build once seal-id is configured. Without seal-id, packaging deliberately remains unsealed.

Retain the same key for every platform and release channel. A new key cannot read existing sealed careers. Developer builds do not seal and refuse to overwrite sealed careers. Cloud backups remain the supported cross-device restore path. Older released versions cannot open the new sealed format; preserve migration backups when testing rollback.

The pinned seal crate is vendored with a filename-policy extension for existing careers containing spaces and Unicode. Its format and cryptography are unchanged; see `vendor/hearken-seal/README.md` for provenance and removal guidance.
