# Security policy

recofile reads storage devices and disk images that may hold other people's
private data, often with elevated privileges, and it parses untrusted on-disk
structures. Security reports are very welcome.

## Supported versions

recofile has no releases yet. Security fixes are made on the `main` branch.
Once releases exist, this section will list the versions that receive fixes.

## Reporting a vulnerability

Report vulnerabilities **privately** through GitHub's private vulnerability
reporting:

- <https://github.com/miquno/recofile/security/advisories/new>, or
- the **Security** tab of this repository → **Report a vulnerability**.

Do not report vulnerabilities in public issues, pull requests, or comments.

## What to include

- The affected commit or version.
- Operating system, version, and architecture.
- What goes wrong and what an attacker could achieve. Examples: a source is
  modified, data is written outside the chosen destination, a crafted image
  causes a crash, hang, or unbounded memory or disk use, or sensitive data
  appears in logs or error messages.
- Steps to reproduce, ideally with a minimal synthetic reproduction, such as a
  small script that creates a crafted image from scratch.

**Do not send real disk images, recovered files, or personal data**, not even
privately. Use synthetic reproductions that contain only obviously fake
data. If a problem only shows up with a real image, describe its structure
(file system, partition layout, sizes) without sharing its contents, and we
will work out a synthetic reproduction together.

## What to expect

recofile is a small project maintained in spare time, so there are no
guaranteed response times.

- The maintainer aims to acknowledge a report within one week and to share an
  assessment after that.
- Fixes are developed privately and published together with a GitHub
  security advisory. Reporters are credited in the advisory if they wish.
- There is no bug bounty.

## Scope

Examples of what is in scope:

- Any write to a source device, partition, volume, or image.
- Recovered data written onto the source or outside the chosen destination,
  including through path traversal, symbolic links, or junctions.
- Crashes, hangs, out-of-bounds access, or unbounded resource use caused by
  crafted input.
- File names, paths, contents, or other sensitive data in logs, error
  messages, or crash output.
- Problems with elevated privileges.

The data-safety principles that recofile is built on are described in
[docs/data-safety.md](docs/data-safety.md).
