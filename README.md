# Refugium Studio

> [!CAUTION]
> **Do not use Refugium Studio or the wallet it shows. You can lose all your bitcoin.**
>
> This is unfinished alpha software. It has not been audited, it has known, unfixed defects, some of them in how it handles secrets, and more that
> nobody has found yet. File and card formats change without notice, and a backup made today may be unreadable tomorrow. There is no
> support and no promise that anything works.
>
> - Never enter a real seed phrase, private key or passphrase.
> - Never send real bitcoin to an address it shows.
> - Test seeds on signet or testnet only.
>
> The source is public so that it can be read, not so that it can be used. If you are looking for a wallet, please choose another one.

> **Not version 1 yet.** This software has not reached v1 and has not been
> formally released. Every version published so far is an early build, including
> those that GitHub or this page calls a release. Backward compatibility is not
> guaranteed: a later build may change commands, file formats and card formats,
> and may not read what an earlier one made. Nor is it guaranteed that the
> software and its downloads stay available.

Studio shows the wallet with sample data. A second window lets you edit a screen, compare it with the original and save the changes in a project. See the [Studio guide](studio/README.md) for commands, screenshots and work orders.

## Start on Linux

Use a desktop with X11 or XWayland, Git, Bash, Python 3.11 or later, rustup, pkg-config and the Fontconfig development files (`libfontconfig1-dev` on Ubuntu). Allow about 8 GB of memory for Studio, 24 GB to compile a changed wallet and at least 20 GB of free disk for builds and tests. Separate builds can use considerably more.

```sh
git clone https://github.com/bg002h/refugium-studio
cd refugium-studio
scripts/studio.sh
```

The first launch downloads the wallet commit in `wallet.pin` and builds Studio. To list screens from a terminal, run `scripts/studio.sh cli --project demo screens`. The hidden-display tools use the wallet's Nix flake.

## Where your edits live

Studio keeps a combined source repository, projects and builds in `~/.local/share/refugium-studio/{source,projects,builds}`. The source repository holds the saved history for every project. Keep it with your projects. Do not edit it or remove it when clearing build output. Use the older Studio and its original folders for old projects. This checkout starts with fresh folders.

Compiled files and the hidden display use `~/.cache/refugium-studio/{target,xvfb}`. Studio respects `XDG_DATA_HOME` and `XDG_CACHE_HOME`. Set absolute paths in `STUDIO_SOURCE`, `STUDIO_PROJECTS`, `STUDIO_BUILDS`, `STUDIO_TARGET` or `STUDIO_XVFB_DIR` to choose individual directories.

## Work on Studio

Edit this checkout. On launch, `scripts/studio-source.sh` lays Studio over the pinned wallet in a repository with no remote. It reuses the downloaded commit on subsequent starts. If the combined source has local edits, preserve them elsewhere before refreshing. Studio keeps the wallet's own zone check and checks for conflicting paths and different Miniscript revisions.

Run `scripts/studio-test.sh` with cargo-nextest installed. It accepts nextest options, for example `-E 'not binary(=drawn)'`. Tests use the disposable `.source/` repository and `.test-target/` folder. The preview app is a workspace member. Use `SLINT_LIVE_PREVIEW=1` for workspace builds and Clippy.

To try the latest wallet without changing the pin, run `scripts/studio-source.sh --pin newest --dry-run`. To update it, start with a clean checkout and use `scripts/studio-source.sh --pin newest` or give a full commit on the wallet's main branch. Review the screen manifest changes, `wallet.pin` and `studio/Cargo.lock`. Run the tests, try a project and check the wallet build before proposing the update.

## Licence

`MIT OR Apache-2.0 OR Unlicense`, at your choice. See `LICENSE-MIT`, `LICENSE-APACHE` and `UNLICENSE`.

The wallet and its assets come from the pinned repository and retain their own licences. Consult the licence files beside the fonts and third-party code there. Cargo dependencies have their own licences. A built program contains Slint, which has its own terms, including GPL-3.0 and Slint's licences.

## Name and shield

You may say that your work is "based on Refugium". A fork uses its own name, not Refugium's name or shield.
