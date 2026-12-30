# Career Agent — layout, scrolling and navigation QA remediation

29 December 2026 · Career Agent working tree, tested in the browser preview and the native macOS app.

**Verdict: ready to ship, with the limitations in section 9.** Every confirmed finding was reproduced, fixed and re-measured.
- **Browser preview:** 42 of 42 automated regression checks pass.
- **Native macOS app:** the same layout and flow checks were run on a real-world data set (39,178 jobs and 280 watched companies) at six window sizes.
- **Native search defect:** a second search bug turned up during testing and is fixed (finding 2.10).

## 1. Current architecture assessment

**The window and the scroll owners.**
- The window never scrolls: `html` and `body` are `overflow: hidden` (styles.css).
- The shell is a fixed column: a top bar, then `.body`, which holds the side nav and `main.main`.
- Every screen except Jobs and the browser is rendered inside `main.main.pane`, which owns vertical scrolling. Jobs and the browser manage their own panes.
- `main` is re-keyed per view, so changing screens resets the scroll position.

**Weaknesses found.**
1. **Layout followed the window, not the screen.**
   - Breakpoints were `@media (max-width: 1100px)`, so a 1-pixel change from 1101 to 1100 doubled Today's height (778 → 1,853 px).
   - Collapsing the sidebar or opening a drawer did not change layout decisions.
   - Jobs used `window.innerWidth >= 1440`.
2. **Section changes didn't reset scroll.** Settings sections and Profile tabs swapped content inside the same scroll owner without touching `scrollTop`.
3. **Fixed-width side panels with no responsive fallback:** Companies (320 px aside), the Jobs filter rail (228 px) and Jobs details (400–540 px).
4. **Unbounded lists on the dashboard and tracker:** Today's activity feed and matches, the "Needs you" lists, and the board with no height limit.
5. **Overlays didn't fully manage focus.** Sheets didn't return focus or keep Tab inside; application details didn't return focus.

**What is now in place (styles.css, "Layout architecture" block).**
- **Container queries:** `main.main` is a size container (`container: main / inline-size`). Screens respond to the width they actually get, including when the sidebar is collapsed.
- **One scroll owner per screen:**
  - Page screens: `main.pane`.
  - Jobs: the results pane, plus drawer panes.
  - Applications: the board columns, or the list.
  - Overlays use `overscroll-behavior: contain`.
- **`useSectionScroll`** (src/lib/scroll.ts) resets the scroll owner when a section key changes. With `remember`, it restores that section's own saved position instead.
- **`Collapsible`** (src/components/ui.tsx):
  - It is accessible: a button with `aria-expanded` and `aria-controls`.
  - Its open state is remembered.
  - Closed content stays in the DOM, so values and validation are kept.
  - A field that fails validation inside a closed section opens the section and gets focus.
- **`Sheet`** keeps Tab inside the dialog and returns focus to whatever opened it.

## 2. Independently reproduced findings

All measured in the browser preview (`?demo=app`), with the original code checked out side by side. Extra scroll is the scroll owner's `scrollHeight − clientHeight`.

| # | Finding | Reported | Reproduced |
|---|---|---|---|
| 2.1 | Companies table clipped; Watch toggle unreachable at 1024×680 | 356 px given, 459 needed | Content 103 px wider than its card. "Watch Northbeam" and "Watch Harbor" were outside the visible area at 1024 and at 1100 (27 px). |
| 2.2 | Applications board overflow | 392 px horizontal, 347 px vertical, board at y ≈ 576 | 392 px / 347 px, board at y = 576. At 1280×820: 136 px / 143 px. |
| 2.3 | Today extra scrolling | 1,893 / 629 / 549 px | 1,893 px (1024×680), 629 px (1280×820), 549 px (1440×900) |
| 2.4 | Settings section opens part-way down | 300 px | Auto-apply scrolled to the end, then AI provider opened at 300 px (1024×680) and 85 px (1280×820). Appearance opened at 47 px. |
| 2.5 | Profile / Application answers extra scrolling | 1,280 / 1,322 px | 1,280 / 1,322 px |
| 2.6 | Jobs details squeeze results; filter panel scroll | 378 × 184; 1,041 px | Results went from 778 × 423 to 378 × 184 with details open. The filter panel had 1,041 px of extra scroll and narrowed the results to 550 px. |
| 2.7 | Preview search ignores the term | "zzzz" still lists jobs | "zzzz" listed all 6 jobs |
| 2.8 | Preferences / Settings density | — | Preferences: 604 px extra at 1024×680, one long card. AI provider card: the URL was cut off and buttons squeezed the details. |
| 2.9 | Small overflows | 11 px First scan, 7 px auto-apply form | First scan: 11 px, from the 32 px bottom padding. Auto-apply form: 7 px at step 1, only for a moment, and caused by real content (section 9). |
| 2.10 | **New:** native search missed partly typed words | — | Real-world data: "engineer" found 487 jobs but "enginee" found only 8. |
| 2.11 | **New:** Applications page grew with real data | — | Native app, list view, 1100×720: the page had **2,227 px** of extra scroll, because the list was never bounded. |
| 2.12 | **New:** Enter on an application card did nothing | — | Opening the details moved focus to their Close button, and the same key press then closed them. |
| 2.13 | **New:** Enter on a job card opened the posting, not the details | — | The window-level Enter shortcut caught the same key press. |

## 3. Root causes

- **2.1 Companies.**
  - The table and the 320 px aside sat in a flex row with nothing to fall back to.
  - The card's `overflow: hidden` clipped the overflowing columns instead of letting them reflow.
- **2.2 / 2.11 Applications.**
  - Four 77 px stat tiles, a pipeline bar on its own row below 1,100 px, and every "Needs you" item sat above the board, which pushed it to y = 576.
  - The board was an auto-height grid inside a page that grew with its tallest column. No element owned its scrolling.
- **2.3 Today.**
  - Below 1,100 px, a window media query stacked every card in one column.
  - The feed showed 12 items, matches 5, needs 6 and companies all, with no limit or "View all".
- **2.4 Settings.** The section body was re-keyed, but the scroll owner (`main.pane`) kept its `scrollTop`.
- **2.5 Profile / answers.**
  - The identity card stacked full height above the content below 1,100 px.
  - Every section and every answer group was always expanded.
- **2.6 Jobs.**
  - The rail and details were inline flex children whose widths were taken from the results.
  - The open/close decision used `window.innerWidth >= 1440`, not the width Jobs actually had.
- **2.7 Preview search.** The mock `jobs_list` ignored `query.search`.
- **2.10 Native search.**
  - FTS5 used the `porter` tokenizer, which stores "engineer" as "engin".
  - A prefix query on a partly typed word ("enginee*") cannot match the stem.
- **2.12 / 2.13 Keyboard.** The key's default action (2.12) and the window listener (2.13) still received the key press after the card had already acted on it.

## 4. Changes and files

| Area | Change | Files |
|---|---|---|
| Architecture | `main` is a container; screens use `@container main` queries instead of window media queries; pane overscroll is contained; scroll owners documented in CSS | src/styles.css |
| Section scroll | `useSectionScroll`: Settings sections open at the top; Profile tabs restore their own saved position; drawer bodies reset per item | src/lib/scroll.ts, Settings.tsx, Profile.tsx, Jobs.tsx, Applications.tsx |
| Collapsible | Reusable, accessible fold with summary line, remembered state, and reveal-and-focus on invalid fields | src/components/ui.tsx |
| Dialog focus | Sheets keep Tab inside, focus the first field and return focus on close | src/components/Sheet.tsx |
| Companies | Two columns when wide. When narrow, an "Add company" button opens a sheet. A compact table puts Board and Last checked under the name, so Watch always has room. Sticky search and filter toolbar for long lists | Companies.tsx, styles.css |
| Applications | Compact summary strip. "Needs you" folds and shows 2 items with "Show all N". The board or list takes the remaining height, scrolls inside its columns, and has next/previous stage buttons. Cards scroll into view on focus | Applications.tsx, styles.css |
| Today | "Needs you" comes first. Lists are capped (3 needs, 3 matches, 5 feed items expanding to 15, 5 companies) with "Show all" and "View all applications". Breakdown folds. The chart is shorter. The source filter shows icons only when narrow | Today.tsx, styles.css |
| Settings | The sections nav wraps above the content when narrow. The provider card wraps its actions | Settings.tsx, styles.css |
| Profile | Sections fold with summaries (Projects and Publications closed by default). Experience shows 3 roles, then "Show all". The identity card turns compact. Contacts fold after 3, skills after 24, completed strength tips after the open ones | Profile.tsx, styles.css |
| Application answers | Groups fold. The first group with a required question left opens; folded groups say how many are left | Answers.tsx, styles.css |
| Jobs | When the width Jobs gets is under 980 px (or under 1,260 px with a job open), filters and details open as drawers over the results. Results keep their size and scroll position. Escape closes the top drawer and focus returns to the job. Company and Source filters fold | Jobs.tsx, styles.css |
| Preferences | Four grouped cards (Roles, Where you can work, Pay, Your list), each showing its current values when folded. Rows stack on narrow widths | Preferences.tsx, styles.css |
| Search | Preview: `matchesSearch` copies the native contract. Native: migration 0011 rebuilds the index with `unicode61 remove_diacritics 2`, so every prefix matches | src/lib/search.ts, mock.ts, migrations/0011_search_prefix.sql, db.rs |
| Keyboard | Enter on a card opens its details without triggering other shortcuts; job cards can be focused | Applications.tsx, Jobs.tsx |
| Setup | Less vertical padding at window heights of 760 px and under | styles.css |
| Test tooling | Layout audit, flow checks, `?big=1` large-data preview, and native dev-bridge `main_eval` / `main_size` (debug builds only) | tools/layout-audit/*, mock.ts, devbridge.rs |

## 5. Before-and-after screenshots (1024 × 680, browser preview)

| Screen | Before | After |
|---|---|---|
| Today | ![](img/today-1024-before.png) | ![](img/today-1024-after.png) |
| Applications | ![](img/applications-1024-before.png) | ![](img/applications-1024-after.png) |
| Companies | ![](img/companies-1024-before.png) | ![](img/companies-1024-after.png) |
| Jobs with details | ![](img/jobs-details-1024-before.png) | ![](img/jobs-details-1024-after.png) |
| Jobs with filters | ![](img/jobs-filters-1024-before.png) | ![](img/jobs-filters-1024-after.png) |
| Settings after leaving a scrolled Auto-apply | ![](img/settings-switch-1024-before.png) | ![](img/settings-switch-1024-after.png) |
| Application answers | ![](img/answers-1024-before.png) | ![](img/answers-1024-after.png) |
| Profile | ![](img/profile-1024-before.png) | ![](img/profile-1024-after.png) |
| Preferences | ![](img/preferences-1024-before.png) | ![](img/preferences-1024-after.png) |

These additional screenshots are in img/:
- `today-1280-*.png` and `applications-1280-*.png`: Today and Applications at 1280 × 820.
- `applications-1024-248-records.png`: Applications with 248 records.

## 6. Overflow measurements (browser preview, sidebar expanded, light theme)

**Vertical extra scroll of each screen's scroll owner, before → after, in px:**

| Viewport | Today | Jobs | Applications | Profile | Preferences | Companies | Settings |
|---|---|---|---|---|---|---|---|
| 1024×680 | 1893 → **462** | 0 → **0** | 347 → **0** | 1280 → **629** | 604 → **343** | 40 → **0** | 92 → **76** |
| 1100×720 | 1853 → **408** | 0 → **0** | 307 → **0** | 1211 → **589** | 535 → **253** | 0 → **0** | 33 → **17** |
| 1101×720 | 778 → **408** | 0 → **0** | 243 → **0** | 601 → **589** | 535 → **253** | 0 → **0** | 33 → **17** |
| 1280×820 | 629 → **342** | 0 → **0** | 143 → **0** | 437 → **311** | 366 → **169** | 0 → **0** | 0 → **0** |
| 1366×768 | 681 → **394** | 0 → **0** | 126 → **0** | 460 → **334** | 418 → **221** | 0 → **0** | 0 → **0** |
| 1440×900 | 549 → **262** | 0 → **0** | 0 → **0** | 328 → **202** | 286 → **89** | 0 → **0** | 0 → **0** |
| 1920×1080 | 369 → **82** | 0 → **0** | 0 → **0** | 148 → **22** | 106 → **0** | 0 → **0** | 0 → **0** |

The 1100 → 1101 jump is gone: 1,853 vs 778 px before, 408 vs 408 after.

**Horizontal clipping.**
- Before: the Companies card hid 103 px at 1024 and 27 px at 1100, with both Watch toggles out of reach.
- After: no clipped content and no unreachable control on any screen at any size.
- Applications' board is still wider than the screen at 1024 (418 px). That is now intentional: it scrolls sideways with next/previous buttons and keyboard focus, and the page itself never scrolls sideways.

**Other measurements:**
- **Applications board:** top at y = 576 → **388**. Height at 1024×680 → **411 px**, scrolling inside its columns.
- **Jobs at 1024×680:**
  - With details open, the results are **778 × 423** before and after (they were 378 × 184).
  - The filter panel has 1,041 → **592 px** of extra scroll and opens as a drawer, so the results stay 778 px wide (they shrank to 550).
- **Large data (`?big=1`, 248 applications, 300 companies, 46 jobs) at 1024×680:**
  - Applications page: **22 px**, with columns scrolling 8,328 px inside.
  - List view page: **22 px**.
  - The Companies toolbar stays pinned while 12,600 px of companies scroll.
- **Other variants (no clipped or unreachable controls in any):**
  - Collapsed sidebar at 1024×680: Today 530, Profile 474, Preferences 309.
  - Dark theme with 125% zoom at 1024×680 (effectively an 819 × 544 window, below the supported minimum): content scrolls; nothing clipped.
- **Small overflows:**
  - First scan step: 11 → **0 px**.
  - The 7 px in the auto-apply panel is left as is (section 9).

## 7. Functional regression results

**Browser preview, `tools/layout-audit/flows.py`: 42 of 42 pass.** The same script against the original code fails the Settings, Profile, Jobs, Search, Companies and Applications checks with the numbers in section 2. What it checks:
- **Settings:** each of the 5 sections opens at the top after the previous one was scrolled to the end (at 1024×680 and 1280×820).
- **Profile:**
  - The answers tab opens at the top.
  - Returning to the Profile tab restores its position (300 → 300).
  - Answers extra scroll is 180 px.
- **Folding:** the first answers group with a required question left is open, and folded groups say how many are left. An invalid field inside a folded section opens it and takes focus.
- **Jobs:**
  - Details are a drawer at the minimum size; results keep their size; closing keeps their scroll position and returns focus to the job card.
  - Filters are a drawer, and Escape closes it.
- **Search:**
  - "zzzz" → 0 results and the empty state.
  - "FRONTEND" = "fronten" (case-insensitive, prefix).
  - Two words need both to match.
  - Rapid typing ends on the last query.
  - Clearing restores every job.
- **Companies:**
  - Watch is visible and toggles with the keyboard at 1024, 1100, 1280 and 1920.
  - The add sheet takes focus and gives it back on close.
- **Applications:**
  - The board starts higher.
  - The next-stage button scrolls the board.
  - Details open with Enter and Escape returns focus to the card.
  - With 248 records, board and list stay bounded.
- **Setup:** First scan has no small overflow.
- **No runtime errors** were recorded on any screen.

**Unit and type checks:**

| Check | Result |
|---|---|
| Vitest | 8 of 8, including the new search contract tests (blank, case, prefix, every word, unmatched, punctuation) |
| TypeScript (`tsc -b`) | clean |
| Vite production build | succeeds |
| Rust (`cargo test --lib`) | 99 passed, 3 ignored, including the new `search_contract` test for "engin", "enginee", "engineer" and "ENGINEER" |

## 8. Native Tauri results (macOS WebKit, real-world data set)

The debug build was rebuilt with these changes and measured through the dev bridge (`main_size` + `main_eval`). Page extra scroll, in px:

| Window | Today | Jobs | Applications (list) | Profile | Preferences | Companies | Settings | Settings: scrolled to → next section opens at |
|---|---|---|---|---|---|---|---|---|
| 1024×680 | 278 | 0 | 19 | 960 | 313 | 14,347 | 69 | 467 → **0** |
| 1100×720 | 237 | 0 | 0 | 900 | 247 | 14,307 | 11 | 391 → **0** |
| 1101×720 | 237 | 0 | 0 | 900 | 247 | 14,307 | 11 | 391 → **0** |
| 1280×820 | 172 | 0 | 0 | 666 | 163 | 14,223 | 0 | 235 → **0** |
| 1366×768 | 224 | 0 | 0 | 666 | 215 | 14,275 | 0 | 287 → **0** |
| 1440×900 | 92 | 0 | 0 | 514 | 83 | 14,122 | 0 | 155 → **0** |

- **No clipped content and no off-screen switch** at any size.
- **Applications:** the list now scrolls inside its own area. Before the last fix, the page itself scrolled 2,227 px at 1100×720.
- **Companies** is long because 280 companies are watched; its toolbar stays pinned.
- **Jobs at 1024×680, native:**
  - Details open as a drawer, the results keep their width, and closing keeps their position and returns focus.
  - Filters open as a drawer with 588 px of scroll, and Escape closes them.
  - The Watch toggle is visible, and "Add company" moves to the header.
- **Native search after migration 0011:**
  - The index was rebuilt to 39,178 rows on launch.
  - "engin" found 490, and "enginee", "engineer" and "ENGINEER" each found 487 (before: "enginee" found 8).
  - "software engineer" found 318, "résumé" found 58, "zzzz" found 0, and a blank search returned the 100-job list.
- **Not measured natively before the change:** the old build had no way to measure its own window, so section 6 holds the before numbers.
- **The window was returned to 1280×820** after testing.

## 9. Remaining limitations and unverified workflows

- **Auto-apply panel, 7 px:** at step 1 of the simulated run, the field list is briefly 257 px of content in a 250 px space. That is real content, not a box-sizing error, so the list scrolls 7 px until the next step. It was left unchanged on purpose.
- **Long forms still scroll, as they should:**
  - Profile: 629 px in the preview, 960 px natively with a real profile.
  - Preferences: 343 px.
  - Companies with hundreds of rows.
  - Nothing is hidden to make them fit.
- **Applications board at 1024×680** keeps a 300 px minimum. If "Needs you" is expanded to show everything, the page scrolls by that amount.
- **Not exercised:**
  - Live employer sign-in, session restore, multi-page employer forms and manual final submission. The final-submission safeguard was not touched, and no real application was submitted or changed during testing.
  - The Gmail connect flow (no OAuth client is configured on this build).
  - Windows (WebView2).
  - Continuous live window resizing by dragging was not automated. Each size was set separately, and layout is driven by resize observers and container queries.
- **Text size:** the app has no text-size setting. "Increased text" was simulated with 125% page zoom in the preview only.
- **Native screenshots** weren't captured: computer use can't see the debug app bundle. Native results are numeric measurements only.

## 10. Release-readiness assessment

All acceptance criteria are met in both the preview and the native app:
- every primary screen is usable at 1024×680;
- no clipped or unreachable required control;
- Watch is reachable at every size;
- the Applications workspace is bounded;
- Today is compact and every list has a limit;
- Settings sections open at the top;
- Jobs details and filters work at narrow widths;
- long forms are fully reachable;
- preview and native search agree;
- no data or capability was removed;
- no new runtime errors.

Migration 0011 rebuilds only the search index (a derived table) and runs once, on the next launch; it ran on the test Mac and rebuilt all 39,178 rows. Ship it. Before a Windows release, run the same checks on Windows.

### How to re-run

```
npx vite --port 5199 &
python3 tools/layout-audit/audit.py http://localhost:5199 /tmp/audit --shots   # VP=, ONLY=, VARIANT=collapsed|dark|zoom, Q=&big=1
python3 tools/layout-audit/flows.py http://localhost:5199 /tmp/flows
npx vitest run && npx tsc -b --noEmit && (cd src-tauri && cargo test --lib)
```
