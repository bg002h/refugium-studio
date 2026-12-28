# Refugium Studio

**Warning: alpha software. It has not been audited. Do not use it with real
funds or real seeds. Use test seeds and signet only.**

> **Not version 1 yet.** This software has not reached v1 and has not been
> formally released. Every version published so far is an early build, including
> those that GitHub or this page calls a release. Backward compatibility is not
> guaranteed: a later build may change commands, file formats and card formats,
> and may not read what an earlier one made. Nor is it guaranteed that the
> software and its downloads stay available.

Refugium Studio is a design tool for the Refugium wallet. It shows the wallet's
window with made-up sample data, and a second window beside it in which you
change what you see. Every change is made in real source, in a project of its
own. It is based on Refugium.

## What builds today

This repository is a snapshot of work done elsewhere. The engine and the window
build on their own; using them needs the wallet's source.

- The engine (`studio/engine`, the `mr-studio` command) and the Studio window
  (`studio/window`) build:

      cd studio
      cargo build --locked

  `rust-toolchain.toml` pins Rust 1.92.0.
- Without the wallet's source the window does not open: it prints that the
  folder "is not a copy of the wallet source" and stops.
- The preview app (`studio/app`) is not a member of the workspace here. It
  needs crates of the Refugium wallet.
- Many tests need the wallet's source and fail without it.

The files under `crates/mr-gui-ui/ui` and `design/assets` are copies from the
Refugium wallet; the window's build needs them.

Running the window, building the preview app and running those tests need the
source of the Refugium wallet (<https://github.com/bg002h/refugium-wallet>),
which in turn needs a repository that is not public, so outsiders cannot do
that today.

`studio/README.md` describes Studio as it is used inside the wallet's source
tree. The `scripts/` it names are not part of this repository.

## Licence

`MIT OR Apache-2.0 OR Unlicense`, at your choice. See `LICENSE-MIT`,
`LICENSE-APACHE` and `UNLICENSE`.

Some parts are under other terms:

- `third_party/accesskit_atspi_common` is a modified copy of a crate from the
  AccessKit project, under `MIT OR Apache-2.0`. It contains code derived from
  Chromium, under the licence in its `LICENSE.chromium`. See the licence files
  in that folder.
- The files copied from the wallet (`crates/mr-gui-ui/ui`, `design/assets`)
  carry the wallet's licence, `MIT OR Unlicense`, except the fonts.
- The fonts in `crates/mr-gui-ui/ui/fonts` are under the SIL Open Font License
  1.1; their licence texts are beside them.

Dependencies that Cargo downloads have their own licences. A built program
contains Slint, which has its own terms: GPL-3.0 or Slint's licences.

## Name and shield

You may say that your work is "based on Refugium". A fork uses its own name,
not Refugium's name or shield.
