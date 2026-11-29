# Standard 3.1 release acceptance

Candidate validation, not a claim of certification. Keep 3.0.0 as the stable release until all applicable checks pass and release publication is explicitly approved.

| Gate | Evidence and scope |
| --- | --- |
| Input parity | Command registry, native/portable PTY tests, real GNOME Terminal smoke in Xvfb. Audit every menu action independently using mouse, shortcut and arrows + Enter/Esc; raw foreground PTY applications are outside this guarantee. |
| Security | Review scoped and personal path policy, journal identity, symlink and mount boundaries, no-replace publishing, modified/repeated input, external-tool trust and installer ownership. Existing tests are necessary but not a comprehensive independent audit. |
| Recovery | Preserve the 52 existing virtual cuts; add 18 archive cuts (file/tree) and 7 retained-move cuts across two separate ext4 disks. Require original archive or source evidence, verified destination, journal state and unrelated sentinels after abrupt QEMU death and reboot. |
| Linux Mint | Manual native Cinnamon/X11 test on a supported Mint machine; Xvfb/Ubuntu is not a substitute. Use disposable files, never a production journal. |
| Installation | Existing manifest, refusal, side-by-side update and uninstall tests; verify stable archive and preserve it while testing the new installation. Roll back by invoking the old executable; do not overwrite old files or automatically migrate existing settings. |
| Documentation | Main source instructions and explicit boundaries, no obsolete branch checkout. |
| CI | Run development, code quality, compatibility, native, crash and desktop workflows for the same candidate SHA. All 27 required jobs must pass; no release from an alpha version. |

## Manual Linux Mint checklist

1. Record Mint, kernel, filesystem, terminal and executable versions. Keep the working 3.0.0 installation and an independent backup.
2. Build with native-ops and install into a fresh private directory. Launch with a separate TT_APP_CONFIG_DIR and a disposable workspace.
3. Independently navigate, filter, sort, mark, copy, rename, move, trash and restore test files by mouse, shortcuts and arrows/Enter/Esc. Cancel each destructive review once. Verify source/destination bytes and unrelated sentinel.
4. Resize terminal, use dialogs, switch focus and exercise the guided terminal. Verify external GUI opening remains explicit; test raw Bash separately. Check Thai and long/raw filenames.
5. Test no helper, optional preview fallback, and shell integration. Exit and check the shell and old installation remain unchanged.
6. Switch back to the old binary without deleting it; uninstall only the new managed installation and verify the old binary, settings and sentinel still exist.

## Release process

Push the candidate to a release-candidate/* branch. Review every required workflow on its exact SHA. After manual validation, bump the intended stable version in Cargo.toml and Cargo.lock, update release notes, then repeat the complete matrix on that SHA. Manually run Release preflight on that branch after the checks finish. It creates a verified package artifact only; it does not merge, tag or publish. The historical v3.0.0 tag preserves its original publication workflow.

Keep optional graphics source-only until the separate redistribution audit. Never interpret a passing test matrix as a guarantee against arbitrary concurrent same-user processes or hardware failure. Do not publish solely because a workflow completed.

## Focused review follow-up

The initial 21 CI jobs and 77 VM power-cut cases passed on c6bf3a0. The follow-up adds regression coverage for workspace replacement immediately before publication, nested scoped mounts, combined/repeated write shortcuts and keyboard/menu access to the existing single-pane zoom. Descriptor revalidation reduces race windows; it is not a guarantee against arbitrary concurrent same-user changes. Re-run all candidate tests on the new commit. Complete command-by-command input acceptance and an independent security review remain open, as does manual Linux Mint validation.

The second candidate (47b8cd8) passed 19/21 jobs including all 77 crash cuts; two formatting gates failed. The next candidate applies the exact formatter changes and extends commit-time revalidation to archive extraction, retained move/recovery and Trash. The new PTY check exercises the existing zoom shortcut. GIO scoped Trash still delegates to an external path-based program; no claim of atomic race isolation is made for that adapter.

The third candidate (7178cb0) passed all 21 jobs. The next candidate replaces the scoped GIO Trash sender with the same journaled, no-replace native move used in personal mode. Scoped Trash is initialized lazily under the reviewed workspace data directory; private directories and mount identity are checked. Existing scoped restore/purge remain available; old GIO journal records are not rewritten. Re-test first-use, symlink and data-directory replacement refusal, full round trips and all existing crash cuts. This is not an independent security certification; scoped native Trash does not yet have its own separate VM matrix.

The fourth candidate (54194b5) passed 19/21 jobs including the existing 77 VM cases; both failures were rustfmt only. This follow-up applies the formatter corrections and adds 16 independent scoped Trash sender cuts (eight file/tree checkpoints, including first-use journal and completion). Total VM cases: 93 in nine jobs. The verifier checks durable data/metadata, journal, private ownership and unrelated sentinels. Scoped restore and purge still have round-trip/regression coverage but not dedicated VM cuts; personal restore/purge VM cases remain unchanged. Input parity and manual Mint validation remain open.

The next candidate adds 34 scoped Restore/Purge VM cuts (nine restore and eight purge points, each for file and tree fixtures). The scoped restore verifier explicitly checks both the outer restore and nested move journal records and the metadata/data ordering; a new regression refuses modified restore metadata immediately before the move commit. The total matrix is now 127 VM cases in 13 jobs, 27 CI jobs overall. No test result is claimed until this candidate runs. The previous 93-case candidate must finish without cancellation before advancing the branch.

The candidate ecd0b50 passed all 27 jobs and the 127-case crash matrix. The next change exposes existing advanced workspace actions in the Edit menu and enables direct uppercase E/M/N/V dispatch through the same reviewed operation handler. Nine independent PTY refusal cases cover N/M/V by direct shortcut, mouse menu and arrow-only menu entry, with untouched fixtures. These are entry/precondition checks, not proof that every operation can be completed by all three methods. Archive, retained recovery, settings, all secondary dialogs, portable behavior and native Mint still require their respective acceptance evidence. The existing F6 menu and review rules remain unchanged.

The ed4faa1 candidate's development workflow passed the nine advanced command-entry refusal cases. The next candidate adds 15 action-level PTY checks: directory and empty-file creation, including cancel at the review screen, plus workspace settings saves, separately using shortcuts, mouse and arrows/Enter/Esc. Each fixture checks exact directory entries, unchanged sentinel bytes and absence of pending records; cancelled actions must not create a completion record. Session teardown remains a shared harness key, outside the action under test. The new tests must run successfully before these actions can be marked covered. This still does not certify all file actions and all secondary dialogs.

## Git companion review

The native file engine and local Git editing have different authorities. Git configuration and filters may execute trusted local helpers; Git editing remains opt-in and outside the file journal. The follow-up records exact Git index entries (object IDs and modes) before the staged summary and rechecks before invoking Git commit, not merely path names and status letters. The regression stages different bytes at the same path with unchanged final status and requires stale-review refusal. This reduces stale review risks, but does not make the Git CLI invocation atomic with review or certify arbitrary concurrent repository changes. Index snapshots above the existing companion output cap are refused. Tests on this change are pending; independent security review and actual Mint acceptance remain open.

The 8d5b27a candidate passed all 27 jobs; the 15 creation/cancellation/settings checks were confirmed in debug and release logs. The next follow-up applies the exact rustfmt correction from db0420a and adds 12 rename and Keep Both success/cancellation checks across three input routes. They validate exact file contents, directory inventory, preserved outside sentinel, completed journal identity and absence of pending records. The new cases are not yet executed. Session exit is the shared harness teardown. Normal cross-directory move, Trash/Restore/Purge review text entry and advanced operation dialogs still require their own end-to-end parity evidence.

The db0420a quality and development workflows failed the same single rustfmt assertion wrapping check; both Clippy jobs passed. This commit corrects the formatter output without weakening checks. The Git regression must still be executed by the development workflow.

The db0420a candidate completed 25/27 jobs and all 127 VM cases, with only the two known formatting failures. The next input-hardening follow-up rejects repeat events for dashboard modal aliases and state toggles, requires intended modifiers for view/navigation shortcuts, and avoids treating modified browse clicks as ordinary folder entry. Regression checks verify ignored events and preserve the existing plain F4 alias and uppercase Shift+D dispatch; final write review remains mandatory. Raw foreground PTY application input is not changed. Test results for this follow-up are pending.

The 40ee8cb candidate passed all 27 CI jobs, including the 127 VM cuts, the actual Git local_workflow regression and all 12 rename/Keep Both action cases (debug and release logs). The next follow-up applies the exact rustfmt correction for 162ae56 and adds 27 Trash/Restore/Purge approval, review cancellation and wrong-confirmation cases across direct keys, mouse menu and arrow menu. For restore/purge only, a shared setup navigates into a synthetic private Trash; the action and exact confirmation itself use the requested route, including mouse/arrow text entry for DELETE. Journal and sentinel checks are independent of UI output. The new checks are not yet executed. Native Mint and remaining operation/dialog parity are not certified.

The 162ae56 quality and development gates reported the same single formatter difference in the new F4 alias test assertion. Both Clippy jobs passed. This follow-up applies the exact formatter output; all input-hardening tests must still be verified by development CI.
