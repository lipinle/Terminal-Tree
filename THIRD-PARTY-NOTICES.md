# Third-party notices

Terminal Tree's own code is MIT licensed. Dependencies retain their respective
licenses. The Standard Linux binary uses the locked core dependency graph in
`rust/Cargo.lock`; optional graphics helpers and external companion programs
are not included in the Standard release archive.

The native CI job gathers registry-package license and notice files from the
locked Linux x86-64 graph, with an inventory, Cargo.lock and BUILD-COMMIT.
Release preflight requires this evidence from the same successful native run
as the binary and includes it under `THIRD-PARTY-NOTICES/`.

The inventory records upstream license expressions and retains original
available root license, copyright, copying and notice files; it does not
select an alternative license, certify every embedded asset or replace legal
review. An absent license/notice file for a reachable registry package fails
collection. Review the bundle and applicable obligations before publication.
Optional helper binary redistribution requires separate license and asset
review; keep the helpers separate. See OPTIONAL-TOOLS.md and ICON-NOTICES.md.
