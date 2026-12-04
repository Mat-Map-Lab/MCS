# Contributing to MCS

Thanks for helping. Issues and pull requests are welcome. Everyone taking part follows the
[Code of Conduct](CODE_OF_CONDUCT.md); security problems are reported privately ([SECURITY.md](SECURITY.md)).

## License of contributions

MCS is licensed under the GNU General Public License v3.0 or later (`GPL-3.0-or-later`, see
[LICENSE](LICENSE)). By contributing you agree that your contribution is licensed under the same
terms.

## Sign your commits (DCO)

Every commit must certify the Developer Certificate of Origin below, by ending its message with a
`Signed-off-by` line in your real name:

```
Signed-off-by: Your Name <you@example.org>
```

`git commit -s` adds it for you.

```
Developer Certificate of Origin
Version 1.1

Copyright (C) 2004, 2006 The Linux Foundation and its contributors.

Everyone is permitted to copy and distribute verbatim copies of this
license document, but changing it is not allowed.


Developer's Certificate of Origin 1.1

By making a contribution to this project, I certify that:

(a) The contribution was created in whole or in part by me and I
    have the right to submit it under the open source license
    indicated in the file; or

(b) The contribution is based upon previous work that, to the best
    of my knowledge, is covered under an appropriate open source
    license and I have the right under that license to submit that
    work with modifications, whether created in whole or in part
    by me, under the same open source license (unless I am
    permitted to submit under a different license), as indicated
    in the file; or

(c) The contribution was provided directly to me by some other
    person who certified (a), (b) or (c) and I have not modified
    it.

(d) I understand and agree that this project and the contribution
    are public and that a record of the contribution (including all
    personal information I submit with it, including my sign-off) is
    maintained indefinitely and may be redistributed consistent with
    this project or the open source license(s) involved.
```

(Text from https://developercertificate.org/.)

## Mission Planner and other code

Mission Planner is a reference for file formats and vehicle behaviour only: re-implement from the
specification or the behaviour you observe, and never copy or port its code. The same goes for
any code whose license is not compatible with `GPL-3.0-or-later`. New dependencies must have a
compatible license; run `node scripts/third-party-notices.mjs` after adding or updating one
(`npm run check` fails until the notices are up to date).

## Export control

MCS is published, publicly available open source. Do not contribute anything that is not already
public and that is subject to export control (for example ITAR technical data or EAR-controlled
technology that is not publicly available), or that you are not free to publish.

## Before opening a pull request

Read [AGENTS.md](AGENTS.md) and [CLAUDE.md](CLAUDE.md) for the project's rules, and run
`npm run check`.
