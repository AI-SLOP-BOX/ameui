# Manual QA checklist: real-device A11y & mobile (#2449)

Automated coverage catches labels, roles, focusability, live-region delivery,
IME geometry, and reduced-motion plumbing headlessly (see
`tests/platform_runtime_harness.rs` and `tests/frame_bench.rs`). Real
screen-reader speech and physical device behaviour still need a human pass on
release candidates. Run every section below before tagging a release and record
the result in the pass/fail log.

## Build under test

| Field | Value |
| --- | --- |
| Version / commit | |
| Build profile | |
| Tester | |
| Date | |
| Device / OS build | |

## 1. Desktop screen readers

Use the keyboard only (no mouse) for each run. Confirm the screen reader is
actually speaking the expected role and state, not just the label text.

### VoiceOver (macOS, Cmd-F5)

- [ ] Linear reading order follows the visual top-to-bottom, left-to-right
      order; decorative icons are skipped and images expose alt text.
- [ ] Modal dialog: focus is trapped inside the dialog, Tab/Shift+Tab never
      escape to the background, and Escape closes it and restores focus to the
      control that opened it.
- [ ] Live regions: a rapidly updating status/value is announced once, and an
      unchanged value is not re-announced (dedupe).
- [ ] Table exposes row/column counts and cell coordinates; tree exposes depth,
      expanded/collapsed state and can be expanded with VO+Space.
- [ ] New roles from #2436 (TreeItem, ListItem, Tab, DisclosureTriangle,
      CheckBox/Switch, Slider, ComboBox) announce their role and state.
- [ ] Slider/SpinButton adjust with arrow keys and announce the new value.

### NVDA (Windows, Ctrl+Win+Enter for Narrator as fallback)

- [ ] Browse mode / focus mode reads controls in the same order as macOS.
- [ ] Modal focus trap and Escape focus restore behave the same.
- [ ] Live-region polite/assertive announcements fire once per change.
- [ ] Table/tree navigation, selection, and disclosure actions expose state.
- [ ] Custom actions and scroll actions appear in the NVDA action menu.

### Orca (Linux with AT-SPI enabled)

- [ ] Flat review and focus tracking read the correct roles and labels.
- [ ] Modal focus trap, Escape dismiss, and focus restore work.
- [ ] Live-region announcements are not duplicated when the tree rebuilds.
- [ ] Table/tree semantics and disclosure actions are navigable.

## 2. iOS (VoiceOver)

- [ ] Soft keyboard: focusing a field shows the keyboard, the viewport inset
      updates without double-counting the home indicator, and the focused field
      scrolls into view above the keyboard.
- [ ] Orientation rotation: layout reflows and the previously focused control
      keeps focus; the keyboard and its inset remain correct.
- [ ] Background/resume: background the app mid-edit, resume, and confirm state
      (scroll position, selected tab, draft text) is restored.
- [ ] Reduce Motion enabled in iOS Settings: animations are suppressed or
      reduced and no motion-dependent content becomes unreachable.
- [ ] Low Power Mode: rendering pauses in the background and resumes cleanly
      without a timer burst on return.

## 3. Android (TalkBack)

- [ ] Soft keyboard (IME): keyboard inset fits the viewport, the focused field
      scrolls into view, and IME preedit/commit stays inside the field.
- [ ] Orientation rotation: focus and scroll position survive, and no stale
      keyboard inset remains.
- [ ] Background/resume (and "Don't keep activities" enabled): state
      restoration restores the active screen, tab, and draft values.
- [ ] Battery saver / reduced motion: animations are reduced, frame pacing
      stays smooth, and timers do not fire in a burst after waking.
- [ ] TalkBack focus order and live-region announcements match the on-screen
      changes.

## Pass/fail log

Copy a row per check. `P/F` is Pass or Fail; attach a screenshot, screen
recording, or speech log reference in Notes for every Fail.

| ID | Area | Check | Platform / AT | P/F | Notes / evidence |
| --- | --- | --- | --- | --- | --- |
| A11Y-01 | Reading order | Logical top-to-bottom order | macOS / VoiceOver | | |
| A11Y-02 | Reading order | Logical top-to-bottom order | Windows / NVDA | | |
| A11Y-03 | Reading order | Logical top-to-bottom order | Linux / Orca | | |
| A11Y-04 | Modal | Focus trap + Escape restore | macOS / VoiceOver | | |
| A11Y-05 | Modal | Focus trap + Escape restore | Windows / NVDA | | |
| A11Y-06 | Modal | Focus trap + Escape restore | Linux / Orca | | |
| A11Y-07 | Live region | Dedupe unchanged announcements | macOS / VoiceOver | | |
| A11Y-08 | Live region | Dedupe unchanged announcements | Windows / NVDA | | |
| A11Y-09 | Live region | Dedupe unchanged announcements | Linux / Orca | | |
| A11Y-10 | Roles | #2436 roles announced correctly | All desktops | | |
| MOB-01 | iOS keyboard | Inset + scroll-into-view | iOS / VoiceOver | | |
| MOB-02 | iOS rotation | Rotation keeps focus/layout | iOS / VoiceOver | | |
| MOB-03 | iOS resume | Background/resume restores state | iOS | | |
| MOB-04 | iOS motion | Reduced motion respected | iOS | | |
| MOB-05 | Android IME | Inset + scroll-into-view | Android / TalkBack | | |
| MOB-06 | Android rotation | Rotation keeps focus/layout | Android / TalkBack | | |
| MOB-07 | Android resume | State restoration restores state | Android | | |
| MOB-08 | Android motion | Reduced motion / battery saver | Android | | |

## Sign-off

- [ ] All checks passed, or every Fail has a linked issue and an owner.
- [ ] Tester signature / date:
