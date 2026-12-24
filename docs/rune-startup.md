# Rune startup proof (04)

The input is a static “Shoppi” label in a 640 × 400 logical pixel window.
No company files or services are used. Website baseline:
`2533a26c11167bf1182f448e7d65c46a3e982e55`. This phase has no corresponding
website screen. See the later [billing trial](rune-billing.md) and
[framework decision](adr/0001-desktop-baseline.md). Visual parity remains open.

Desktop CI enables `--features rune/tooling` for release-profile checks and
manual test artifacts only. Ordinary release builds ignore inspection flags.
The locked Rust package uses Rune `dev` commit
`fe9b5cfd5409a32d66958d3ecad4645197ae2c75`. Dispatch Desktop CI on the
revision being reviewed. For each x64 runner:

1. Windows checks the visible Win32 window title and owner. Linux searches
   a dedicated Xvfb display for the visible X11 title. Both allow 30 seconds.
2. Separate invocations of the same release executable produce `window.png`
   and `tree.json`. Expect a nonuniform PNG and a Shoppi label in the tree.
3. Download `startup-<OS>-<SHA>` for those files and `environment.txt`
   (runner image, Rust host and versions, image decoder). Inspect the native
   startup step log for the window result. Missing output or unsupported
   environments fail the job; partial evidence is retained when available.

The hosted matrix covers startup only. Minimum OS versions, physical displays,
shop machines and printers remain pending. No local build or test is required.
