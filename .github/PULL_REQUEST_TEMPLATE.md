## Summary

<!-- What does this pull request change, and why? -->

## Linked issue

<!-- "Fixes #<n>" for bugs, "Closes #<n>" for features and tasks. -->

## Type

- [ ] Bug fix
- [ ] Feature
- [ ] Task (refactor, tests, docs, CI, build, dependencies, performance)

## Changes

<!-- The main changes, one line each. -->

## Root cause or design notes

<!-- Bugs: the root cause and why the fix addresses it.
     Features and tasks: design decisions and alternatives considered. -->

## Platforms

| Platform | Status |
|---|---|
| Linux | tested locally / CI only / not applicable |
| macOS | tested locally / CI only / not applicable |
| Windows | tested locally / CI only / not applicable |

## Data-safety and security checklist

- [ ] Sources stay read-only: no new write access to devices, partitions, volumes, or images.
- [ ] No output outside the chosen destination; recovered data is written only through the output module.
- [ ] No sensitive data (names, paths, contents, serial numbers, keys) in logs, errors, panics, or `Debug` output.
- [ ] No new network access.
- [ ] No new dependencies, or each one is justified below.
- [ ] Untrusted input is bounds-checked, with checked arithmetic and no panics.
- [ ] Only synthetic test data is used and committed.

<!-- Explain any unchecked item. -->

## Checks executed

| Command | Platform | Result |
|---|---|---|
| | | |

## Not tested and manual verification

<!-- What was not tested, and what a reviewer should verify manually. -->

## Screenshots

<!-- Only if relevant, and only with synthetic data. -->

## Breaking changes

<!-- Changes to the CLI, file formats, or behavior that users rely on; "None" otherwise. -->
